//! Ajuste de valoraciones y de curvas cinéticas a datos experimentales.

use crate::{
    build::Problem,
    diagram::{cancelled, Cancel},
    kinetics::{self, Kinetics, Law},
    report::{volts_per_pe, Checked, Status},
    system::{Input, Shift, System},
    titration::{self, Runner, Titration},
};
use labaxis_chem::{num, Msg};
use labaxis_data::{base, Kind};
use labaxis_numeric::fit::{fit, Failure, Fit, Param};
use serde::{Deserialize, Serialize};

/// Parámetro ajustado.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Estimate {
    pub name: String,
    pub unit: String,
    pub value: f64,
    pub start: f64,
    /// Error estándar; infinito si los datos no lo determinan.
    pub error: f64,
    /// Intervalo de confianza del 95 %.
    pub low: f64,
    pub high: f64,
}

/// Serie observada con lo que calcula el modelo.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Fitted {
    pub name: String,
    pub x: Vec<f64>,
    pub observed: Vec<f64>,
    pub calculated: Vec<f64>,
    /// Curva del modelo ajustado con más puntos que los medidos.
    pub smooth: [Vec<f64>; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FitReport {
    pub params: Vec<Estimate>,
    pub correlation: Vec<Vec<f64>>,
    pub series: Vec<Fitted>,
    pub sse: f64,
    /// Desviación típica residual.
    pub sigma: f64,
    pub r2: f64,
    pub dof: usize,
    pub condition: f64,
    pub iterations: usize,
}

fn failure(f: Failure) -> Msg {
    match f {
        Failure::Cancelled => cancelled(),
        Failure::TooFewData => Msg::new(
            "few_data",
            "Hacen falta más puntos que parámetros. Añade datos o fija algún parámetro.",
            "More points than parameters are needed. Add data or fix some parameter.",
        ),
        Failure::Start => Msg::new(
            "start",
            "El modelo no se puede calcular con los valores iniciales. Acércalos a los reales.",
            "The model cannot be computed with the starting values. Bring them closer to the real ones.",
        ),
    }
}

/// Convierte el ajuste numérico en un informe con sus avisos.
pub fn report(
    f: Fit,
    names: Vec<(String, String)>,
    starts: &[f64],
    series: Vec<Fitted>,
) -> Checked<FitReport> {
    let mut w = Vec::new();
    let (mut es, mut en) = (Vec::new(), Vec::new());
    let n = f.values.len();
    for a in 0..n {
        for b in 0..a {
            let r = f.correlation[a][b];
            if r.abs() > 0.95 {
                es.push(format!(
                    "{} y {} (r = {})",
                    names[b].0,
                    names[a].0,
                    num::fixed(r, 3)
                ));
                en.push(format!(
                    "{} and {} (r = {})",
                    names[b].0,
                    names[a].0,
                    num::fixed(r, 3)
                ));
            }
        }
    }
    if !f.converged {
        w.push(Msg::new(
            "not_converged",
            "El ajuste no ha llegado a un mínimo claro: los valores son provisionales. Prueba con otros valores iniciales.",
            "The fit did not reach a clear minimum: the values are provisional. Try other starting values.",
        ));
    }
    if !es.is_empty() {
        w.push(Msg::new(
            "correlated",
            format!("Parámetros muy correlacionados: {}. Los datos apenas los distinguen; fija uno o mide en otras condiciones.", es.join("; ")),
            format!("Strongly correlated parameters: {}. The data can hardly tell them apart; fix one or measure under other conditions.", en.join("; ")),
        ));
    } else if f.condition > 1e6 {
        w.push(Msg::new(
            "ill_conditioned",
            "Los datos no determinan todos los parámetros. Fija alguno o añade datos en otras condiciones.",
            "The data do not determine all the parameters. Fix some of them or add data under other conditions.",
        ));
    }
    for (a, (name, _)) in names.iter().enumerate() {
        if f.at_limit[a] {
            w.push(Msg::new(
                "at_limit",
                format!("{name} ha quedado en el límite de su intervalo: el valor no es fiable."),
                format!("{name} ended at the limit of its range: the value is not reliable."),
            ));
        }
    }
    let loose: Vec<&str> = (0..n)
        .filter(|a| f.positive[*a] && !(f.half[*a] < f.values[*a].abs()))
        .map(|a| names[a].0.as_str())
        .collect();
    if !loose.is_empty() {
        let list = loose.join(", ");
        w.push(Msg::new(
            "undetermined",
            format!("Los datos no determinan {list}: su intervalo de confianza es mayor que el propio valor. Prueba con otros valores iniciales, fija el parámetro o añade datos."),
            format!("The data do not determine {list}: the confidence interval is larger than the value itself. Try other starting values, fix the parameter or add data."),
        ));
    }
    let all: Vec<f64> = series
        .iter()
        .flat_map(|s| s.observed.iter().copied())
        .collect();
    let mean = all.iter().sum::<f64>() / all.len() as f64;
    let total: f64 = all.iter().map(|y| (y - mean).powi(2)).sum();
    if total > 0.0 && f.sse > 0.5 * total {
        w.push(Msg::new(
            "poor_fit",
            "El modelo no describe los datos: deja sin explicar más de la mitad de su variación. Revisa el modelo y los valores iniciales.",
            "The model does not describe the data: it leaves more than half of their variation unexplained. Check the model and the starting values.",
        ));
    }
    let params = names
        .into_iter()
        .enumerate()
        .map(|(a, (name, unit))| Estimate {
            name,
            unit,
            value: f.values[a],
            start: starts[a],
            error: f.errors[a],
            low: f.values[a] - f.half[a],
            high: f.values[a] + f.half[a],
        })
        .collect();
    Checked::new(
        FitReport {
            params,
            correlation: f.correlation,
            series,
            sigma: (f.sse / f.dof as f64).sqrt(),
            r2: if total > 0.0 { 1.0 - f.sse / total } else { f64::NAN },
            sse: f.sse,
            dof: f.dof,
            condition: f.condition,
            iterations: f.iterations,
        },
        w,
        vec![Msg::new(
            "weights",
            "Todos los puntos pesan lo mismo. Los intervalos suponen errores independientes y de igual tamaño.",
            "All points have the same weight. The intervals assume independent errors of equal size.",
        )],
    )
}

/// Parámetro ajustable de una valoración.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitrationParam {
    /// Concentración de una sustancia de la muestra.
    Sample(String),
    /// Concentración del valorante.
    Titrant(String),
    /// pKa del ácido indicado.
    Pka(String),
    /// log K de una especie, complejo o sólido, tal como la escribe la base.
    LogK(String),
    /// E° del par redox que define una especie, en V.
    Potential(String),
    /// Constante aditiva de la señal: E° del electrodo o desajuste de pH.
    Offset,
    /// Volumen de valorante que consume el blanco, en mL.
    Blank,
    /// Volumen añadido cuando la lectura marca cero, en mL.
    VolumeZero,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TitrationData {
    /// Volumen leído en mL.
    pub v: Vec<f64>,
    /// Señal medida.
    pub y: Vec<f64>,
    pub params: Vec<TitrationParam>,
}

/// Especies cuya constante cambia con el pKa de un ácido, y con qué signo.
fn acid_family(p: &Problem, acid: &str) -> Result<(f64, Vec<(String, f64)>), Msg> {
    let bad = || {
        Msg::new(
            "param",
            format!(
                "{} no es un ácido de este sistema con su base conjugada.",
                base().display(acid)
            ),
            format!(
                "{} is not an acid of this system with its conjugate base.",
                base().display(acid)
            ),
        )
    };
    let h = |nu: &[(usize, f64)]| nu.iter().find(|x| x.0 == p.hydrogen).map_or(0.0, |x| x.1);
    let rest = |nu: &[(usize, f64)]| -> Vec<(usize, f64)> {
        nu.iter().filter(|x| x.0 != p.hydrogen).copied().collect()
    };
    let i = p
        .species
        .iter()
        .position(|s| s.name == acid)
        .ok_or_else(bad)?;
    let core = rest(&p.species[i].nu);
    let n = h(&p.species[i].nu);
    let family: Vec<usize> = (0..p.species.len())
        .filter(|k| !core.is_empty() && rest(&p.species[*k].nu) == core)
        .collect();
    let j = *family
        .iter()
        .find(|k| h(&p.species[**k].nu) == n - 1.0)
        .ok_or_else(bad)?;
    let pka = (p.species[i].ln_k - p.species[j].ln_k) / std::f64::consts::LN_10;
    // Se mueven las formas del lado que no contiene la especie maestra.
    let side: Vec<(String, f64)> = family
        .iter()
        .filter(|k| {
            let m = h(&p.species[**k].nu);
            if n >= 1.0 {
                m >= n
            } else {
                m < n
            }
        })
        .map(|k| {
            (
                p.species[*k].name.clone(),
                if n >= 1.0 { 1.0 } else { -1.0 },
            )
        })
        .collect();
    Ok((pka, side))
}

pub fn pka(p: &Problem, acid: &str) -> Option<f64> {
    acid_family(p, acid).ok().map(|x| x.0)
}

/// Ácidos del sistema de los que se puede ajustar el pKa.
pub fn acids(p: &Problem) -> Vec<String> {
    p.species
        .iter()
        .filter(|s| s.name != "H2O" && s.nu.iter().any(|x| x.0 != p.hydrogen))
        .filter(|s| pka(p, &s.name).is_some())
        .map(|s| s.name.clone())
        .collect()
}

pub fn fit_titration(
    s: &System,
    t: &Titration,
    d: &TitrationData,
    cancel: Cancel,
) -> Checked<FitReport> {
    Checked::from_result(run_titration(s, t, d, cancel))
}

fn check_data(x: &[f64], y: &[f64], params: usize) -> Result<(), Msg> {
    if x.is_empty() || x.len() != y.len() || x.iter().chain(y).any(|v| !v.is_finite()) {
        return Err(Msg::new(
            "data",
            "Importa o escribe datos: dos columnas de números con la misma longitud.",
            "Import or type data: two numeric columns of the same length.",
        ));
    }
    if params == 0 {
        return Err(Msg::new(
            "params",
            "Elige al menos un parámetro para ajustar.",
            "Choose at least one parameter to fit.",
        ));
    }
    Ok(())
}

/// Lo que cambia en el modelo con unos valores de los parámetros.
struct Applied {
    s: System,
    t: Titration,
    offset: f64,
    blank: f64,
    zero: f64,
}

fn run_titration(
    s: &System,
    t: &Titration,
    d: &TitrationData,
    cancel: Cancel,
) -> Result<Checked<FitReport>, Msg> {
    check_data(&d.v, &d.y, d.params.len())?;
    let p = titration::problem(s, t)?;
    Runner::new(&p, s, t)?;
    let b = base();
    let volts = volts_per_pe(s.celsius);
    let signal_unit = if t.signal == titration::Signal::Potential {
        "V"
    } else {
        ""
    };
    let missing = |n: &str| {
        Msg::new(
            "param",
            format!("{} no interviene en esta valoración.", b.display(n)),
            format!("{} takes no part in this titration.", b.display(n)),
        )
    };
    let wide = Param {
        start: 0.0,
        min: f64::NEG_INFINITY,
        max: f64::INFINITY,
        log: false,
        scale: 1.0,
    };
    let mut search = Vec::new();
    let mut names = Vec::new();
    // Especies que mueve cada parámetro y constante de partida.
    let mut moves: Vec<(bool, Vec<(String, f64)>)> = Vec::new();
    for q in &d.params {
        let mut family = Vec::new();
        let mut phase = false;
        let (param, name, unit) = match q {
            TitrationParam::Sample(n) | TitrationParam::Titrant(n) => {
                let sample = matches!(q, TitrationParam::Sample(_));
                let list = if sample { &s.inputs } else { &t.titrant };
                let i = list
                    .iter()
                    .find(|i| i.name == *n)
                    .ok_or_else(|| missing(n))?;
                let start = if i.total > 0.0 { i.total } else { 0.01 };
                let p = Param {
                    start,
                    min: 1e-9,
                    max: 20.0,
                    log: true,
                    scale: start,
                };
                (p, format!("c({})", b.display(n)), "mol/L")
            }
            TitrationParam::Pka(n) => {
                let (k, f) = acid_family(&p, n)?;
                family = f;
                let p = Param {
                    start: k,
                    min: k - 8.0,
                    max: k + 8.0,
                    ..wide.clone()
                };
                (p, format!("pKa({})", b.display(n)), "")
            }
            TitrationParam::LogK(n) => {
                let c = p
                    .constants
                    .iter()
                    .find(|c| c.name == *n)
                    .ok_or_else(|| missing(n))?;
                family = vec![(n.clone(), 1.0)];
                phase = matches!(c.kind, Kind::Solid | Kind::Gas);
                let k = c.log_k_t;
                let p = Param {
                    start: k,
                    min: k - 10.0,
                    max: k + 10.0,
                    ..wide.clone()
                };
                (p, format!("log K({})", b.display(n)), "")
            }
            TitrationParam::Potential(n) => {
                let c = p
                    .constants
                    .iter()
                    .find(|c| c.name == *n)
                    .ok_or_else(|| missing(n))?;
                let e = electrons(n).ok_or_else(|| missing(n))?;
                let f = volts / e;
                family = vec![(n.clone(), 1.0 / f)];
                let k = c.log_k_t * f;
                let p = Param {
                    start: k,
                    min: k - 1.0,
                    max: k + 1.0,
                    scale: 0.1,
                    ..wide.clone()
                };
                (p, format!("E°({})", b.display(n)), "V")
            }
            TitrationParam::Offset => {
                let scale = if signal_unit == "V" { 0.05 } else { 0.5 };
                (
                    Param {
                        scale,
                        ..wide.clone()
                    },
                    // «Δ» solo no dice de qué es el desajuste.
                    match t.signal {
                        titration::Signal::Ph => "ΔpH",
                        titration::Signal::Potential => "ΔE",
                        titration::Signal::Free(_) => "ΔpX",
                    }
                    .to_owned(),
                    signal_unit,
                )
            }
            TitrationParam::Blank => (
                Param {
                    scale: 0.01 * t.end,
                    ..wide.clone()
                },
                "Vb".to_owned(),
                "mL",
            ),
            TitrationParam::VolumeZero => (
                Param {
                    scale: 0.01 * t.end,
                    ..wide.clone()
                },
                "V₀".to_owned(),
                "mL",
            ),
        };
        search.push(param);
        names.push((name, unit.to_owned()));
        moves.push((phase, family));
    }
    let starts: Vec<f64> = search.iter().map(|p| p.start).collect();
    let apply = |x: &[f64]| -> Applied {
        let mut a = Applied {
            s: s.clone(),
            t: t.clone(),
            offset: 0.0,
            blank: 0.0,
            zero: 0.0,
        };
        let set = |list: &mut Vec<Input>, n: &str, v: f64| {
            list.iter_mut()
                .filter(|i| i.name == n)
                .for_each(|i| i.total = v);
        };
        for (k, q) in d.params.iter().enumerate() {
            match q {
                TitrationParam::Sample(n) => set(&mut a.s.inputs, n, x[k]),
                TitrationParam::Titrant(n) => set(&mut a.t.titrant, n, x[k]),
                TitrationParam::Offset => a.offset = x[k],
                TitrationParam::Blank => a.blank = x[k],
                TitrationParam::VolumeZero => a.zero = x[k],
                _ => {
                    let d = x[k] - starts[k];
                    let (phase, family) = &moves[k];
                    a.s.shifts.extend(family.iter().map(|(n, f)| Shift {
                        name: n.clone(),
                        phase: *phase,
                        by: f * d,
                    }));
                }
            }
        }
        a
    };
    let model = |x: &[f64], volumes: &[f64]| -> Option<Vec<f64>> {
        let a = apply(x);
        let p = titration::problem(&a.s, &a.t).ok()?;
        let mut r = Runner::new(&p, &a.s, &a.t).ok()?;
        volumes
            .iter()
            .map(|v| {
                let st = r.state_with(v + a.zero, a.blank).ok()?;
                Some(r.read(&st) + a.offset).filter(|y| y.is_finite())
            })
            .collect()
    };
    let mut residuals = |x: &[f64]| -> Option<Vec<f64>> {
        if cancel() {
            return None;
        }
        Some(
            model(x, &d.v)?
                .iter()
                .zip(&d.y)
                .map(|(c, o)| o - c)
                .collect(),
        )
    };
    let f = fit(&search, &mut residuals, &|| cancel()).map_err(|e| {
        if cancel() {
            cancelled()
        } else {
            failure(e)
        }
    })?;
    let calculated = d.y.iter().zip(&f.residuals).map(|(o, r)| o - r).collect();
    // Tramo medido con más detalle; si un punto no converge, solo los medidos.
    let grid = refine(&d.v, 400);
    let smooth = model(&f.values, &grid).map_or_else(Default::default, |y| [grid, y]);
    let series = vec![Fitted {
        name: titration::signal_name(&t.signal),
        x: d.v.clone(),
        observed: d.y.clone(),
        calculated,
        smooth,
    }];
    Ok(report(f, names, &starts, series))
}

/// Reparte unos `n` puntos en el intervalo de `x` sin perder los que tiene.
fn refine(x: &[f64], n: usize) -> Vec<f64> {
    let mut v: Vec<f64> = x.to_vec();
    let (a, b) = x
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
            (a.min(*x), b.max(*x))
        });
    v.extend((0..=n).map(|i| a + (b - a) * i as f64 / n as f64));
    v.sort_by(f64::total_cmp);
    v.dedup();
    v
}

/// Electrones de la reacción que define una especie redox en la base.
fn electrons(name: &str) -> Option<f64> {
    let r = base().species(name)?;
    let n = r.stoichiometry.iter().find(|x| x.0 == "e-")?.1.abs();
    (n > 0.0).then_some(n)
}

/// Pares redox del sistema cuyo E° se puede ajustar.
pub fn couples(p: &Problem) -> Vec<String> {
    let c = p.constants.iter().map(|c| c.name.clone());
    c.filter(|n| electrons(n).is_some()).collect()
}

/// Sistema y valorante con los valores ajustados de concentraciones, para
/// llevarlos al proyecto.
pub fn accept_titration(s: &mut System, t: &mut Titration, d: &TitrationData, f: &FitReport) {
    for (q, e) in d.params.iter().zip(&f.params) {
        let set = |list: &mut Vec<Input>, n: &str| {
            list.iter_mut()
                .filter(|i| i.name == n)
                .for_each(|i| i.total = e.value);
        };
        match q {
            TitrationParam::Sample(n) => set(&mut s.inputs, n),
            TitrationParam::Titrant(n) => set(&mut t.titrant, n),
            _ => {}
        }
    }
}

/// Curva medida de una especie en un experimento.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Experiment {
    pub name: String,
    /// Concentraciones iniciales que sustituyen a las del modelo.
    pub initial: Vec<Input>,
    /// Temperatura en °C, si es distinta de la del modelo.
    pub celsius: Option<f64>,
    pub t: Vec<f64>,
    /// Concentraciones medidas en mol/L; `None` donde no hay dato.
    pub series: Vec<Observed>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Observed {
    pub species: String,
    pub y: Vec<Option<f64>>,
}

/// Parámetro ajustable de un mecanismo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KineticParam {
    /// Constante de velocidad.
    Rate(String),
    /// Factor preexponencial de Arrhenius.
    Factor(String),
    /// Energía de activación de Arrhenius, en kJ/mol.
    Energy(String),
    /// Entalpía de activación de Eyring, en kJ/mol.
    Enthalpy(String),
    /// Entropía de activación de Eyring, en J/(mol·K).
    Entropy(String),
    /// Concentración inicial de una especie en todos los experimentos.
    Initial(String),
}

pub fn fit_kinetics(
    k: &Kinetics,
    data: &[Experiment],
    params: &[KineticParam],
    cancel: Cancel,
) -> Checked<FitReport> {
    Checked::from_result(run_kinetics(k, data, params, cancel))
}

fn run_kinetics(
    k: &Kinetics,
    data: &[Experiment],
    params: &[KineticParam],
    cancel: Cancel,
) -> Result<Checked<FitReport>, Msg> {
    let first = kinetics::model(k)?;
    let points: usize = data
        .iter()
        .flat_map(|e| &e.series)
        .map(|s| s.y.iter().flatten().count())
        .sum();
    if points == 0 {
        check_data(&[], &[], 1)?;
    }
    check_data(&[0.0], &[0.0], params.len())?;
    for e in data {
        if e.t.iter().any(|t| !(*t >= 0.0 && t.is_finite()))
            || e.series.iter().any(|s| s.y.len() != e.t.len())
        {
            return Err(Msg::new(
                "data",
                format!("Los tiempos de «{}» deben ser positivos y cada columna debe tener un valor por tiempo.", e.name),
                format!("The times of \"{}\" must be positive and each column needs one value per time.", e.name),
            ));
        }
        if let Some(i) = e
            .initial
            .iter()
            .find(|i| !first.m.species.contains(&i.name))
        {
            return Err(Msg::new(
                "data",
                format!(
                    "«{}» da la concentración inicial de {}, que no está en el mecanismo.",
                    e.name, i.name
                ),
                format!(
                    "\"{}\" gives the initial concentration of {}, which is not in the mechanism.",
                    e.name, i.name
                ),
            ));
        }
        for s in &e.series {
            if !first.m.species.contains(&s.species) {
                return Err(Msg::new(
                    "data",
                    format!(
                        "La columna {} de «{}» no corresponde a ninguna especie del mecanismo.",
                        s.species, e.name
                    ),
                    format!(
                        "Column {} of \"{}\" matches no species of the mechanism.",
                        s.species, e.name
                    ),
                ));
            }
        }
    }
    let wide = |start: f64, scale: f64| Param {
        start,
        min: f64::NEG_INFINITY,
        max: f64::INFINITY,
        log: false,
        scale,
    };
    let positive = |start: f64| Param {
        start,
        min: 1e-200,
        max: 1e200,
        log: true,
        scale: start,
    };
    let mut search = Vec::new();
    let mut names = Vec::new();
    for q in params {
        let law = |n: &String| k.rates.iter().find(|r| r.name == *n).map(|r| r.law);
        let bad = |n: &str| {
            Msg::new(
                "param",
                format!("El parámetro elegido de {n} no corresponde a su ley de velocidad."),
                format!("The chosen parameter of {n} does not match its rate law."),
            )
        };
        let (p, name, unit) = match q {
            KineticParam::Rate(n) => match law(n) {
                Some(Law::Value(v)) => (positive(v.max(1e-12)), n.clone(), first.m.unit(n)),
                _ => return Err(bad(n)),
            },
            KineticParam::Factor(n) => match law(n) {
                Some(Law::Arrhenius { a, .. }) => {
                    (positive(a.max(1e-12)), format!("A({n})"), first.m.unit(n))
                }
                _ => return Err(bad(n)),
            },
            KineticParam::Energy(n) => match law(n) {
                Some(Law::Arrhenius { ea, .. }) => {
                    (wide(ea, 1.0), format!("Ea({n})"), "kJ/mol".into())
                }
                _ => return Err(bad(n)),
            },
            KineticParam::Enthalpy(n) => match law(n) {
                Some(Law::Eyring { dh, .. }) => {
                    (wide(dh, 1.0), format!("ΔH‡({n})"), "kJ/mol".into())
                }
                _ => return Err(bad(n)),
            },
            KineticParam::Entropy(n) => match law(n) {
                Some(Law::Eyring { ds, .. }) => {
                    (wide(ds, 1.0), format!("ΔS‡({n})"), "J/(mol·K)".into())
                }
                _ => return Err(bad(n)),
            },
            KineticParam::Initial(n) => {
                if !first.m.species.contains(n) {
                    return Err(bad(n));
                }
                let c = k
                    .initial
                    .iter()
                    .find(|i| i.name == *n)
                    .map_or(0.0, |i| i.total);
                (positive(c.max(1e-9)), format!("[{n}]₀"), "mol/L".into())
            }
        };
        search.push(p);
        names.push((name, unit));
    }
    let starts: Vec<f64> = search.iter().map(|p| p.start).collect();
    // Con una sola temperatura no se separan los dos parámetros de una ley.
    let two = |n: &String| {
        let has = |f: &dyn Fn(&KineticParam) -> bool| params.iter().any(f);
        has(&|q| matches!(q, KineticParam::Factor(m) if m == n))
            && has(&|q| matches!(q, KineticParam::Energy(m) if m == n))
            || has(&|q| matches!(q, KineticParam::Enthalpy(m) if m == n))
                && has(&|q| matches!(q, KineticParam::Entropy(m) if m == n))
    };
    let mut temperatures: Vec<f64> = data
        .iter()
        .map(|e| e.celsius.unwrap_or(k.celsius))
        .collect();
    temperatures.sort_by(f64::total_cmp);
    temperatures.dedup();
    if temperatures.len() < 2 && k.rates.iter().any(|r| two(&r.name)) {
        return Err(Msg::new(
            "one_temperature",
            "Para ajustar a la vez los dos parámetros de una ley con temperatura hacen falta experimentos a dos temperaturas como mínimo.",
            "Fitting both parameters of a temperature law needs experiments at two or more temperatures.",
        ));
    }
    // Cada experimento se integra en sus tiempos ordenados.
    let orders: Vec<Vec<usize>> = data
        .iter()
        .map(|e| {
            let mut o: Vec<usize> = (0..e.t.len()).collect();
            o.sort_by(|a, b| e.t[*a].total_cmp(&e.t[*b]));
            o
        })
        .collect();
    // Agotamientos del último cálculo, con el número del experimento.
    let spent = std::cell::RefCell::new(Vec::new());
    let calculate = |x: &[f64], grid: Option<&[Vec<f64>]>| -> Option<Vec<Vec<f64>>> {
        let mut q = k.clone();
        for (p, v) in params.iter().zip(x) {
            match p {
                KineticParam::Initial(n) => {
                    q.initial.retain(|i| i.name != *n);
                    q.initial.push(Input {
                        name: n.clone(),
                        total: *v,
                    });
                }
                KineticParam::Rate(n)
                | KineticParam::Factor(n)
                | KineticParam::Energy(n)
                | KineticParam::Enthalpy(n)
                | KineticParam::Entropy(n) => {
                    let r = q.rates.iter_mut().find(|r| r.name == *n)?;
                    match (p, &mut r.law) {
                        (KineticParam::Rate(_), Law::Value(k)) => *k = *v,
                        (KineticParam::Factor(_), Law::Arrhenius { a, .. }) => *a = *v,
                        (KineticParam::Energy(_), Law::Arrhenius { ea, .. }) => *ea = *v,
                        (KineticParam::Enthalpy(_), Law::Eyring { dh, .. }) => *dh = *v,
                        (KineticParam::Entropy(_), Law::Eyring { ds, .. }) => *ds = *v,
                        _ => return None,
                    }
                }
            }
        }
        let mut out = Vec::new();
        spent.borrow_mut().clear();
        for (n, (e, o)) in data.iter().zip(&orders).enumerate() {
            let mut w = q.clone();
            w.celsius = e.celsius.unwrap_or(k.celsius);
            for i in &e.initial {
                w.initial.retain(|x| x.name != i.name);
                w.initial.push(i.clone());
            }
            let m = kinetics::model(&w).ok()?;
            let y0 = kinetics::initial(&w, &m.m).ok()?;
            let times: Vec<f64> = match grid {
                Some(g) => g[n].clone(),
                None => o.iter().map(|i| e.t[*i]).collect(),
            };
            let r = kinetics::integrate(&m, &y0, &times, 1e-9, cancel).ok()?;
            spent
                .borrow_mut()
                .extend(r.exhausted.iter().map(|x| (n, *x)));
            // Más allá de donde vale la ley de velocidad no hay nada que comparar.
            if r.rows.len() < times.len() {
                return None;
            }
            for s in &e.series {
                let j = m.m.species.iter().position(|x| *x == s.species)?;
                let mut c = vec![0.0; times.len()];
                for row in 0..times.len() {
                    let i = if grid.is_some() { row } else { o[row] };
                    c[i] = r.rows[row][j];
                }
                out.push(c);
            }
        }
        Some(out)
    };
    let observed: Vec<&Observed> = data.iter().flat_map(|e| &e.series).collect();
    let mut residuals = |x: &[f64]| -> Option<Vec<f64>> {
        if cancel() {
            return None;
        }
        let c = calculate(x, None)?;
        let mut r = Vec::with_capacity(points);
        for (c, o) in c.iter().zip(&observed) {
            r.extend(c.iter().zip(&o.y).filter_map(|(c, o)| o.map(|o| o - c)));
        }
        Some(r)
    };
    let mut f = fit(&search, &mut residuals, &|| cancel());
    // Desde un inicio malo se puede acabar lejos del mínimo: segundo intento con
    // constantes del orden que sugieren los tiempos y las concentraciones.
    let clean = |f: &Fit| {
        f.converged
            && !f.at_limit.contains(&true)
            && (0..f.values.len()).all(|a| !f.positive[a] || f.half[a] < f.values[a])
    };
    if !f.as_ref().is_ok_and(clean) {
        let mut t: Vec<f64> = data.iter().flat_map(|e| e.t.iter().copied()).collect();
        t.retain(|t| *t > 0.0);
        t.sort_by(f64::total_cmp);
        let y = observed.iter().flat_map(|o| o.y.iter().flatten());
        let c = y.fold(0.0f64, |a, b| a.max(*b));
        if let (Some(mid), true) = (t.get(t.len() / 2), c > 0.0) {
            for faster in [1.0, 10.0, 0.1] {
                let mut again = search.clone();
                for (p, q) in again.iter_mut().zip(params) {
                    if let KineticParam::Rate(n) = q {
                        let path = first.m.paths.iter().find(|p| p.constant == *n);
                        let order: f64 = path.map_or(1.0, |p| p.orders.iter().map(|o| o.1).sum());
                        p.start = faster / mid * c.powf(1.0 - order);
                        p.scale = p.start;
                    }
                }
                let Ok(g) = fit(&again, &mut residuals, &|| cancel()) else {
                    continue;
                };
                let better = f.as_ref().map_or(true, |f| g.sse < f.sse * (1.0 - 1e-9));
                let done = clean(&g);
                if better {
                    f = Ok(g);
                }
                if done {
                    break;
                }
            }
        }
    }
    let f = f.map_err(|e| if cancel() { cancelled() } else { failure(e) })?;
    let c = calculate(&f.values, None).ok_or_else(|| failure(Failure::Start))?;
    let gone: Vec<Msg> = spent
        .borrow()
        .iter()
        .map(|(n, x): &(usize, kinetics::Exhausted)| {
            let m = x.message(&first.m);
            if data.len() < 2 {
                return m;
            }
            let of = &data[*n].name;
            Msg::new(
                "exhausted",
                format!("{of}: {}", m.es),
                format!("{of}: {}", m.en),
            )
        })
        .collect();
    let grids: Vec<Vec<f64>> = data.iter().map(|e| refine(&e.t, 200)).collect();
    let mut dense = calculate(&f.values, Some(&grids)).unwrap_or_default();
    let mut series = Vec::new();
    let mut at = 0;
    for (e, grid) in data.iter().zip(&grids) {
        for s in &e.series {
            let keep: Vec<usize> = (0..e.t.len()).filter(|i| s.y[*i].is_some()).collect();
            let name = if data.len() > 1 {
                format!("{} · {}", e.name, s.species)
            } else {
                s.species.clone()
            };
            series.push(Fitted {
                name,
                x: keep.iter().map(|i| e.t[*i]).collect(),
                observed: keep.iter().filter_map(|i| s.y[*i]).collect(),
                calculated: keep.iter().map(|i| c[at][*i]).collect(),
                smooth: dense
                    .get_mut(at)
                    .map_or_else(Default::default, |y| [grid.clone(), std::mem::take(y)]),
            });
            at += 1;
        }
    }
    let mut r = report(f, names, &starts, series);
    if !gone.is_empty() {
        r.warnings.extend(gone);
        r.status = Status::Warnings;
    }
    Ok(r)
}

/// Lleva al modelo los valores ajustados.
pub fn accept_kinetics(k: &mut Kinetics, params: &[KineticParam], f: &FitReport) {
    for (p, e) in params.iter().zip(&f.params) {
        let v = e.value;
        if let KineticParam::Initial(n) = p {
            k.initial.retain(|i| i.name != *n);
            k.initial.push(Input {
                name: n.clone(),
                total: v,
            });
            continue;
        }
        for r in &mut k.rates {
            match (p, &mut r.law) {
                (KineticParam::Rate(n), Law::Value(k)) if *n == r.name => *k = v,
                (KineticParam::Factor(n), Law::Arrhenius { a, .. }) if *n == r.name => *a = v,
                (KineticParam::Energy(n), Law::Arrhenius { ea, .. }) if *n == r.name => *ea = v,
                (KineticParam::Enthalpy(n), Law::Eyring { dh, .. }) if *n == r.name => *dh = v,
                (KineticParam::Entropy(n), Law::Eyring { ds, .. }) if *n == r.name => *ds = v,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{kinetics::Rate, titration::Signal};

    fn never() -> bool {
        false
    }

    /// Ruido fijo y pequeño para que las pruebas sean deterministas.
    fn noise(i: usize) -> f64 {
        [0.4, -0.7, 0.1, 0.9, -0.5, -0.2, 0.6, -0.6][i % 8]
    }

    fn acetic(c: f64, dk: f64) -> (System, Titration) {
        let mut s = System::with(&[("CH3COOH", c)]);
        if dk != 0.0 {
            s.shifts.push(shift("H(Acetate)", dk));
        }
        let t = Titration {
            titrant: vec![Input {
                name: "NaOH".into(),
                total: 0.1,
            }],
            end: 40.0,
            ..Default::default()
        };
        (s, t)
    }

    fn measure(s: &System, t: &Titration, shift: f64, zero: f64, size: f64) -> TitrationData {
        let p = titration::problem(s, t).unwrap();
        let mut r = Runner::new(&p, s, t).unwrap();
        let v: Vec<f64> = (0..40).map(|i| 1.0 + f64::from(i) * 0.95).collect();
        let y = v
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let x = r.state(v + zero).unwrap();
                r.read(&x) + shift + size * noise(i)
            })
            .collect();
        TitrationData {
            v,
            y,
            params: Vec::new(),
        }
    }

    #[test]
    fn recovers_concentration_and_pka() {
        let (s, t) = acetic(0.0873, 0.12);
        let mut d = measure(&s, &t, 0.0, 0.0, 0.01);
        d.params = vec![
            TitrationParam::Sample("CH3COOH".into()),
            TitrationParam::Pka("H(Acetate)".into()),
        ];
        let (s, t) = acetic(0.1, 0.0);
        let r = fit_titration(&s, &t, &d, &never);
        assert_eq!(r.status, Status::Verified, "{:?}", r.warnings);
        let f = r.value.unwrap();
        let k = f.params[1].start;
        assert!((f.params[0].value - 0.0873).abs() < 2e-4, "{:?}", f.params);
        assert!(
            (f.params[1].value - k - 0.12).abs() < 0.02,
            "{:?}",
            f.params
        );
        for (e, v) in f.params.iter().zip([0.0873, k + 0.12]) {
            assert!(e.low < v && v < e.high, "{e:?}");
        }
        assert!(f.r2 > 0.999 && f.sigma < 0.02);
    }

    #[test]
    fn recovers_offset_and_volume_error() {
        let (s, t) = acetic(0.09, 0.0);
        let mut d = measure(&s, &t, 0.15, 0.4, 0.0);
        d.params = vec![
            TitrationParam::Sample("CH3COOH".into()),
            TitrationParam::Offset,
            TitrationParam::VolumeZero,
        ];
        let (s, t) = acetic(0.1, 0.0);
        let r = fit_titration(&s, &t, &d, &never);
        let f = r.value.unwrap();
        for (e, v) in f.params.iter().zip([0.09, 0.15, 0.4]) {
            assert!((e.value - v).abs() < 1e-4 * v.max(0.1), "{e:?}");
        }
        // La concentración de muestra y la del valorante no se distinguen bien.
        d.params = vec![
            TitrationParam::Sample("CH3COOH".into()),
            TitrationParam::Titrant("NaOH".into()),
            TitrationParam::Blank,
            TitrationParam::VolumeZero,
        ];
        let r = fit_titration(&s, &t, &d, &never);
        assert!(
            r.warnings.iter().any(|w| w.code == "correlated"),
            "{:?}",
            r.warnings
        );
    }

    #[test]
    fn recovers_a_polyprotic_pka_and_a_redox_potential() {
        let build = |d: f64| {
            let mut s = System::with(&[("H3PO4", 0.05)]);
            if d != 0.0 {
                // pKa de H2PO4−: mueve también H3PO4.
                s.shifts = vec![shift("H2PO4-", d), shift("H3PO4", d)];
            }
            s
        };
        let t = Titration {
            titrant: vec![Input {
                name: "NaOH".into(),
                total: 0.1,
            }],
            ..Default::default()
        };
        let mut d = measure(&build(0.2), &t, 0.0, 0.0, 0.0);
        d.params = vec![TitrationParam::Pka("H2PO4-".into())];
        let f = fit_titration(&build(0.0), &t, &d, &never).value.unwrap();
        assert!(
            (f.params[0].value - f.params[0].start - 0.2).abs() < 1e-5,
            "{:?}",
            f.params
        );
        let p = Problem::build(&build(0.0)).unwrap();
        assert!(acids(&p).contains(&"H2PO4-".to_owned()));

        let mut s = System::with(&[("FeSO4", 0.05), ("H2SO4", 0.5)]);
        s.pe = crate::system::Pe::Balance;
        s.coupled = vec!["Fe".into(), "Mn".into()];
        let t = Titration {
            titrant: vec![Input {
                name: "KMnO4".into(),
                total: 0.01,
            }],
            signal: Signal::Potential,
            end: 40.0,
            ..Default::default()
        };
        let mut d = measure(&s, &t, 0.02, 0.0, 0.0);
        d.params = vec![
            TitrationParam::Sample("FeSO4".into()),
            TitrationParam::Offset,
        ];
        let f = fit_titration(&s, &t, &d, &never).value.unwrap();
        assert!((f.params[1].value - 0.02).abs() < 1e-6, "{:?}", f.params);
    }

    fn shift(name: &str, by: f64) -> Shift {
        Shift {
            name: name.into(),
            phase: false,
            by,
        }
    }

    fn rates(k: &[(&str, Law)]) -> Vec<Rate> {
        k.iter()
            .map(|(n, l)| Rate {
                name: (*n).into(),
                law: *l,
            })
            .collect()
    }

    fn experiment(k: &Kinetics, celsius: f64, species: &[&str], size: f64) -> Experiment {
        let k = Kinetics {
            celsius,
            points: 20,
            ..k.clone()
        };
        let c = kinetics::simulate(&k, &never).value.unwrap();
        Experiment {
            name: format!("{celsius} °C"),
            celsius: Some(celsius),
            series: species
                .iter()
                .map(|s| {
                    let j = c.species.iter().position(|x| x == s).unwrap();
                    let y = c.c[j].iter().enumerate();
                    Observed {
                        species: (*s).into(),
                        y: y.map(|(i, y)| Some(y + size * noise(i))).collect(),
                    }
                })
                .collect(),
            t: c.t,
            ..Default::default()
        }
    }

    #[test]
    fn recovers_rate_constants() {
        let k = Kinetics {
            reactions: "A -> B ; k1\nB -> C ; k2".into(),
            rates: rates(&[("k1", Law::Value(0.3)), ("k2", Law::Value(0.1))]),
            initial: vec![Input {
                name: "A".into(),
                total: 1.0,
            }],
            end: 30.0,
            ..Default::default()
        };
        let e = experiment(&k, 25.0, &["A", "B"], 0.002);
        let guess = Kinetics {
            rates: rates(&[("k1", Law::Value(1.0)), ("k2", Law::Value(0.01))]),
            ..k
        };
        let q = [
            KineticParam::Rate("k1".into()),
            KineticParam::Rate("k2".into()),
        ];
        let r = fit_kinetics(&guess, &[e], &q, &never);
        assert_eq!(r.status, Status::Verified, "{:?}", r.warnings);
        let f = r.value.unwrap();
        for (e, v) in f.params.iter().zip([0.3, 0.1]) {
            assert!(
                (e.value / v - 1.0).abs() < 0.01 && e.low < v && v < e.high,
                "{e:?}"
            );
        }
        let mut k = guess;
        accept_kinetics(&mut k, &q, &f);
        assert_eq!(k.rates[0].law, Law::Value(f.params[0].value));
    }

    #[test]
    fn several_temperatures_give_the_activation_energy() {
        let k = Kinetics {
            reactions: "A -> B ; k".into(),
            rates: rates(&[("k", Law::Arrhenius { a: 1e10, ea: 65.0 })]),
            initial: vec![Input {
                name: "A".into(),
                total: 0.1,
            }],
            end: 60.0,
            ..Default::default()
        };
        let data: Vec<Experiment> = [15.0, 25.0, 35.0]
            .map(|c| experiment(&k, c, &["A"], 0.0))
            .into();
        let guess = Kinetics {
            rates: rates(&[("k", Law::Arrhenius { a: 1e9, ea: 60.0 })]),
            ..k
        };
        let q = [
            KineticParam::Factor("k".into()),
            KineticParam::Energy("k".into()),
        ];
        let r = fit_kinetics(&guess, &data, &q, &never);
        // Los dos parámetros de Arrhenius están siempre muy correlacionados.
        assert!(r.warnings.iter().any(|w| w.code == "correlated"));
        let f = r.value.unwrap();
        assert!((f.params[1].value - 65.0).abs() < 1e-3, "{:?}", f.params);
        let r = fit_kinetics(&guess, &data[..1], &q, &never);
        assert_eq!(r.warnings[0].code, "one_temperature");
    }

    fn mechanism(text: &str, start: &[(&str, f64)], y0: &[(&str, f64)]) -> Kinetics {
        Kinetics {
            reactions: text.into(),
            rates: start
                .iter()
                .map(|(n, k)| Rate {
                    name: (*n).into(),
                    law: Law::Value(*k),
                })
                .collect(),
            initial: y0
                .iter()
                .map(|(n, c)| Input {
                    name: (*n).into(),
                    total: *c,
                })
                .collect(),
            ..Default::default()
        }
    }

    fn series(t: &[f64], list: &[(&str, &dyn Fn(f64) -> f64)]) -> Vec<Experiment> {
        vec![Experiment {
            name: "1".into(),
            t: t.to_vec(),
            series: list
                .iter()
                .map(|(n, f)| Observed {
                    species: (*n).into(),
                    y: t.iter().map(|t| Some(f(*t))).collect(),
                })
                .collect(),
            ..Default::default()
        }]
    }

    /// Datos que siguen después de agotarse el reactivo.
    #[test]
    fn fits_beyond_the_end_of_a_reactant() {
        let t: Vec<f64> = (0..7).map(|i| 3.0 * f64::from(i)).collect();
        let data = series(&t, &[("A", &|t| (1.0 - 0.1 * t).max(0.0))]);
        let k = mechanism("A -> B ; k ; A^0", &[("k", 0.09)], &[("A", 1.0)]);
        let r = fit_kinetics(&k, &data, &[KineticParam::Rate("k".into())], &never);
        let codes: Vec<&str> = r.warnings.iter().map(|w| w.code.as_str()).collect();
        assert_eq!(codes, ["exhausted"]);
        let v = r.value.unwrap();
        assert!((v.params[0].value - 0.1).abs() < 1e-6, "{:?}", v.params);

        let b = |t: f64| {
            if t < 10.0 {
                0.5 * (1.0 - (-0.2 * t).exp())
            } else {
                0.5 * (1.0 - (-2.0f64).exp()) * (-0.2 * (t - 10.0)).exp()
            }
        };
        let t: Vec<f64> = (0..13).map(|i| 2.5 * f64::from(i)).collect();
        let k = mechanism(
            "A -> B ; k0 ; A^0\nB -> C ; k1",
            &[("k0", 0.1), ("k1", 0.15)],
            &[("A", 1.0)],
        );
        let p = [KineticParam::Rate("k1".into())];
        let v = fit_kinetics(&k, &series(&t, &[("B", &b)]), &p, &never);
        assert!((v.value.unwrap().params[0].value - 0.2).abs() < 1e-6);
    }

    /// Desde valores iniciales malos se llega al mínimo o se avisa.
    #[test]
    fn bad_starting_values_never_pass_as_verified() {
        let (k1, k2) = (0.3, 0.1);
        let round = |x: f64| (x * 1e3).round() / 1e3;
        let a = |t: f64| round((-k1 * t).exp());
        let b = |t: f64| round(k1 / (k2 - k1) * ((-k1 * t).exp() - (-k2 * t).exp()));
        let t: Vec<f64> = (0..11).map(|i| 3.0 * f64::from(i)).collect();
        let data = series(&t, &[("A", &a), ("B", &b)]);
        let p = ["k1", "k2"].map(|n| KineticParam::Rate(n.into()));
        let mut good = 0;
        let tries = [1e-3, 0.03, 1.0, 10.0, 100.0];
        for x in tries {
            for y in tries {
                let k = mechanism(
                    "A -> B ; k1\nB -> C ; k2",
                    &[("k1", x), ("k2", y)],
                    &[("A", 1.0)],
                );
                let r = fit_kinetics(&k, &data, &p, &never);
                let Some(v) = r.value else { continue };
                let near =
                    (v.params[0].value - k1).abs() < 0.01 && (v.params[1].value - k2).abs() < 0.01;
                good += usize::from(near);
                assert!(
                    near || r.status == Status::Warnings,
                    "{x} {y}: {:?}",
                    v.params
                );
            }
        }
        assert_eq!(good, 25);
    }
}
