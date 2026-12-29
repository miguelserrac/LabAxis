//! Cálculos de laboratorio.

use super::{
    show::{num, opt, unsolved},
    *,
};
use labaxis_chem::{balance::Equation, units};
use labaxis_core::{
    calc::{sheet_text, CalcResult},
    document::{CalcKind, CalcSection, Preparation, Quantity},
    Outcome,
};

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "molar_mass",
            "Molar mass",
            Effect::Edit,
            "Molar mass and composition of a formula, with hydrates, brackets and charges: \
             \"CuSO4·5H2O\" (a colon or an asterisk also works), \"Fe(CN)6-4\". Atomic weights from \
             CIAAW.",
            molar_mass,
        ),
        tool(
            "balance_equation",
            "Balance an equation",
            Effect::Edit,
            "Balance a chemical equation, ionic and redox ones too: \"MnO4- + Fe+2 + H+ -> Mn+2 + \
             Fe+3 + H2O\". With complete it adds the H2O, H+ or electrons that are missing.",
            balance,
        ),
        tool(
            "reaction_yield",
            "Limiting reactant and yield",
            Effect::Edit,
            "Limiting reactant, theoretical amounts and, if the mass obtained is given, the percent \
             yield. The equation is balanced first. Reactants without an amount are in excess.",
            reaction_yield,
        ),
        tool(
            "prepare_solution",
            "Prepare a solution",
            Effect::Edit,
            "Instructions to prepare a solution from a solid, or from a concentrated liquid reagent \
             if its density is given. Returns the amounts and the steps.",
            prepare,
        ),
        tool(
            "dilution",
            "Dilution",
            Effect::Edit,
            "Simple dilution to a target concentration, or a serial dilution if factor is given.",
            dilution,
        ),
    ]
}

/// Lleva el cálculo a la ventana y devuelve su resultado.
fn settle(c: &Ctx, tool: &str, f: impl FnOnce(&mut CalcSection)) -> Res {
    let old = current(c);
    let mut b = (*old).clone();
    b.module = Module::Calc;
    f(&mut b.calc);
    let (r, good) = propose(c, &b, Slot::Calc)?;
    let found = match r.get(&Slot::Calc).map(|o| &**o) {
        Some(Outcome::Calc(x)) => x.value.as_ref(),
        _ => None,
    };
    let (true, Some(x)) = (good, found) else {
        return Ok(unsolved(&r));
    };
    let (v, detail) = describe(x);
    commit(c, tool, &old, &b)?;
    Ok(Out::new(answer(&r, v), detail))
}

fn describe(x: &CalcResult) -> (Value, String) {
    match x {
        CalcResult::Mass(m) => (
            json!({
                "formula": m.formula,
                "molar_mass_g_mol": num(m.molar_mass),
                "charge": m.charge,
                "atomic_weights": "CIAAW abridged standard atomic weights (2024)",
                "elements": m.elements.iter()
                    .map(|(e, n, w, x)| json!({ "element": e, "atoms": num(*n),
                        "atomic_weight": w, "mass_percent": num(100.0 * x) }))
                    .collect::<Vec<_>>(),
            }),
            format!("{} g/mol", labaxis_chem::num::fixed(m.molar_mass, 3)),
        ),
        CalcResult::Balanced(e) => (json!({ "equation": e }), e.clone()),
        CalcResult::Yield(y) => (
            json!({
                "equation": y.equation,
                "limiting_reactant": y.rows.iter().find(|r| r.limiting).map(|r| &r.name),
                "percent_yield": opt(y.percent),
                "substances": y.rows.iter().map(|r| json!({
                    "name": r.name,
                    "role": if r.reactant { "reactant" } else { "product" },
                    "coefficient": num(r.coeff),
                    "molar_mass_g_mol": num(r.molar_mass),
                    "initial_mol": r.initial.map_or(json!("in excess"), num),
                    "final_mol": opt(r.moles),
                    "final_g": opt(r.grams),
                })).collect::<Vec<_>>(),
            }),
            y.equation.clone(),
        ),
        CalcResult::Sheet(s) => (
            json!({
                "title": en(&s.title),
                "values": s.values.iter()
                    .map(|(n, v, u)| json!({ "name": en(n), "value": num(*v), "unit": u }))
                    .collect::<Vec<_>>(),
                "steps": s.steps.iter().map(en).collect::<Vec<_>>(),
                "sheet": sheet_text(s, Lang::En),
            }),
            en(&s.title),
        ),
    }
}

#[derive(Deserialize, JsonSchema)]
struct MassArgs {
    formula: String,
}

fn molar_mass(c: &Ctx, a: MassArgs) -> Res {
    settle(c, "molar_mass", |x| {
        x.kind = CalcKind::MolarMass;
        x.formula = a.formula.trim().into();
    })
}

#[derive(Deserialize, JsonSchema)]
struct BalanceArgs {
    /// Reactants and products, such as "Fe + O2 -> Fe2O3".
    equation: String,
    /// Add missing H2O, H+ or electrons.
    #[serde(default)]
    complete: bool,
}

fn balance(c: &Ctx, a: BalanceArgs) -> Res {
    settle(c, "balance_equation", |x| {
        x.kind = CalcKind::Balance;
        x.equation = a.equation.trim().into();
        x.complete = a.complete;
    })
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Given {
    /// Reactant, as written in the equation.
    name: String,
    moles: Option<f64>,
    grams: Option<f64>,
    /// Concentration of a solution; needs volume_ml.
    concentration_mol_l: Option<f64>,
    volume_ml: Option<f64>,
}

impl Given {
    fn amount(&self) -> Result<units::Amount, String> {
        match (
            self.moles,
            self.grams,
            self.concentration_mol_l,
            self.volume_ml,
        ) {
            (Some(n), None, None, None) => Ok(units::Amount::Moles(n)),
            (None, Some(m), None, None) => Ok(units::Amount::Grams(m)),
            (None, None, Some(c), Some(v)) => Ok(units::Amount::Solution(c, v / 1000.0)),
            _ => Err(format!(
                "\"{}\": give moles, or grams, or concentration_mol_l with volume_ml.",
                self.name
            )),
        }
    }
}

#[derive(Deserialize, JsonSchema)]
struct YieldArgs {
    /// Reaction, balanced or not.
    equation: String,
    /// Amounts of the reactants. At least one.
    amounts: Vec<Given>,
    /// Grams obtained of the first product.
    obtained_g: Option<f64>,
}

fn reaction_yield(c: &Ctx, a: YieldArgs) -> Res {
    let eq = Equation::parse(&a.equation).map_err(fail)?;
    let mut list = vec![Quantity::default(); eq.left.len()];
    for g in &a.amounts {
        let i = eq.left.iter().position(|t| t.name == g.name.trim());
        let i = i.ok_or_else(|| {
            let l: Vec<&str> = eq.left.iter().map(|t| t.name.as_str()).collect();
            format!("\"{}\" is not a reactant: {}.", g.name, l.join(", "))
        })?;
        list[i].amount = Some(g.amount()?);
    }
    settle(c, "reaction_yield", |x| {
        x.kind = CalcKind::Yield;
        x.equation = a.equation.trim().into();
        x.quantities = list;
        x.obtained = a.obtained_g;
    })
}

#[derive(Deserialize, JsonSchema)]
struct PrepareArgs {
    /// Formula of the substance that is weighed or measured, with its hydration water.
    formula: String,
    concentration_mol_l: f64,
    /// Final volume in mL.
    volume_ml: f64,
    /// Purity by mass in %; 100 by default. For a liquid reagent, its concentration by mass.
    purity_percent: Option<f64>,
    /// Density in g/mL of a liquid reagent. Omit it for a solid.
    density_g_ml: Option<f64>,
}

fn prepare(c: &Ctx, a: PrepareArgs) -> Res {
    settle(c, "prepare_solution", |x| {
        x.kind = CalcKind::Solution;
        x.preparation = Preparation {
            formula: a.formula.trim().into(),
            molarity: a.concentration_mol_l,
            volume: a.volume_ml,
            liquid: a.density_g_ml.is_some(),
            purity: a.purity_percent.unwrap_or(100.0),
            density: a.density_g_ml.unwrap_or(1.0),
        };
    })
}

#[derive(Deserialize, JsonSchema)]
struct DilutionArgs {
    /// Concentration of the stock solution in mol/L.
    stock_mol_l: f64,
    /// Final concentration in mol/L, for a simple dilution.
    target_mol_l: Option<f64>,
    /// Final volume in mL; in a serial dilution, the volume of each tube.
    volume_ml: f64,
    /// Dilution factor of each step (10 means 1:10), for a serial dilution.
    factor: Option<f64>,
    /// Number of steps of the serial dilution; 5 by default.
    steps: Option<usize>,
}

fn dilution(c: &Ctx, a: DilutionArgs) -> Res {
    if a.target_mol_l.is_some() == a.factor.is_some() {
        return Err("Give either target_mol_l or factor.".into());
    }
    settle(c, "dilution", |x| {
        x.stock = a.stock_mol_l;
        x.volume = a.volume_ml;
        if let Some(t) = a.target_mol_l {
            x.kind = CalcKind::Dilution;
            x.molarity = t;
        }
        if let Some(f) = a.factor {
            x.kind = CalcKind::Serial;
            x.factor = f;
            x.steps = a.steps.unwrap_or(5);
        }
    })
}
