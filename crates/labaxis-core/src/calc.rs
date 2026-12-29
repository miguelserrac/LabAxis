//! Cálculos de laboratorio: masas molares, ecuaciones, rendimiento y
//! disoluciones.

use crate::document::{CalcKind, CalcSection};
use labaxis_chem::{
    balance::{balance, theoretical, Equation},
    num, solutions, Formula, Lang, Msg,
};
use labaxis_data::weight;
use labaxis_solve::report::Checked;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mass {
    pub formula: String,
    /// g/mol
    pub molar_mass: f64,
    pub charge: i32,
    /// Elemento, átomos, peso atómico y fracción en masa.
    pub elements: Vec<(String, f64, f64, f64)>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Participant {
    pub name: String,
    pub coeff: f64,
    pub molar_mass: f64,
    pub reactant: bool,
    /// Moles iniciales; `None` si está en exceso.
    pub initial: Option<f64>,
    pub moles: Option<f64>,
    pub grams: Option<f64>,
    pub limiting: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct YieldResult {
    pub equation: String,
    pub rows: Vec<Participant>,
    /// Rendimiento del primer producto, en %.
    pub percent: Option<f64>,
}

/// Hoja de preparación: datos y pasos.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sheet {
    pub title: Msg,
    /// Magnitud, valor y unidad.
    pub values: Vec<(Msg, f64, String)>,
    pub steps: Vec<Msg>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CalcResult {
    Mass(Mass),
    /// Ecuación ajustada, en texto.
    Balanced(String),
    Yield(YieldResult),
    Sheet(Sheet),
}

pub fn molar_mass(formula: &str) -> Result<Mass, Msg> {
    let f = Formula::parse(formula)?;
    let m = f.mass(&weight)?;
    let parts = f.mass_fractions(&weight)?;
    Ok(Mass {
        formula: formula.trim().to_owned(),
        molar_mass: m,
        charge: f.charge,
        elements: parts
            .into_iter()
            .map(|(e, x)| {
                let n = f.count(&e);
                let w = weight(&e).unwrap_or(f64::NAN);
                (e, n, w, x)
            })
            .collect(),
    })
}

pub fn run(c: &CalcSection) -> Checked<CalcResult> {
    let r = match c.kind {
        CalcKind::MolarMass => molar_mass(&c.formula).map(CalcResult::Mass),
        CalcKind::Balance => Equation::parse(&c.equation)
            .and_then(|e| balance(&e, c.complete))
            .map(|e| CalcResult::Balanced(e.text())),
        CalcKind::Yield => reaction_yield(c).map(CalcResult::Yield),
        CalcKind::Solution => prepare(c).map(CalcResult::Sheet),
        CalcKind::Dilution => dilute(c).map(CalcResult::Sheet),
        CalcKind::Serial => serial(c).map(CalcResult::Sheet),
    };
    let mut notes = Vec::new();
    if matches!(
        c.kind,
        CalcKind::MolarMass | CalcKind::Yield | CalcKind::Solution
    ) {
        notes.push(Msg::new(
            "weights",
            "Pesos atómicos estándar abreviados de la CIAAW (2024).",
            "CIAAW abridged standard atomic weights (2024).",
        ));
    }
    match r {
        Ok(CalcResult::Yield(y)) => {
            let mut w = Vec::new();
            if y.percent.is_some_and(|p| p > 100.0) {
                w.push(Msg::new(
                    "over_100",
                    "El rendimiento supera el 100 %: el producto puede estar húmedo o impuro, o hay un error en los datos.",
                    "The yield exceeds 100%: the product may be wet or impure, or the data are wrong.",
                ));
            }
            Checked::new(CalcResult::Yield(y), w, notes)
        }
        Ok(v) => Checked::new(v, Vec::new(), notes),
        Err(e) => Checked::failed(e),
    }
}

fn reaction_yield(c: &CalcSection) -> Result<YieldResult, Msg> {
    if c.obtained.is_some_and(|o| !(o >= 0.0 && o.is_finite())) {
        return Err(Msg::new(
            "obtained",
            "La masa obtenida no puede ser negativa.",
            "The mass obtained cannot be negative.",
        ));
    }
    let eq = balance(&Equation::parse(&c.equation)?, false)?;
    let mass = |n: &str| Formula::parse(n)?.mass(&weight);
    let mut moles = Vec::new();
    for (i, t) in eq.left.iter().enumerate() {
        let q = c.quantities.get(i).and_then(|q| q.amount);
        moles.push(match q {
            Some(a) => Some(a.moles(mass(&t.name)?)),
            None => None,
        });
    }
    let y = theoretical(&eq, &moles)?;
    let mut rows = Vec::new();
    for (i, t) in eq.left.iter().enumerate() {
        let m = mass(&t.name)?;
        let left = moles[i].map(|_| y.left_over[i]);
        rows.push(Participant {
            name: t.name.clone(),
            coeff: t.coeff,
            molar_mass: m,
            reactant: true,
            initial: moles[i],
            moles: left,
            grams: left.map(|n| n * m),
            limiting: i == y.limiting,
        });
    }
    for (t, n) in eq.right.iter().zip(&y.products) {
        let m = mass(&t.name)?;
        rows.push(Participant {
            name: t.name.clone(),
            coeff: t.coeff,
            molar_mass: m,
            reactant: false,
            initial: Some(0.0),
            moles: Some(*n),
            grams: Some(n * m),
            limiting: false,
        });
    }
    let best = rows.iter().find(|r| !r.reactant).and_then(|r| r.grams);
    let percent = c
        .obtained
        .zip(best.filter(|b| *b > 0.0))
        .map(|(o, b)| 100.0 * o / b);
    Ok(YieldResult {
        equation: eq.text(),
        rows,
        percent,
    })
}

/// Volumen en mL con las cifras habituales de laboratorio.
fn ml(v: f64) -> String {
    num::sig(v, 4)
}

fn prepare(c: &CalcSection) -> Result<Sheet, Msg> {
    let p = &c.preparation;
    let name = labaxis_chem::pretty(&p.formula);
    let mm = Formula::parse(&p.formula)?.mass(&weight)?;
    let litres = p.volume / 1000.0;
    let (cc, v) = (num::sig(p.molarity, 4), ml(p.volume));
    let title = Msg::new(
        "solution",
        format!("{v} mL de {name} {cc} mol/L"),
        format!("{v} mL of {cc} mol/L {name}"),
    );
    let molar = (
        Msg::new("mm", "Masa molar", "Molar mass"),
        mm,
        "g/mol".to_owned(),
    );
    let mark = Msg::new(
        "mark",
        format!("Pasa la disolución al matraz aforado de {v} mL, con los lavados, y enrasa con agua a la temperatura de aforo."),
        format!("Transfer to the {v} mL volumetric flask with the rinsings and fill to the mark with water at the calibration temperature."),
    );
    let mix = Msg::new(
        "mix",
        "Tapa, homogeneiza por inversión y etiqueta con nombre, concentración y fecha.",
        "Stopper, mix by inversion and label with name, concentration and date.",
    );
    if p.liquid {
        let r = solutions::from_stock(mm, p.purity / 100.0, p.density, p.molarity, litres)?;
        let take = ml(1000.0 * r.litres);
        return Ok(Sheet {
            title,
            values: vec![
                (Msg::new("take", "Volumen de reactivo", "Reagent volume"), 1000.0 * r.litres, "mL".into()),
                (Msg::new("grams", "Masa de reactivo", "Reagent mass"), r.grams, "g".into()),
                (Msg::new("stock", "Concentración del reactivo", "Reagent concentration"), r.stock, "mol/L".into()),
                molar,
            ],
            steps: vec![
                Msg::new("safety", "Consulta la ficha de seguridad del reactivo. Con ácidos o bases concentrados, trabaja en vitrina con guantes y gafas.", "Read the safety data sheet of the reagent. With concentrated acids or bases, work in a fume hood with gloves and goggles."),
                Msg::new("water", format!("Pon agua en un vaso, aproximadamente la mitad del volumen final ({} mL).", ml(p.volume / 2.0)), format!("Put water in a beaker, about half of the final volume ({} mL).", ml(p.volume / 2.0))),
                Msg::new("take", format!("Mide {take} mL del reactivo ({} % en masa, {} g/mL) y añádelos despacio sobre el agua, nunca al revés. Deja enfriar.", num::sig(p.purity, 4), num::sig(p.density, 4)), format!("Measure {take} mL of the reagent ({}% by mass, {} g/mL) and add it slowly to the water, never the other way round. Let it cool.", num::sig(p.purity, 4), num::sig(p.density, 4))),
                mark,
                mix,
            ],
        });
    }
    let r = solutions::from_solid(mm, p.molarity, litres, p.purity / 100.0)?;
    let g = num::sig(r.grams, 5);
    Ok(Sheet {
        title,
        values: vec![
            (Msg::new("weigh", "Masa que hay que pesar", "Mass to weigh"), r.grams, "g".into()),
            (Msg::new("moles", "Cantidad de sustancia", "Amount of substance"), r.moles, "mol".into()),
            molar,
        ],
        steps: vec![
            Msg::new("safety", "Consulta la ficha de seguridad del producto.", "Read the safety data sheet of the product."),
            Msg::new("weigh", format!("Pesa {g} g de {name} (riqueza {} %).", num::sig(p.purity, 4)), format!("Weigh {g} g of {name} (purity {}%).", num::sig(p.purity, 4))),
            Msg::new("dissolve", format!("Disuelve en un vaso con unos {} mL de agua. Si la disolución se calienta o se enfría, espera a que vuelva a temperatura ambiente.", ml(p.volume * 0.6)), format!("Dissolve in a beaker with about {} mL of water. If the solution warms up or cools down, wait until it returns to room temperature.", ml(p.volume * 0.6))),
            mark,
            mix,
        ],
    })
}

fn dilute(c: &CalcSection) -> Result<Sheet, Msg> {
    let l = solutions::dilution(c.stock, c.molarity, c.volume / 1000.0)?;
    let take = 1000.0 * l;
    let (a, b, v) = (num::sig(c.stock, 4), num::sig(c.molarity, 4), ml(c.volume));
    Ok(Sheet {
        title: Msg::new(
            "dilution",
            format!("{v} mL de {b} mol/L a partir de {a} mol/L"),
            format!("{v} mL of {b} mol/L from {a} mol/L"),
        ),
        values: vec![
            (
                Msg::new("take", "Volumen de disolución inicial", "Stock volume"),
                take,
                "mL".into(),
            ),
            (
                Msg::new("water", "Agua (aproximada)", "Water (approximate)"),
                c.volume - take,
                "mL".into(),
            ),
            (
                Msg::new("factor", "Factor de dilución", "Dilution factor"),
                c.stock / c.molarity,
                String::new(),
            ),
        ],
        steps: vec![
            Msg::new(
                "take",
                format!(
                    "Toma {} mL de la disolución inicial con pipeta aforada.",
                    ml(take)
                ),
                format!(
                    "Take {} mL of the stock solution with a volumetric pipette.",
                    ml(take)
                ),
            ),
            Msg::new(
                "mark",
                format!("Viértelos en un matraz aforado de {v} mL y enrasa con agua."),
                format!("Transfer to a {v} mL volumetric flask and fill to the mark with water."),
            ),
            Msg::new(
                "mix",
                "Tapa y homogeneiza por inversión.",
                "Stopper and mix by inversion.",
            ),
        ],
    })
}

fn serial(c: &CalcSection) -> Result<Sheet, Msg> {
    let s = solutions::serial(c.stock, c.factor, c.steps, c.volume / 1000.0)?;
    let first = s[0];
    let (t, d) = (ml(1000.0 * first.transfer), ml(1000.0 * first.diluent));
    Ok(Sheet {
        title: Msg::new(
            "serial",
            format!("{} diluciones 1:{} desde {} mol/L", s.len(), num::sig(c.factor, 4), num::sig(c.stock, 4)),
            format!("{} dilutions 1:{} from {} mol/L", s.len(), num::sig(c.factor, 4), num::sig(c.stock, 4)),
        ),
        values: s
            .iter()
            .enumerate()
            .map(|(i, x)| {
                (Msg::new("tube", format!("Tubo {}", i + 1), format!("Tube {}", i + 1)), x.molarity, "mol/L".into())
            })
            .collect(),
        steps: vec![
            Msg::new("diluent", format!("Pon {d} mL de disolvente en cada uno de los {} tubos.", s.len()), format!("Put {d} mL of solvent in each of the {} tubes.", s.len())),
            Msg::new("first", format!("Pasa {t} mL de la disolución inicial al tubo 1 y homogeneiza."), format!("Transfer {t} mL of the stock solution to tube 1 and mix.")),
            Msg::new("next", format!("Pasa {t} mL del tubo 1 al 2, homogeneiza y repite hasta el último. Cambia de punta en cada paso."), format!("Transfer {t} mL from tube 1 to tube 2, mix, and repeat until the last one. Change the tip at every step.")),
        ],
    })
}

/// Hoja en texto, para copiar o imprimir.
pub fn sheet_text(s: &Sheet, l: Lang) -> String {
    let mut o = format!("{}\n\n", s.title.text(l));
    for (n, v, u) in &s.values {
        o += &format!("{}: {} {u}\n", n.text(l), num::sig(*v, 5));
    }
    o.push('\n');
    for (i, p) in s.steps.iter().enumerate() {
        o += &format!("{}. {}\n", i + 1, p.text(l));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Quantity;
    use labaxis_chem::units::Amount;

    #[test]
    fn copper_sulfate_pentahydrate() {
        let m = molar_mass("CuSO4·5H2O").unwrap();
        assert!((m.molar_mass - 249.68).abs() < 0.01, "{}", m.molar_mass);
        let sum: f64 = m.elements.iter().map(|e| e.3).sum();
        assert!((sum - 1.0).abs() < 1e-12);
    }

    #[test]
    fn yield_and_limiting_reactant() {
        let c = CalcSection {
            kind: CalcKind::Yield,
            equation: "N2 + H2 -> NH3".into(),
            quantities: vec![
                Quantity {
                    amount: Some(Amount::Moles(1.0)),
                },
                Quantity {
                    amount: Some(Amount::Moles(1.5)),
                },
            ],
            obtained: Some(20.0),
            ..Default::default()
        };
        let r = run(&c);
        assert_eq!(r.warnings[0].code, "over_100");
        let Some(CalcResult::Yield(y)) = r.value else {
            panic!()
        };
        assert!(y.rows[1].limiting && y.rows[0].moles == Some(0.5));
        assert_eq!(y.rows[2].moles, Some(1.0));
    }

    #[test]
    fn impossible_amounts_are_refused() {
        let mut c = CalcSection {
            kind: CalcKind::Yield,
            equation: "N2 + H2 -> NH3".into(),
            quantities: vec![Quantity {
                amount: Some(Amount::Moles(1.0)),
            }],
            obtained: Some(-20.0),
            ..Default::default()
        };
        assert_eq!(run(&c).warnings[0].code, "obtained");
        c.kind = CalcKind::Solution;
        c.preparation.formula = "HCl".into();
        c.preparation.liquid = true;
        c.preparation.density = 1190.0;
        assert_eq!(run(&c).warnings[0].code, "density");
        c.preparation.density = 1.19;
        c.preparation.molarity = 1e308;
        assert!(run(&c).value.is_none());
    }

    #[test]
    fn sheets() {
        let mut c = CalcSection {
            kind: CalcKind::Solution,
            preparation: crate::document::Preparation {
                formula: "HCl".into(),
                molarity: 0.1,
                volume: 1000.0,
                liquid: true,
                purity: 37.0,
                density: 1.19,
            },
            ..Default::default()
        };
        let Some(CalcResult::Sheet(s)) = run(&c).value else {
            panic!()
        };
        // 1190 g/L · 0,37 / 36,46 g/mol = 12,08 mol/L.
        assert!((s.values[2].1 - 12.076).abs() < 0.01, "{:?}", s.values);
        assert!((s.values[0].1 - 8.28).abs() < 0.01);
        c.kind = CalcKind::Serial;
        let Some(CalcResult::Sheet(s)) = run(&c).value else {
            panic!()
        };
        assert_eq!(s.values.len(), 5);
        assert!(sheet_text(&s, Lang::Es).contains("Tubo 5: 1.0000e-5 mol/L"));
        c.kind = CalcKind::Dilution;
        c.molarity = 2.0;
        assert_eq!(run(&c).warnings[0].code, "dilution");
    }
}
