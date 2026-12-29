//! Valoraciones y su ajuste a datos.

use super::{
    equilibrium::merge,
    show::{num, opt, summary, unsolved},
    *,
};
use labaxis_core::{document::Companion, Outcome};
use labaxis_data::{fold, indicators};
use labaxis_solve::{
    fitting::{accept_titration, TitrationData, TitrationParam},
    system::Input,
    titration::{self as engine, Signal, Titration},
};

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "simulate_titration",
            "Simulate a titration",
            Effect::Edit,
            "Titrate the current solution: one equilibrium per added volume, with dilution. Returns \
             the equivalence points, the Gran plots and a page of the curve. Works for acid-base, \
             complexometric (signal p_free), precipitation (p_free, with solids allowed) and redox \
             titrations (signal potential, with the elements coupled). Arguments left out keep the \
             current values. Example: {\"titrant\": [{\"name\": \"NaOH\", \"concentration_mol_l\": \
             0.1}]}.",
            simulate,
        ),
        tool(
            "fit_titration",
            "Fit a titration",
            Effect::Edit,
            "Fit the titration model to measured data by least squares: concentrations, pKa, log K, \
             standard potentials, electrode offset, blank and volume zero. The sample is the \
             current solution and the titrant is the one of simulate_titration, whose values are \
             the starting point. Returns standard errors, 95% confidence intervals, correlations \
             and residuals. Without data, it uses the data already in the project.",
            fit_data,
        ),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum SignalArg {
    Ph,
    /// Potential in V against the standard hydrogen electrode.
    Potential,
    /// -log10 of the concentration of signal_species, such as pCa.
    PFree,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum PanelArg {
    None,
    Derivative,
    Gran,
    Species,
}

impl From<PanelArg> for Companion {
    fn from(p: PanelArg) -> Companion {
        match p {
            PanelArg::None => Companion::None,
            PanelArg::Derivative => Companion::Derivative,
            PanelArg::Gran => Companion::Gran,
            PanelArg::Species => Companion::Species,
        }
    }
}

// Montaje de la valoración.
#[derive(Default, Deserialize, JsonSchema)]
struct Setup {
    /// Volume of the sample in mL.
    sample_volume_ml: Option<f64>,
    /// Composition of the titrant.
    titrant: Option<Vec<Amount>>,
    /// Last volume added, in mL.
    end_volume_ml: Option<f64>,
    signal: Option<SignalArg>,
    /// Species followed when signal is p_free, such as "Ca+2".
    signal_species: Option<String>,
}

impl Setup {
    fn apply(self, t: &mut Titration) -> Result<(), String> {
        if let Some(x) = self.sample_volume_ml {
            t.volume = x;
        }
        if let Some(v) = self.titrant {
            let of = |a: Amount| Input {
                name: a.name.trim().into(),
                total: a.concentration_mol_l,
            };
            t.titrant = v.into_iter().map(of).collect();
        }
        if let Some(x) = self.end_volume_ml {
            t.end = x;
        }
        let species = self.signal_species.map(|s| s.trim().to_owned());
        match (self.signal, species) {
            (Some(SignalArg::Ph), None) => t.signal = Signal::Ph,
            (Some(SignalArg::Potential), None) => t.signal = Signal::Potential,
            (Some(SignalArg::PFree) | None, Some(s)) => t.signal = Signal::Free(s),
            (Some(SignalArg::PFree), None) => {
                return Err("signal_species is needed when signal is p_free.".into())
            }
            (Some(_), Some(_)) => {
                return Err("signal_species is only for the p_free signal.".into())
            }
            (None, None) => {}
        }
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema)]
struct SimulateArgs {
    #[serde(flatten)]
    setup: Setup,
    /// Points before refinement, 20 to 1000.
    #[schemars(range(min = 20, max = 1000))]
    points: Option<usize>,
    /// Visual indicator whose colour change is marked, such as "Phenolphthalein"; "none" removes
    /// it. Only a guide: it does not change the results.
    indicator: Option<String>,
    /// Second plot under the curve.
    panel: Option<PanelArg>,
    #[serde(flatten)]
    page: Page,
}

/// Indicador por su nombre en cualquiera de los dos idiomas.
fn indicator(text: &str) -> Result<Option<String>, String> {
    let q = fold(text.trim());
    if q == "none" || q.is_empty() {
        return Ok(None);
    }
    let all = indicators();
    let exact = all.iter().find(|i| fold(i.en) == q || fold(i.es) == q);
    let found = exact.or_else(|| {
        all.iter()
            .find(|i| fold(i.en).starts_with(&q) || fold(i.es).starts_with(&q))
    });
    match found {
        Some(i) => Ok(Some(i.es.to_owned())),
        None => {
            let list: Vec<&str> = all.iter().map(|i| i.en).collect();
            Err(format!(
                "There is no indicator \"{text}\". Available: {}.",
                list.join(", ")
            ))
        }
    }
}

/// Copia del documento lista para una valoración nueva.
fn prepare(old: &Document, setup: Setup) -> Result<Document, String> {
    let mut b = old.clone();
    b.module = Module::Titration;
    setup.apply(&mut b.titration.setup)?;
    if b.titration.setup != old.titration.setup {
        b.views.remove(&Module::Titration);
    }
    engine::problem(&b.system, &b.titration.setup).map_err(fail)?;
    Ok(b)
}

fn simulate(c: &Ctx, a: SimulateArgs) -> Res {
    let old = current(c);
    let mut b = prepare(&old, a.setup)?;
    if let Some(n) = a.points {
        if !(20..=1000).contains(&n) {
            return Err("points must be between 20 and 1000.".into());
        }
        b.titration.setup.points = n;
    }
    if let Some(i) = &a.indicator {
        b.titration.setup.indicator = indicator(i)?;
    }
    if let Some(p) = a.panel {
        b.titration.companion = p.into();
    }
    let (r, good) = propose(c, "simulate_titration", &old, &b, Slot::Titration)?;
    let curve = match r.get(&Slot::Titration).map(|o| &**o) {
        Some(Outcome::Titration(x)) => x.value.as_ref(),
        _ => None,
    };
    let (true, Some(x)) = (good, curve) else {
        return Ok(unsolved(&r));
    };
    let points: Vec<Value> = x
        .equivalence
        .iter()
        .map(|e| {
            json!({ "volume_ml": num(e.volume), "signal": num(e.signal), "ph": num(e.ph),
                    "slope_per_ml": num(e.slope) })
        })
        .collect();
    let gran: Vec<Value> = x
        .gran
        .iter()
        .filter(|g| g.volume.is_some())
        .map(|g| {
            json!({ "function": g.kind, "equivalence_volume_ml": opt(g.volume),
                    "line_from_ml": num(g.from), "line_to_ml": num(g.to), "r_squared": num(g.r2) })
        })
        .collect();
    let detail = match &x.equivalence[..] {
        [] => "no equivalence point".to_owned(),
        l => {
            let v: Vec<String> = l
                .iter()
                .map(|e| format!("{} mL", labaxis_chem::num::fixed(e.volume, 2)))
                .collect();
            v.join(", ")
        }
    };
    let mut v = json!({
        "titration": describe(&b.titration.setup),
        "equivalence_points": points,
        "gran_plots": gran,
        "gaps": x.gaps,
    });
    if let Some(t) = show::find(&b, &r, "curve") {
        v["curve"] = page(
            &t,
            &Page {
                series: None,
                ..a.page.clone()
            },
        )?;
    }
    if let Some(t) = show::find(&b, &r, "titration_species") {
        merge(&mut v, summary(&t));
        if a.page.series.is_some() {
            v["species_points"] = page(&t, &a.page)?;
        }
    }
    Ok(Out::new(answer(&r, v), detail))
}

/// El montaje con los nombres que aceptan las herramientas.
pub(super) fn describe(t: &Titration) -> Value {
    let (signal, species) = match &t.signal {
        Signal::Ph => ("ph", None),
        Signal::Potential => ("potential", None),
        Signal::Free(s) => ("p_free", Some(s)),
    };
    let shown = t.indicator.as_deref();
    let shown = indicators().iter().find(|i| Some(i.es) == shown);
    json!({
        "sample_volume_ml": t.volume,
        "titrant": t.titrant.iter()
            .map(|i| json!({ "name": i.name, "concentration_mol_l": i.total })).collect::<Vec<_>>(),
        "end_volume_ml": t.end,
        "signal": signal,
        "signal_species": species,
        "points": t.points,
        "indicator": shown.map(|i| i.en),
    })
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum ParamKind {
    /// Concentration of a substance of the sample, in mol/L.
    SampleConcentration,
    /// Concentration of a substance of the titrant, in mol/L.
    TitrantConcentration,
    /// pKa of an acid, given by its protonated species.
    Pka,
    /// log K of a species or solid as the database writes it.
    LogK,
    /// Standard potential in V of the couple that defines a species.
    StandardPotential,
    /// Constant added to the signal: electrode E° or pH offset.
    Offset,
    /// Titrant used by the blank, in mL.
    Blank,
    /// Volume already added when the burette reads zero, in mL.
    VolumeZero,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ParamArg {
    kind: ParamKind,
    /// Substance or species it refers to. Not used with offset, blank and volume_zero.
    name: Option<String>,
}

impl ParamArg {
    fn build(self) -> Result<TitrationParam, String> {
        let named = |n: Option<String>| {
            n.map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty())
                .ok_or("This parameter needs a name: the substance or species it refers to.")
        };
        Ok(match self.kind {
            ParamKind::SampleConcentration => TitrationParam::Sample(named(self.name)?),
            ParamKind::TitrantConcentration => TitrationParam::Titrant(named(self.name)?),
            ParamKind::Pka => TitrationParam::Pka(named(self.name)?),
            ParamKind::LogK => TitrationParam::LogK(named(self.name)?),
            ParamKind::StandardPotential => TitrationParam::Potential(named(self.name)?),
            ParamKind::Offset => TitrationParam::Offset,
            ParamKind::Blank => TitrationParam::Blank,
            ParamKind::VolumeZero => TitrationParam::VolumeZero,
        })
    }
}

#[derive(Deserialize, JsonSchema)]
struct FitArgs {
    #[serde(flatten)]
    setup: Setup,
    /// Volumes added, in mL. Give it together with readings.
    volumes_ml: Option<Vec<f64>>,
    /// Measured signal at each volume: pH, V or p_free, as the signal says.
    readings: Option<Vec<f64>>,
    /// Parameters to fit; by default, the ones already chosen.
    parameters: Option<Vec<ParamArg>>,
    /// Write the fitted concentrations into the project. Fitted constants are never written: add
    /// them with add_custom_reaction and their source.
    #[serde(default)]
    accept: bool,
    #[serde(flatten)]
    page: Page,
}

fn fit_data(c: &Ctx, a: FitArgs) -> Res {
    let old = current(c);
    let mut b = prepare(&old, a.setup)?;
    let data: &mut TitrationData = &mut b.titration.data;
    match (a.volumes_ml, a.readings) {
        (Some(v), Some(y)) => {
            if v.len() != y.len() {
                return Err(format!(
                    "volumes_ml has {} values and readings {}: they must have the same length.",
                    v.len(),
                    y.len()
                ));
            }
            (data.v, data.y) = (v, y);
            b.views.remove(&Module::Titration);
        }
        (None, None) => {}
        _ => return Err("Give volumes_ml and readings together.".into()),
    }
    if let Some(p) = a.parameters {
        data.params = p
            .into_iter()
            .map(ParamArg::build)
            .collect::<Result<_, _>>()?;
    }
    if data.v.is_empty() {
        return Err(
            "There are no measured data: pass volumes_ml and readings, or use import_data.".into(),
        );
    }
    if data.params.is_empty() {
        return Err("Choose at least one parameter to fit.".into());
    }
    b.validate().map_err(fail)?;
    let r = solve_one(c, &b, b.module, Slot::TitrationFit)?;
    let Some(f) = fit::value(&r, Slot::TitrationFit) else {
        return Ok(unsolved(&r));
    };
    let mut v = json!({ "titration": describe(&b.titration.setup) });
    merge(&mut v, fit::describe(&b, &r, f, &a.page)?);
    if a.accept {
        let t = &mut b.titration;
        accept_titration(&mut b.system, &mut t.setup, &t.data, f);
    }
    v["accepted"] = a.accept.into();
    // El ajuste no declara sus constantes: son las de la curva calculada.
    let curve = solve_one(c, &b, b.module, Slot::Titration)?;
    commit(c, "fit_titration", &old, &b)?;
    let mut v = answer(&r, v);
    show::put_constants(&mut v, &jobs::constants(&curve));
    Ok(Out::new(v, fit::line(f)))
}
