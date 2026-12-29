//! Termoquímica: ΔH°, ΔS° y ΔG° de una reacción, K(T) y su ajuste.

use crate::{
    activity::{LN10, R},
    build::{combine, Constant},
    fitting::{self, FitReport, Fitted},
    report::Checked,
};
use labaxis_chem::{balance::Equation, num, Msg};
use labaxis_data::{substances_of, Substance};
use labaxis_numeric::fit::{fit, Param};
use serde::{Deserialize, Serialize};

pub const T0: f64 = 298.15;

/// Sustancia de las tablas NBS usada en una reacción.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TermRow {
    pub coeff: f64,
    pub formula: String,
    pub state: String,
    pub name: String,
    pub delta_h: Option<f64>,
    pub delta_g: Option<f64>,
    pub entropy: Option<f64>,
    pub cp: Option<f64>,
    pub erratum: bool,
}

/// Magnitudes a 298,15 K y 1 bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Values {
    /// kJ/mol
    pub dh: Option<f64>,
    /// J/(mol·K)
    pub ds: Option<f64>,
    /// kJ/mol
    pub dg: Option<f64>,
    /// J/(mol·K)
    pub dcp: Option<f64>,
    pub log_k: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reaction {
    pub equation: String,
    /// Con las tablas NBS.
    pub nbs: Option<Values>,
    pub terms: Vec<TermRow>,
    /// Con las constantes de equilibrio de la base.
    pub base: Option<Values>,
    pub constants: Vec<Constant>,
}

pub fn log_k(dg: f64, kelvin: f64) -> f64 {
    -1000.0 * dg / (R * kelvin * LN10)
}

pub fn delta_g(log_k: f64, kelvin: f64) -> f64 {
    -R * kelvin * LN10 * log_k / 1000.0
}

/// Estado escrito entre paréntesis al final: `CaCO3(s, calcite)`, `CO2(g)`.
fn split_state(name: &str) -> (&str, Option<&str>) {
    if let Some(body) = name.strip_suffix(')') {
        if let Some((f, s)) = body.rsplit_once('(') {
            let code = s.split(',').next().unwrap_or("").trim();
            let c = code.trim_end_matches(|c: char| c.is_ascii_digit());
            if !f.is_empty()
                && matches!(
                    c,
                    "s" | "l" | "g" | "aq" | "cr" | "am" | "vit" | "ai" | "ao"
                )
            {
                return (f, Some(s));
            }
        }
    }
    (name, None)
}

/// Fila de las tablas para un término.
fn find(name: &str) -> Result<&'static Substance, Msg> {
    let (formula, state) = split_state(name);
    let (code, label) = match state {
        Some(s) => match s.split_once(',') {
            Some((a, b)) => (Some(a.trim()), b.trim()),
            None => (Some(s), ""),
        },
        // Un ion solo puede estar disuelto.
        None if labaxis_data::charge(formula) != 0 => (Some("aq"), ""),
        None => (None, ""),
    };
    let all = substances_of(formula, code);
    let all: Vec<&Substance> = all
        .into_iter()
        .filter(|s| label.is_empty() || s.name.eq_ignore_ascii_case(label))
        .collect();
    if all.is_empty() {
        return Err(Msg::new(
            "no_substance",
            format!("Las tablas NBS no tienen {name}."),
            format!("The NBS tables do not have {name}."),
        ));
    }
    let mut states: Vec<&str> = all.iter().map(|s| s.state).collect();
    states.sort_unstable();
    states.dedup();
    let group = |s: &str| {
        let c = s.trim_end_matches(|c: char| c.is_ascii_digit());
        match c {
            "cr" | "am" | "vit" => "s".to_owned(),
            "ao" | "ai" => "aq".to_owned(),
            c => c.to_owned(),
        }
    };
    let mut groups: Vec<String> = states.iter().map(|s| group(s)).collect();
    groups.sort();
    groups.dedup();
    if code.is_none() && groups.len() > 1 {
        let list: Vec<String> = groups.iter().map(|g| format!("{formula}({g})")).collect();
        return Err(Msg::new(
            "state",
            format!("Indica el estado de {formula}: {}.", list.join(", ")),
            format!("Give the state of {formula}: {}.", list.join(", ")),
        ));
    }
    // La forma principal es la primera: cr antes que cr2, y ao (especie
    // molecular) antes que ai (iones separados). Se prefiere la que tiene ΔfG°.
    let rank = |s: &Substance| {
        let c = s.state;
        let form = match c.trim_end_matches(|c: char| c.is_ascii_digit()) {
            "ao" | "cr" => 0,
            "ai" => 1,
            _ => 2,
        };
        (s.delta_g.is_none(), s.delta_h.is_none(), form, c.len())
    };
    all.into_iter()
        .min_by_key(|s| rank(s))
        .ok_or_else(|| Msg::new("no_substance", "No hay datos.", "There are no data."))
}

/// Magnitudes de una reacción ajustada, con las tablas NBS y con la base.
pub fn reaction(text: &str) -> Checked<Reaction> {
    Checked::from_result(run(text))
}

fn run(text: &str) -> Result<Checked<Reaction>, Msg> {
    let eq = Equation::parse(text)?;
    let plain = Equation {
        left: eq.left.iter().map(strip).collect(),
        right: eq.right.iter().map(strip).collect(),
    };
    let (elements, charge) = plain.defects()?;
    if !elements.is_empty() || charge != 0.0 {
        return Err(Msg::new(
            "unbalanced",
            "La reacción no está ajustada: usa «Ajustar» para corregir los coeficientes.",
            "The reaction is not balanced: use \"Balance\" to fix the coefficients.",
        ));
    }
    let mut w = Vec::new();
    let mut notes = Vec::new();
    let mut terms = Vec::new();
    let mut problem = None;
    let mut v = Values {
        dh: Some(0.0),
        ds: Some(0.0),
        dg: Some(0.0),
        dcp: Some(0.0),
        log_k: None,
    };
    let (mut odd, mut unchecked) = (Vec::new(), Vec::new());
    let mut split: Vec<&str> = Vec::new();
    for (side, k) in [(&eq.left, -1.0), (&eq.right, 1.0)] {
        for t in side.iter() {
            let c = k * t.coeff;
            if t.name == "e-" {
                problem = Some(Msg::new(
                    "electron",
                    "Las tablas NBS se aplican a reacciones completas: escribe la semirreacción con H2(g) y H+ para usarlas.",
                    "The NBS tables apply to complete reactions: write the half-reaction with H2(g) and H+ to use them.",
                ));
                continue;
            }
            let s = match find(&t.name) {
                Ok(s) => s,
                Err(e) if e.code == "state" => return Err(e),
                Err(e) => {
                    problem = Some(e);
                    continue;
                }
            };
            let add = |a: Option<f64>, x: Option<f64>| a.zip(x).map(|(a, x)| a + c * x);
            v.dh = add(v.dh, s.delta_h);
            v.dg = add(v.dg, s.delta_g);
            v.ds = add(v.ds, s.entropy);
            v.dcp = add(v.dcp, s.cp);
            let label = format!("{}({})", s.formula, s.state);
            // «ai»: los valores son los de los iones ya separados.
            if s.state.starts_with("ai") && labaxis_data::charge(s.formula) == 0 {
                split.push(s.formula);
            }
            if s.suspicious() {
                odd.push(label);
            } else if s.mismatch.is_none() {
                unchecked.push(label);
            }
            terms.push(TermRow {
                coeff: c,
                formula: s.formula.into(),
                state: s.state.into(),
                name: s.name.into(),
                delta_h: s.delta_h,
                delta_g: s.delta_g,
                entropy: s.entropy,
                cp: s.cp,
                erratum: s.erratum,
            });
        }
    }
    let nbs = if let Some(p) = problem {
        notes.push(p);
        None
    } else {
        // Con dos de las tres magnitudes se obtiene la que falta.
        v.dg = v.dg.or(v.dh.zip(v.ds).map(|(h, s)| h - T0 * s / 1000.0));
        v.ds = v.ds.or(v.dh.zip(v.dg).map(|(h, g)| 1000.0 * (h - g) / T0));
        v.log_k = v.dg.map(|g| log_k(g, T0));
        if !odd.is_empty() {
            w.push(Msg::new(
                "suspicious",
                format!("En las tablas NBS digitalizadas, ΔfH°, ΔfG° y S° de {} no concuerdan entre sí: alguna cifra puede estar mal.", odd.join(", ")),
                format!("In the digitised NBS tables, ΔfH°, ΔfG° and S° of {} disagree with each other: some figure may be wrong.", odd.join(", ")),
            ));
        }
        if !split.is_empty() {
            let list = split.join(", ");
            w.push(Msg::new(
                "ionised",
                format!("En las tablas NBS, {list} en disolución son sus iones ya separados. No sirve para calcular su constante de disociación."),
                format!("In the NBS tables, dissolved {list} stands for its separated ions. It cannot be used to compute its dissociation constant."),
            ));
        }
        if !unchecked.is_empty() {
            notes.push(Msg::new(
                "unchecked",
                format!(
                    "Faltan datos para contrastar entre sí los valores de {}.",
                    unchecked.join(", ")
                ),
                format!(
                    "There are not enough data to cross-check the values of {}.",
                    unchecked.join(", ")
                ),
            ));
        }
        if v.dh.is_none() && v.dg.is_none() {
            None
        } else {
            Some(v)
        }
    };
    let (base, constants) = match combine(&eq) {
        Some((k, dh, c)) => {
            let dg = delta_g(k, T0);
            let v = Values {
                dh,
                ds: dh.map(|h| 1000.0 * (h - dg) / T0),
                dg: Some(dg),
                dcp: None,
                log_k: Some(k),
            };
            if dh.is_none() {
                notes.push(Msg::new(
                    "no_enthalpy",
                    "La base no registra la entalpía de alguna de las constantes: ΔH° y ΔS° no se pueden calcular con ella.",
                    "The database lacks the enthalpy of some of the constants: ΔH° and ΔS° cannot be computed from it.",
                ));
            }
            (Some(v), c)
        }
        None => (None, Vec::new()),
    };
    if let (Some(a), Some(b)) = (nbs.and_then(|v| v.log_k), base.and_then(|v| v.log_k)) {
        if (a - b).abs() > 1.0 {
            w.push(Msg::new(
                "disagree",
                format!("Las dos fuentes no coinciden: log K = {} con NBS y {} con MINTEQ v4. Comprueba qué especies y qué sólidos usa cada una.", num::fixed(a, 2), num::fixed(b, 2)),
                format!("The two sources disagree: log K = {} from NBS and {} from MINTEQ v4. Check which species and solids each one uses.", num::fixed(a, 2), num::fixed(b, 2)),
            ));
        }
    }
    if nbs.is_none() && base.is_none() {
        return Err(notes.into_iter().next().unwrap_or_else(|| {
            Msg::new(
                "no_data",
                "No hay datos para esta reacción.",
                "There are no data for this reaction.",
            )
        }));
    }
    Ok(Checked::new(
        Reaction {
            equation: eq.text(),
            nbs,
            terms,
            base,
            constants,
        },
        w,
        notes,
    ))
}

fn strip(t: &labaxis_chem::balance::Term) -> labaxis_chem::balance::Term {
    labaxis_chem::balance::Term {
        coeff: t.coeff,
        // Los sólidos de la base se nombran por su mineral.
        name: labaxis_data::base()
            .phase(&t.name)
            .map_or_else(|| split_state(&t.name).0.to_owned(), |p| p.formula.clone()),
    }
}

/// Datos de partida de una curva K(T).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VantHoff {
    /// log K a la temperatura de referencia.
    pub log_k: f64,
    /// Temperatura de referencia en °C.
    pub reference: f64,
    /// kJ/mol
    pub dh: f64,
    /// J/(mol·K); cero supone ΔH° constante.
    pub dcp: f64,
    pub from: f64,
    pub to: f64,
}

impl Default for VantHoff {
    fn default() -> VantHoff {
        VantHoff {
            log_k: 0.0,
            reference: 25.0,
            dh: 0.0,
            dcp: 0.0,
            from: 0.0,
            to: 100.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Temperatures {
    pub celsius: Vec<f64>,
    pub log_k: Vec<f64>,
    /// kJ/mol
    pub dg: Vec<f64>,
}

/// log K a otra temperatura por van 't Hoff, con ΔCp constante.
pub fn van_t_hoff(v: &VantHoff, celsius: f64) -> f64 {
    let (t, t0) = (celsius + 273.15, v.reference + 273.15);
    let a = -1000.0 * v.dh / R * (1.0 / t - 1.0 / t0);
    let b = v.dcp / R * ((t / t0).ln() + t0 / t - 1.0);
    v.log_k + (a + b) / LN10
}

pub fn curve(v: &VantHoff) -> Checked<Temperatures> {
    let ok = v.from < v.to && v.from > -273.0 && v.reference > -273.0;
    if !ok || ![v.log_k, v.dh, v.dcp, v.to].iter().all(|x| x.is_finite()) {
        return Checked::failed(Msg::new(
            "range",
            "Revisa los datos: el intervalo de temperaturas debe ir de menor a mayor y todos los valores deben ser números.",
            "Check the data: the temperature range must increase and all values must be numbers.",
        ));
    }
    let celsius: Vec<f64> = (0..=200)
        .map(|i| v.from + (v.to - v.from) * f64::from(i) / 200.0)
        .collect();
    let k: Vec<f64> = celsius.iter().map(|c| van_t_hoff(v, *c)).collect();
    let mut w = Vec::new();
    if v.dcp == 0.0 && (v.to - v.reference).abs().max((v.from - v.reference).abs()) > 50.0 {
        w.push(Msg::new(
            "constant_dh",
            "Lejos de la temperatura de referencia ΔH° cambia. Sin ΔCp, K(T) es solo una aproximación.",
            "Far from the reference temperature ΔH° changes. Without ΔCp, K(T) is only an approximation.",
        ));
    }
    let dg = celsius
        .iter()
        .zip(&k)
        .map(|(c, k)| delta_g(*k, c + 273.15))
        .collect();
    Checked::new(
        Temperatures {
            celsius,
            log_k: k,
            dg,
        },
        w,
        Vec::new(),
    )
}

/// ΔH° y ΔS° (y ΔCp si se pide) a partir de log K medidos a varias
/// temperaturas en °C, referidos a 25 °C.
pub fn fit_temperatures(celsius: &[f64], log_k: &[f64], with_dcp: bool) -> Checked<FitReport> {
    if celsius.len() != log_k.len()
        || celsius.iter().any(|c| !(*c > -273.0 && c.is_finite()))
        || log_k.iter().any(|k| !k.is_finite())
    {
        return Checked::failed(Msg::new(
            "data",
            "Cada temperatura necesita su log K, y todos deben ser números.",
            "Each temperature needs its log K, and all must be numbers.",
        ));
    }
    let p = |scale: f64| Param {
        start: 0.0,
        min: f64::NEG_INFINITY,
        max: f64::INFINITY,
        log: false,
        scale,
    };
    let mut params = vec![p(10.0), p(10.0)];
    let mut names = vec![
        ("ΔH°".to_owned(), "kJ/mol".to_owned()),
        ("ΔS°".to_owned(), "J/(mol·K)".to_owned()),
    ];
    if with_dcp {
        params.push(p(100.0));
        names.push(("ΔCp".into(), "J/(mol·K)".into()));
    }
    let model = |x: &[f64], c: f64| {
        let v = VantHoff {
            log_k: (x[1] - 1000.0 * x[0] / T0) / (R * LN10),
            dh: x[0],
            dcp: x.get(2).copied().unwrap_or(0.0),
            ..Default::default()
        };
        van_t_hoff(&v, c)
    };
    let mut f = |x: &[f64]| {
        Some(
            celsius
                .iter()
                .zip(log_k)
                .map(|(c, k)| k - model(x, *c))
                .collect(),
        )
    };
    match fit(&params, &mut f, &|| false) {
        Ok(r) => {
            let calculated = celsius.iter().map(|c| model(&r.values, *c)).collect();
            let (a, b) = celsius
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), c| {
                    (a.min(*c), b.max(*c))
                });
            let grid: Vec<f64> = (0..=100)
                .map(|i| a + (b - a) * f64::from(i) / 100.0)
                .collect();
            let smooth = grid.iter().map(|c| model(&r.values, *c)).collect();
            let series = vec![Fitted {
                smooth: [grid, smooth],
                name: "log K".into(),
                x: celsius.to_vec(),
                observed: log_k.to_vec(),
                calculated,
            }];
            fitting::report(r, names, &vec![0.0; params.len()], series)
        }
        Err(_) => Checked::failed(Msg::new(
            "few_data",
            "Hacen falta más temperaturas que parámetros: al menos tres, o cuatro con ΔCp.",
            "More temperatures than parameters are needed: at least three, or four with ΔCp.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Status;

    #[test]
    fn water_ionisation_agrees_in_both_sources() {
        let r = reaction("H2O(l) -> H+ + OH-");
        assert_eq!(r.status, Status::Verified, "{:?}", r.warnings);
        let v = r.value.unwrap();
        let (a, b) = (v.nbs.unwrap(), v.base.unwrap());
        assert!((b.log_k.unwrap() + 13.997).abs() < 1e-9);
        assert!((a.log_k.unwrap() + 14.0).abs() < 0.02, "{a:?}");
        assert!((a.dh.unwrap() - b.dh.unwrap()).abs() < 0.2, "{a:?} {b:?}");
        // ΔG° = ΔH° − T·ΔS° en las dos.
        for v in [a, b] {
            let g = v.dh.unwrap() - T0 * v.ds.unwrap() / 1000.0;
            assert!((g - v.dg.unwrap()).abs() < 0.1, "{v:?}");
        }
    }

    #[test]
    fn solids_gases_and_redox() {
        let r = reaction("CaCO3(cr, calcite) -> CaO(s) + CO2(g)")
            .value
            .unwrap();
        let v = r.nbs.unwrap();
        // Con los valores de las tablas: −635,09 − 393,509 + 1206,92.
        assert!((v.dh.unwrap() - 178.321).abs() < 1e-9, "{v:?}");
        assert!(r.base.is_none());
        let r = reaction("Calcite -> Ca+2 + CO3-2").value.unwrap();
        let k = labaxis_data::base().phase("Calcite").unwrap().log_k;
        assert!((r.base.unwrap().log_k.unwrap() - k).abs() < 1e-12);
        let r = reaction("Fe+3 + e- -> Fe+2").value.unwrap();
        assert!((r.base.unwrap().log_k.unwrap() - 13.032).abs() < 1e-9);
        let r = reaction("4 Fe+2 + O2(g) + 4 H+ -> 4 Fe+3 + 2 H2O(l)");
        let v = r.value.unwrap();
        let (a, b) = (
            v.nbs.unwrap().log_k.unwrap(),
            v.base.unwrap().log_k.unwrap(),
        );
        assert!((a - b).abs() < 1.0, "{a} {b}");
    }

    #[test]
    fn explains_what_is_missing() {
        assert_eq!(reaction("H2 + O2 -> H2O").warnings[0].code, "unbalanced");
        assert_eq!(reaction("2 H2O -> 2 H2 + O2").warnings[0].code, "state");
        // S° de H2(ao) está mal en la tabla digitalizada.
        let r = reaction("H2(aq) -> H2(g)");
        assert!(r.warnings.iter().any(|w| w.code == "suspicious"));
    }

    #[test]
    fn temperature_curve_and_fit() {
        let v = VantHoff {
            log_k: -13.997,
            dh: 55.81,
            dcp: -190.0,
            ..Default::default()
        };
        let c = curve(&v).value.unwrap();
        assert!((van_t_hoff(&v, 25.0) + 13.997).abs() < 1e-12);
        assert_eq!(c.celsius.len(), 201);
        let t: Vec<f64> = (0..9).map(|i| 5.0 + 7.0 * f64::from(i)).collect();
        let k: Vec<f64> = t.iter().map(|t| van_t_hoff(&v, *t)).collect();
        let r = fit_temperatures(&t, &k, true).value.unwrap();
        assert!((r.params[0].value - 55.81).abs() < 1e-6, "{:?}", r.params);
        assert!((r.params[2].value + 190.0).abs() < 1e-4);
        let s = 1000.0 * (55.81 - delta_g(-13.997, T0)) / T0;
        assert!((r.params[1].value - s).abs() < 1e-5);
        assert_eq!(
            fit_temperatures(&t[..2], &k[..2], false).status,
            Status::NoSolution
        );
    }

    #[test]
    fn dissolved_strong_acids_are_their_ions() {
        let r = reaction("H2SO4(aq) -> 2 H+ + SO4-2");
        assert_eq!(r.warnings[0].code, "ionised");
        let r = reaction("CH3COOH(ao) -> CH3COO- + H+");
        assert!(
            r.warnings.iter().all(|w| w.code != "ionised"),
            "{:?}",
            r.warnings
        );
    }
}
