//! Cinética: mecanismo, simulación y ajuste.

use super::{
    equilibrium::merge,
    show::{num, summary, unsolved},
    *,
};
use labaxis_core::Outcome;
use labaxis_solve::{
    fitting::{accept_kinetics, Experiment, KineticParam, Observed},
    kinetics::{self as engine, Kinetics, Law, Mechanism, Rate},
    system::Input,
};

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "define_kinetics",
            "Define a mechanism",
            Effect::Edit,
            "Write a reaction mechanism, replacing the current one, and simulate it in a \
             constant-volume batch reactor. One reaction per item: \"A + B -> C ; k1\" or \"A <-> \
             B ; kf, kr\". Rates follow mass action; to set the orders write, for example, \"A + \
             B -> C ; k1 ; A^1 B^0.5\". Constants use mol/L and seconds. Example: {\"reactions\": \
             [\"A -> B ; k1\"], \"constants\": [{\"name\": \"k1\", \"value\": 0.05}], \"initial\": \
             [{\"name\": \"A\", \"concentration_mol_l\": 1}], \"end_time_s\": 100}.",
            define,
        ),
        tool(
            "simulate_kinetics",
            "Simulate the kinetics",
            Effect::Edit,
            "Integrate the current mechanism, optionally changing temperature, time, constants or \
             initial concentrations. Returns a summary of every curve and one page of points.",
            simulate,
        ),
        tool(
            "fit_kinetics",
            "Fit kinetic data",
            Effect::Edit,
            "Fit the current mechanism to concentrations measured in one or several experiments. \
             Returns standard errors, 95% confidence intervals, correlations and residuals. \
             Without experiments, it uses the data already in the project.",
            fit_data,
        ),
    ]
}

// Constante de velocidad, por su valor o por su ley con la temperatura.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ConstantArg {
    name: String,
    /// Fixed value, in mol/L and seconds.
    value: Option<f64>,
    /// Arrhenius pre-exponential factor, with the units of the constant.
    arrhenius_a: Option<f64>,
    /// Arrhenius activation energy in kJ/mol.
    activation_energy_kj_mol: Option<f64>,
    /// Eyring activation enthalpy in kJ/mol.
    activation_enthalpy_kj_mol: Option<f64>,
    /// Eyring activation entropy in J/(mol K).
    activation_entropy_j_mol_k: Option<f64>,
}

impl ConstantArg {
    fn build(&self) -> Result<Rate, String> {
        let law = match (
            self.value,
            self.arrhenius_a,
            self.activation_energy_kj_mol,
            self.activation_enthalpy_kj_mol,
            self.activation_entropy_j_mol_k,
        ) {
            (Some(k), None, None, None, None) => Law::Value(k),
            (None, Some(a), Some(ea), None, None) => Law::Arrhenius { a, ea },
            (None, None, None, Some(dh), Some(ds)) => Law::Eyring { dh, ds },
            _ => {
                return Err(format!(
                    "Constant \"{}\": give value, or arrhenius_a with activation_energy_kj_mol, or \
                     activation_enthalpy_kj_mol with activation_entropy_j_mol_k.",
                    self.name
                ))
            }
        };
        Ok(Rate {
            name: self.name.trim().into(),
            law,
        })
    }
}

// Condiciones de la simulación.
#[derive(Default, Deserialize, JsonSchema)]
struct Conditions {
    /// Rate constants of the mechanism.
    constants: Option<Vec<ConstantArg>>,
    /// Initial concentrations; the species left out start at zero.
    initial: Option<Vec<Amount>>,
    temperature_c: Option<f64>,
    /// Final time in seconds.
    end_time_s: Option<f64>,
    /// Spread the points on a logarithmic time scale.
    log_time: Option<bool>,
    /// Points of the curves, 20 to 2000.
    #[schemars(range(min = 20, max = 2000))]
    points: Option<usize>,
}

fn inputs(v: &[Amount]) -> Vec<Input> {
    let of = |a: &Amount| Input {
        name: a.name.trim().into(),
        total: a.concentration_mol_l,
    };
    v.iter().map(of).collect()
}

impl Conditions {
    fn apply(self, k: &mut Kinetics) -> Result<(), String> {
        for a in self.constants.iter().flatten() {
            let r = a.build()?;
            match k.rates.iter_mut().find(|x| x.name == r.name) {
                Some(x) => *x = r,
                None => k.rates.push(r),
            }
        }
        if let Some(v) = &self.initial {
            k.initial = inputs(v);
        }
        if let Some(t) = self.temperature_c {
            k.celsius = t;
        }
        if let Some(t) = self.end_time_s {
            k.end = t;
        }
        if let Some(l) = self.log_time {
            k.log_time = l;
        }
        if let Some(n) = self.points {
            if !(20..=2000).contains(&n) {
                return Err("points must be between 20 and 2000.".into());
            }
            k.points = n;
        }
        Ok(())
    }
}

/// Un nombre que no esté en el mecanismo no debe pasar inadvertido.
fn known(m: &Mechanism, names: &[Input]) -> Result<(), String> {
    match names.iter().find(|i| !m.species.contains(&i.name)) {
        Some(i) => Err(format!(
            "\"{}\" is not a species of the mechanism. Species: {}.",
            i.name,
            m.species.join(", ")
        )),
        None => Ok(()),
    }
}

fn check(k: &Kinetics) -> Result<Mechanism, String> {
    let m = engine::model(k).map_err(fail)?.m;
    known(&m, &k.initial)?;
    if let Some(r) = k.rates.iter().find(|r| !m.constants.contains(&r.name)) {
        return Err(format!(
            "The mechanism has no constant \"{}\". It has: {}.",
            r.name,
            m.constants.join(", ")
        ));
    }
    engine::initial(k, &m).map_err(fail)?;
    Ok(m)
}

#[derive(Deserialize, JsonSchema)]
struct DefineArgs {
    /// Reactions, one per item.
    reactions: Vec<String>,
    #[serde(flatten)]
    conditions: Conditions,
    #[serde(flatten)]
    page: Page,
}

fn define(c: &Ctx, a: DefineArgs) -> Res {
    let old = current(c);
    let mut b = (*old).clone();
    let mut k = Kinetics {
        reactions: a.reactions.join("\n"),
        ..Default::default()
    };
    a.conditions.apply(&mut k)?;
    check(&k)?;
    b.kinetics.setup = k;
    // Los parámetros elegidos eran de otro mecanismo.
    b.kinetics.params.clear();
    b.views.remove(&Module::Kinetics);
    settle(c, "define_kinetics", &old, b, &a.page)
}

#[derive(Deserialize, JsonSchema)]
struct SimulateArgs {
    #[serde(flatten)]
    conditions: Conditions,
    #[serde(flatten)]
    page: Page,
}

fn simulate(c: &Ctx, a: SimulateArgs) -> Res {
    let old = current(c);
    let mut b = (*old).clone();
    a.conditions.apply(&mut b.kinetics.setup)?;
    if b.kinetics.setup.reactions.trim().is_empty() {
        return Err("There is no mechanism yet: write one with define_kinetics.".into());
    }
    check(&b.kinetics.setup)?;
    if b.kinetics.setup != old.kinetics.setup {
        b.views.remove(&Module::Kinetics);
    }
    settle(c, "simulate_kinetics", &old, b, &a.page)
}

fn settle(c: &Ctx, tool: &str, old: &Document, mut b: Document, p: &Page) -> Res {
    b.module = Module::Kinetics;
    let (r, good) = propose(c, &b, Slot::Course)?;
    let course = match r.get(&Slot::Course).map(|o| &**o) {
        Some(Outcome::Course(x)) => x.value.as_ref(),
        _ => None,
    };
    let (true, Some(x)) = (good, course) else {
        return Ok(unsolved(&r));
    };
    let mut v = json!({
        "mechanism": describe(&b.kinetics.setup),
        "rate_constants": x.constants.iter()
            .map(|(n, k, u)| json!({ "name": n, "value": num(*k), "unit": u })).collect::<Vec<_>>(),
        "conserved": x.conserved.iter()
            .map(|(n, k)| json!({ "sum": n, "value_mol_l": num(*k) })).collect::<Vec<_>>(),
        "checks": {
            "conservation_relative_drift": num(x.drift),
            "difference_with_a_second_integration": num(x.check),
        },
        "integrator": if x.implicit { "Radau IIA" } else { "Dormand-Prince" },
    });
    if let Some(t) = show::find(&b, &r, "course") {
        merge(&mut v, summary(&t));
        v["points"] = page(&t, p)?;
    }
    let n = x.species.len();
    commit(c, tool, old, &b)?;
    Ok(Out::new(answer(&r, v), format!("{n} species")))
}

pub(super) fn describe(k: &Kinetics) -> Value {
    json!({
        "reactions": k.reactions.lines().filter(|l| !l.trim().is_empty()).collect::<Vec<_>>(),
        "constants": k.rates.iter().map(|r| match r.law {
            Law::Value(v) => json!({ "name": r.name, "value": v }),
            Law::Arrhenius { a, ea } => json!({ "name": r.name, "arrhenius_a": a,
                                                "activation_energy_kj_mol": ea }),
            Law::Eyring { dh, ds } => json!({ "name": r.name, "activation_enthalpy_kj_mol": dh,
                                              "activation_entropy_j_mol_k": ds }),
        }).collect::<Vec<_>>(),
        "initial": k.initial.iter()
            .map(|i| json!({ "name": i.name, "concentration_mol_l": i.total })).collect::<Vec<_>>(),
        "temperature_c": k.celsius,
        "end_time_s": k.end,
        "log_time": k.log_time,
        "points": k.points,
    })
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SeriesArg {
    species: String,
    /// One value per time; null where there is no measurement.
    concentrations_mol_l: Vec<Option<f64>>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExperimentArg {
    #[serde(default)]
    name: String,
    /// Temperature, if it differs from the one of the mechanism.
    temperature_c: Option<f64>,
    /// Initial concentrations that replace those of the mechanism.
    #[serde(default)]
    initial: Vec<Amount>,
    times_s: Vec<f64>,
    series: Vec<SeriesArg>,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum ParamKind {
    /// Fixed value of a rate constant.
    RateConstant,
    /// Arrhenius pre-exponential factor.
    ArrheniusA,
    /// Arrhenius activation energy, in kJ/mol.
    ActivationEnergy,
    /// Eyring activation enthalpy, in kJ/mol.
    ActivationEnthalpy,
    /// Eyring activation entropy, in J/(mol K).
    ActivationEntropy,
    /// Initial concentration of a species in every experiment.
    InitialConcentration,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ParamArg {
    kind: ParamKind,
    /// Name of the constant or of the species.
    name: String,
}

#[derive(Deserialize, JsonSchema)]
struct FitArgs {
    /// Measured data, replacing those of the project.
    experiments: Option<Vec<ExperimentArg>>,
    /// Parameters to fit; by default, the ones already chosen. Their current values are the
    /// starting point.
    parameters: Option<Vec<ParamArg>>,
    /// Write the fitted values into the mechanism.
    #[serde(default)]
    accept: bool,
    #[serde(flatten)]
    page: Page,
}

fn fit_data(c: &Ctx, a: FitArgs) -> Res {
    let old = current(c);
    let mut b = (*old).clone();
    b.module = Module::Kinetics;
    let m = engine::model(&b.kinetics.setup).map_err(fail)?.m;
    if let Some(list) = a.experiments {
        let mut data = Vec::new();
        for (i, e) in list.into_iter().enumerate() {
            let initial = inputs(&e.initial);
            known(&m, &initial)?;
            let name = if e.name.trim().is_empty() {
                format!("{}", i + 1)
            } else {
                e.name
            };
            if let Some(s) = e
                .series
                .iter()
                .find(|s| s.concentrations_mol_l.len() != e.times_s.len())
            {
                return Err(format!(
                    "Experiment \"{name}\": {} has {} values for {} times.",
                    s.species,
                    s.concentrations_mol_l.len(),
                    e.times_s.len()
                ));
            }
            let of = |s: SeriesArg| Observed {
                species: s.species.trim().into(),
                y: s.concentrations_mol_l,
            };
            data.push(Experiment {
                name,
                initial,
                celsius: e.temperature_c,
                t: e.times_s,
                series: e.series.into_iter().map(of).collect(),
            });
        }
        b.kinetics.data = data;
        b.views.remove(&Module::Kinetics);
    }
    if let Some(list) = a.parameters {
        let of = |p: ParamArg| {
            let n = p.name.trim().to_owned();
            match p.kind {
                ParamKind::RateConstant => KineticParam::Rate(n),
                ParamKind::ArrheniusA => KineticParam::Factor(n),
                ParamKind::ActivationEnthalpy => KineticParam::Enthalpy(n),
                ParamKind::ActivationEnergy => KineticParam::Energy(n),
                ParamKind::ActivationEntropy => KineticParam::Entropy(n),
                ParamKind::InitialConcentration => KineticParam::Initial(n),
            }
        };
        b.kinetics.params = list.into_iter().map(of).collect();
    }
    if b.kinetics.data.is_empty() {
        return Err("There are no measured data: pass experiments, or use import_data.".into());
    }
    if b.kinetics.params.is_empty() {
        return Err("Choose at least one parameter to fit.".into());
    }
    b.validate().map_err(fail)?;
    let r = solve_one(c, &b, b.module, Slot::KineticFit)?;
    let Some(f) = fit::value(&r, Slot::KineticFit) else {
        return Ok(unsolved(&r));
    };
    let mut v = fit::describe(&b, &r, f, &a.page)?;
    if a.accept {
        let k = &mut b.kinetics;
        accept_kinetics(&mut k.setup, &k.params, f);
    }
    v["accepted"] = a.accept.into();
    commit(c, "fit_kinetics", &old, &b)?;
    Ok(Out::new(answer(&r, v), fit::line(f)))
}
