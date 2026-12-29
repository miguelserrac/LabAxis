//! Diagramas de una variable: distribución, log C, solubilidad y capacidad
//! tampón, por continuación y con refinado donde la curva cambia deprisa.

use crate::{
    activity::LN10,
    build::{Constant, GasIn, Problem},
    equilibrium::{Solver, State},
    report::{coefficient, dissolved, range_messages, used, Checked},
    system::{Pe, Ph, System},
};
use labaxis_chem::Msg;
use labaxis_data::base;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Cancel<'a> = &'a dyn Fn() -> bool;

pub fn cancelled() -> Msg {
    Msg::new("cancelled", "Cálculo cancelado.", "Calculation cancelled.")
}

/// Variable del eje horizontal.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Variable {
    #[default]
    Ph,
    Pe,
    /// −log10 de la actividad libre de un componente.
    Free(String),
    /// log10 de la concentración total de una entrada del sistema.
    LogTotal(String),
    Celsius,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quantity {
    /// Fracción de cada especie de un componente.
    #[default]
    Fraction,
    /// log10 de la molalidad de todas las especies.
    LogC,
    /// log10 de lo que se disuelve de un sólido presente en exceso.
    Solubility,
    /// Capacidad tampón, en mol/kg por unidad de pH.
    Buffer,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diagram {
    pub variable: Variable,
    pub from: f64,
    pub to: f64,
    pub quantity: Quantity,
    /// Componente (o sólido, en la solubilidad) que se representa.
    pub target: String,
    pub points: usize,
}

impl Default for Diagram {
    fn default() -> Diagram {
        Diagram {
            variable: Variable::Ph,
            from: 0.0,
            to: 14.0,
            quantity: Quantity::Fraction,
            target: String::new(),
            points: 200,
        }
    }
}

/// Curva calculada; `NaN` donde no hay valor.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Series {
    pub name: String,
    pub kind: SeriesKind,
    pub y: Vec<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SeriesKind {
    Species,
    Solid,
    Total,
    Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Curves {
    pub x: Vec<f64>,
    pub series: Vec<Series>,
    pub constants: Vec<Constant>,
    /// Puntos sin solución, que quedan como huecos.
    pub gaps: usize,
}

const MAX_POINTS: usize = 1200;

pub fn compute(s: &System, d: &Diagram, cancel: Cancel) -> Checked<Curves> {
    Checked::from_result(run(s, d, cancel))
}

fn bad(es: &str, en: &str) -> Msg {
    Msg::new("diagram", es, en)
}

/// Nombre de la especie maestra a la que se refiere el usuario.
pub fn component_of(p: &Problem, name: &str) -> Option<usize> {
    if let Some(j) = p.component(name) {
        return Some(j);
    }
    let m = base().master(name)?;
    // Con el par acoplado, el componente puede ser otro estado del elemento.
    p.components.iter().position(|c| {
        base()
            .master(&c.name)
            .is_some_and(|x| x.element == m.element)
    })
}

fn run(s: &System, d: &Diagram, cancel: Cancel) -> Result<Checked<Curves>, Msg> {
    if !(d.from.is_finite() && d.to.is_finite() && d.from < d.to) {
        return Err(bad(
            "El intervalo del eje no es válido: el inicio debe ser menor que el final.",
            "The axis range is not valid: the start must be less than the end.",
        ));
    }
    let mut sys = s.clone();
    match &d.variable {
        Variable::Ph => sys.ph = Ph::Fixed(d.from.max(-3.0)),
        Variable::Pe => {
            if sys.pe == Pe::Off || sys.coupled.is_empty() {
                return Err(bad(
                    "Para usar el pe como eje, acopla los estados de oxidación de algún elemento.",
                    "To use pe as the axis, couple the oxidation states of some element.",
                ));
            }
            sys.pe = Pe::Fixed(0.0);
        }
        _ => {}
    }
    if d.quantity == Quantity::Buffer && d.variable != Variable::Ph {
        return Err(bad(
            "La capacidad tampón se representa frente al pH.",
            "Buffer capacity is plotted against pH.",
        ));
    }
    let extra = match &d.variable {
        Variable::Free(n) => vec![n.clone()],
        _ => Vec::new(),
    };
    let mut p = Problem::with_components(&sys, &extra)?;
    let target = match d.quantity {
        Quantity::Solubility => {
            let k = p.phases.iter().position(|f| f.name == d.target && !f.gas);
            let k = k.ok_or_else(|| {
                bad(
                    "Elige un sólido que se pueda formar con los componentes del sistema.",
                    "Choose a solid that can form from the components of the system.",
                )
            })?;
            // El sólido en exceso es una fase siempre en equilibrio.
            p.gases.push(GasIn {
                phase: k,
                ln_p: 0.0,
                closed: None,
            });
            p.phases[k].allowed = false;
            Some(k)
        }
        Quantity::Fraction => {
            let named = component_of(&p, &d.target);
            let first =
                (0..p.components.len()).find(|j| *j != p.hydrogen && Some(*j) != p.electron);
            Some(named.or(first).ok_or_else(|| {
                bad(
                    "Añade alguna sustancia al sistema para ver cómo se reparte.",
                    "Add a substance to the system to see how it distributes.",
                )
            })?)
        }
        _ => None,
    };
    let free = match &d.variable {
        Variable::Free(n) => Some(component_of(&p, n).ok_or_else(|| {
            bad(
                "Elige como eje un componente del sistema.",
                "Choose a component of the system as the axis.",
            )
        })?),
        _ => None,
    };
    let input = match &d.variable {
        Variable::LogTotal(n) => {
            let i = s.inputs.iter().position(|i| i.name == *n);
            Some(i.ok_or_else(|| {
                bad(
                    "Elige como eje una de las sustancias del sistema.",
                    "Choose one of the substances of the system as the axis.",
                )
            })?)
        }
        _ => None,
    };
    let mut solver = Solver::new(&p);
    let mut worst: BTreeMap<String, Msg> = BTreeMap::new();
    let mut constants: Vec<Constant> = Vec::new();
    let mut last_error = None;
    let mut eval = |x: f64, solver: &mut Solver| -> Option<Point> {
        let r = match &d.variable {
            Variable::Celsius => {
                let t = System {
                    celsius: x,
                    ..sys.clone()
                };
                let mut q = Problem::with_components(&t, &extra).ok()?;
                q.gases.clone_from(&p.gases);
                q.phases
                    .iter_mut()
                    .zip(&p.phases)
                    .for_each(|(a, b)| a.allowed = b.allowed);
                let r = Solver::new(&q).solve();
                r.map(|r| {
                    (
                        point(&q, &r, d, target, solver),
                        range_messages(&q, &r),
                        used(&q, &r),
                    )
                })
            }
            v => {
                match v {
                    Variable::Ph => solver.set_ph(x),
                    Variable::Pe => solver.set_pe(x),
                    Variable::Free(_) => {
                        if let Some(j) = free {
                            solver.fixed[j] = Some(-x * LN10);
                        }
                    }
                    Variable::LogTotal(_) => {
                        if let Some(i) = input {
                            let mut t = p.totals.clone();
                            for (j, k) in &p.parts[i] {
                                t[*j] += k * (10f64.powf(x) - s.inputs[i].total);
                            }
                            solver.totals = t;
                        }
                    }
                    Variable::Celsius => {}
                }
                solver.solve().map(|r| {
                    let y = point(&p, &r, d, target, solver);
                    (y, range_messages(&p, &r), used(&p, &r))
                })
            }
        };
        match r {
            Ok((y, w, c)) => {
                for m in w {
                    // Se conserva el aviso del último punto, que en los
                    // intervalos crecientes es el más desfavorable.
                    worst.insert(m.code.clone(), m);
                }
                for k in c {
                    if !constants
                        .iter()
                        .any(|x| x.name == k.name && x.kind == k.kind)
                    {
                        constants.push(k);
                    }
                }
                Some(y)
            }
            Err(e) => {
                last_error = Some(e);
                None
            }
        }
    };
    let n = d.points.clamp(20, 600);
    let mut xs: Vec<f64> = (0..=n)
        .map(|i| d.from + (d.to - d.from) * i as f64 / n as f64)
        .collect();
    let mut ys: Vec<Option<Point>> = Vec::new();
    for x in &xs {
        if cancel() {
            return Err(cancelled());
        }
        ys.push(eval(*x, &mut solver));
    }
    // Refinado: se parte el intervalo donde la recta se aleja de la curva.
    let scale = if d.quantity == Quantity::Fraction {
        1.0
    } else {
        8.0
    };
    for _ in 0..5 {
        let mut add = Vec::new();
        for i in 1..xs.len().saturating_sub(1) {
            let (a, b, c) = (&ys[i - 1], &ys[i], &ys[i + 1]);
            let bend = match (a, b, c) {
                (Some(a), Some(b), Some(c)) => {
                    let t = (xs[i] - xs[i - 1]) / (xs[i + 1] - xs[i - 1]);
                    bend(a, b, c, t, d.quantity)
                }
                // Borde de una zona sin solución.
                (None, None, None) => 0.0,
                _ => 1.0,
            };
            if bend > 0.004 * scale {
                add.push(0.5 * (xs[i - 1] + xs[i]));
                add.push(0.5 * (xs[i] + xs[i + 1]));
            }
        }
        add.dedup();
        if add.is_empty() || xs.len() + add.len() > MAX_POINTS {
            break;
        }
        let mut merged: Vec<(f64, Option<Point>)> = xs.into_iter().zip(ys).collect();
        for x in add {
            if cancel() {
                return Err(cancelled());
            }
            let y = eval(x, &mut solver);
            merged.push((x, y));
        }
        merged.sort_by(|a, b| a.0.total_cmp(&b.0));
        merged.dedup_by(|a, b| a.0 == b.0);
        (xs, ys) = merged.into_iter().unzip();
    }
    let gaps = ys.iter().filter(|y| y.is_none()).count();
    if gaps == ys.len() {
        return Err(last_error.unwrap_or_else(|| {
            bad(
                "No hay ningún punto con solución.",
                "No point has a solution.",
            )
        }));
    }
    let mut warnings: Vec<Msg> = worst.into_values().collect();
    if gaps > 0 {
        warnings.push(Msg::new(
            "gaps",
            format!(
                "{gaps} de {} puntos no tienen solución y quedan como huecos.",
                ys.len()
            ),
            format!(
                "{gaps} of {} points have no solution and are left as gaps.",
                ys.len()
            ),
        ));
    }
    let series = collect(&ys, d.quantity);
    Ok(Checked::new(
        Curves {
            x: xs,
            series,
            constants,
            gaps,
        },
        warnings,
        Vec::new(),
    ))
}

type Point = BTreeMap<(u8, String), f64>;

fn bend(a: &Point, b: &Point, c: &Point, t: f64, q: Quantity) -> f64 {
    b.iter()
        .filter_map(|(k, y)| {
            let (a, c) = (a.get(k)?, c.get(k)?);
            // Lo que queda por debajo de la gráfica no necesita detalle.
            let floor = if q == Quantity::LogC {
                -14.0
            } else {
                f64::NEG_INFINITY
            };
            let d = (a + (c - a) * t - y).abs();
            (y.is_finite() && d.is_finite() && *y > floor).then_some(d)
        })
        .fold(0.0, f64::max)
}

/// Valores que se dibujan en un punto.
fn point(p: &Problem, r: &State, d: &Diagram, target: Option<usize>, solver: &mut Solver) -> Point {
    let mut out = Point::new();
    match d.quantity {
        Quantity::Fraction => {
            let j = target.unwrap_or(0);
            let solid = |k: usize| coefficient(&p.phases[k].nu, j);
            let total =
                dissolved(p, r, j) + r.solids.iter().map(|(k, q)| solid(*k) * q).sum::<f64>();
            for (s, c) in p.species.iter().zip(&r.c) {
                let v = coefficient(&s.nu, j);
                if v != 0.0 {
                    out.insert((0, s.name.clone()), v * c / total);
                }
            }
            for (k, q) in &r.solids {
                if solid(*k) != 0.0 {
                    out.insert((1, p.phases[*k].name.clone()), solid(*k) * q / total);
                }
            }
        }
        Quantity::LogC => {
            for (s, c) in p.species.iter().zip(&r.c) {
                if *c > 0.0 {
                    out.insert((0, s.name.clone()), c.log10());
                }
            }
            for (k, q) in &r.solids {
                out.insert((1, p.phases[*k].name.clone()), q.max(1e-300).log10());
            }
        }
        Quantity::Solubility => {
            let k = target.unwrap_or(0);
            // Total disuelto del catión (o primer componente) del sólido.
            for (j, v) in &p.phases[k].nu {
                if *j != p.hydrogen && Some(*j) != p.electron && *v > 0.0 {
                    let t = dissolved(p, r, *j);
                    out.insert((2, p.components[*j].name.clone()), t.max(1e-300).log10());
                    for (s, c) in p.species.iter().zip(&r.c) {
                        if coefficient(&s.nu, *j) > 0.0 && *c > 0.0 {
                            out.insert((0, s.name.clone()), c.log10());
                        }
                    }
                }
            }
        }
        Quantity::Buffer => {
            // β = dC_b/dpH: la base fuerte que hace falta es la carga negativa.
            let ph = -r.log_activity(p.hydrogen);
            let h = 1e-3;
            solver.set_ph(ph + h);
            let up = solver.solve().map(|r| r.charge);
            solver.set_ph(ph - h);
            let down = solver.solve().map(|r| r.charge);
            if let (Ok(u), Ok(d)) = (up, down) {
                out.insert((3, "beta".into()), (d - u) / (2.0 * h));
            }
        }
    }
    out
}

/// Reúne los puntos en curvas, sin las que no llegan a verse.
fn collect(ys: &[Option<Point>], q: Quantity) -> Vec<Series> {
    let mut names: BTreeMap<(u8, String), f64> = BTreeMap::new();
    for y in ys.iter().flatten() {
        for (k, v) in y {
            let m = names.entry(k.clone()).or_insert(f64::NEG_INFINITY);
            *m = m.max(*v);
        }
    }
    let visible = |v: f64| match q {
        Quantity::Fraction => v > 0.005,
        Quantity::LogC | Quantity::Solubility => v > -16.0,
        Quantity::Buffer => true,
    };
    let mut keys: Vec<((u8, String), f64)> =
        names.into_iter().filter(|(_, v)| visible(*v)).collect();
    // Primero los totales; después, lo más abundante.
    keys.sort_by(|a, b| (b.0 .0 == 2).cmp(&(a.0 .0 == 2)).then(b.1.total_cmp(&a.1)));
    keys.into_iter()
        .map(|(k, _)| Series {
            kind: match k.0 {
                0 => SeriesKind::Species,
                1 => SeriesKind::Solid,
                2 => SeriesKind::Total,
                _ => SeriesKind::Value,
            },
            y: ys
                .iter()
                .map(|y| match y {
                    Some(y) => y.get(&k).copied().unwrap_or(if q == Quantity::Fraction {
                        0.0
                    } else {
                        f64::NAN
                    }),
                    None => f64::NAN,
                })
                .collect(),
            name: k.1,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{activity::Activity, report::Status};

    fn at(c: &Curves, name: &str, x: f64) -> f64 {
        let i = c.x.iter().position(|v| *v >= x).unwrap();
        let s = c
            .series
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("{name}"));
        let t = if i == 0 {
            1.0
        } else {
            (x - c.x[i - 1]) / (c.x[i] - c.x[i - 1])
        };
        if i == 0 {
            s.y[0]
        } else {
            s.y[i - 1] + t * (s.y[i] - s.y[i - 1])
        }
    }

    #[test]
    fn fractions_cross_at_the_pka() {
        let s = System {
            activity: Activity::Ideal,
            ..System::with(&[("PO4-3", 0.01)])
        };
        let r = compute(&s, &Diagram::default(), &|| false);
        assert_eq!(r.status, Status::Verified);
        let c = r.value.unwrap();
        let b = base();
        let k = |n: &str| b.species(n).unwrap().log_k;
        let pka2 = k("H2PO4-") - k("HPO4-2");
        assert!((at(&c, "H2PO4-", pka2) - at(&c, "HPO4-2", pka2)).abs() < 1e-3);
        for i in 0..c.x.len() {
            let sum: f64 = c.series.iter().map(|s| s.y[i]).sum();
            assert!((sum - 1.0).abs() < 1e-9);
        }
        assert!(c.x.len() < MAX_POINTS);
    }

    #[test]
    fn buffer_capacity_has_its_maximum_at_the_pka() {
        let s = System {
            activity: Activity::Ideal,
            ..System::with(&[("Acetate-", 0.1)])
        };
        let d = Diagram {
            quantity: Quantity::Buffer,
            from: 3.5,
            to: 6.0,
            ..Default::default()
        };
        let c = compute(&s, &d, &|| false).value.unwrap();
        let y = &c.series[0].y;
        let i = (0..y.len()).max_by(|a, b| y[*a].total_cmp(&y[*b])).unwrap();
        let pka = base().species("H(Acetate)").unwrap().log_k;
        assert!((c.x[i] - pka).abs() < 0.03, "{}", c.x[i]);
        // β máx = ln10·C/4, más lo que aporta el agua.
        let water = LN10 * 10f64.powf(-pka);
        assert!((y[i] - LN10 * 0.1 / 4.0 - water).abs() < 1e-5, "{}", y[i]);
    }

    #[test]
    fn solubility_of_an_excess_solid() {
        let s = System {
            activity: Activity::Ideal,
            ..System::default()
        };
        let d = Diagram {
            quantity: Quantity::Solubility,
            target: "Cerargyrite".into(),
            from: 3.0,
            to: 5.0,
            ..Default::default()
        };
        // Sin plata ni cloruro en el sistema no se puede elegir el sólido.
        assert_eq!(compute(&s, &d, &|| false).status, Status::NoSolution);
        let s = System {
            activity: Activity::Ideal,
            ..System::with(&[("AgNO3", 0.0), ("NaCl", 0.0)])
        };
        let c = compute(&s, &d, &|| false).value.unwrap();
        let k = base().phase("Cerargyrite").unwrap().log_k;
        let ag = at(&c, "Ag+", 4.0);
        assert!((ag - k / 2.0).abs() < 0.05, "{ag} {k}");
    }

    #[test]
    fn other_axes_and_cancellation() {
        let s = System {
            ph: Ph::Fixed(10.0),
            ..System::with(&[("CaCl2", 1e-3), ("Edta-4", 1e-3)])
        };
        for (v, a, b) in [
            (Variable::Free("Edta-4".into()), 2.0, 14.0),
            (Variable::LogTotal("CaCl2".into()), -6.0, -2.0),
            (Variable::Celsius, 5.0, 60.0),
        ] {
            let d = Diagram {
                variable: v,
                from: a,
                to: b,
                target: "Ca+2".into(),
                points: 40,
                ..Default::default()
            };
            let c = compute(&s, &d, &|| false).value.unwrap();
            assert_eq!(c.gaps, 0);
            assert!(c.series.iter().any(|s| s.name == "Ca(Edta)-2"));
        }
        let r = compute(&s, &Diagram::default(), &|| true);
        assert_eq!(r.warnings[0].code, "cancelled");
    }
}
