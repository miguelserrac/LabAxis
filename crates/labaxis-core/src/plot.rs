//! Contenido de las gráficas: series, marcas y mapas, sin colores ni píxeles.

use crate::{
    document::{Companion, DiagramKind, Document, Module, ThermoKind},
    jobs::{Outcome, Results, Slot},
};
use labaxis_chem::{num, pretty, Lang, Msg};
use labaxis_data::{base, indicators};
use labaxis_solve::{
    diagram::{Quantity, SeriesKind, Variable},
    fitting::Fitted,
    pourbaix::Map,
    titration::{Equivalence, Signal},
};

/// Series que se dibujan como mucho; las demás quedan en la tabla.
pub const MAX_SERIES: usize = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Axis {
    pub label: String,
    /// Nombre corto para la lectura del cursor.
    pub short: String,
    pub unit: &'static str,
    /// Los valores son logaritmos decimales y se rotulan como potencias.
    pub log: bool,
    /// Intervalo que encuadra los datos.
    pub range: [f64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trace {
    Line,
    /// Línea de referencia o calculada.
    Dashed,
    Points,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    /// Nombre estable, con el que se oculta o se selecciona.
    pub key: String,
    pub label: String,
    pub trace: Trace,
    /// Lugar en la paleta. Va con la especie, no con lo que esté visible.
    pub color: usize,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// Punto señalado sobre una curva.
    Point { at: [f64; 2], label: String },
    /// Franja horizontal, como el intervalo de viraje de un indicador.
    Band { y: [f64; 2], label: String },
    /// Recta de referencia, como los límites de estabilidad del agua.
    Line {
        points: Vec<[f64; 2]>,
        label: String,
    },
}

/// Zonas de predominio.
#[derive(Clone, Debug, PartialEq)]
pub struct Zones {
    pub side: usize,
    pub cells: Vec<u8>,
    /// Clave, rótulo, si es un sólido, punto interior y fracción del área.
    pub names: Vec<Zone>,
    pub boundaries: Vec<Vec<[f64; 2]>>,
    pub x: [f64; 2],
    pub y: [f64; 2],
}

impl Zones {
    /// Tramos horizontal y vertical de la misma zona que pasan por un punto.
    pub fn room(&self, at: [f64; 2]) -> [[f64; 2]; 2] {
        let n = self.side;
        let cell = |v: f64, r: [f64; 2]| {
            (((v - r[0]) / (r[1] - r[0]) * n as f64).max(0.0) as usize).min(n - 1)
        };
        let (i, j) = (cell(at[0], self.x), cell(at[1], self.y));
        let me = self.cells[j * n + i];
        let run = |k: usize, same: &dyn Fn(usize) -> bool, r: [f64; 2]| {
            let a = (0..k).rev().take_while(|q| same(*q)).last().unwrap_or(k);
            let b = (k..n).take_while(|q| same(*q)).last().unwrap_or(k) + 1;
            let f = |q: usize| r[0] + (r[1] - r[0]) * q as f64 / n as f64;
            [f(a), f(b)]
        };
        [
            run(i, &|q| self.cells[j * n + q] == me, self.x),
            run(j, &|q| self.cells[q * n + i] == me, self.y),
        ]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    pub key: String,
    pub label: String,
    pub solid: bool,
    pub at: [f64; 2],
    pub area: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plot {
    pub title: String,
    pub x: Axis,
    pub y: Axis,
    pub series: Vec<Series>,
    pub marks: Vec<Mark>,
    pub zones: Option<Zones>,
    /// Filas con nombre en vez de un eje vertical numérico.
    pub rows: Vec<(String, String)>,
    /// Series que solo están en la tabla.
    pub omitted: usize,
    /// Alto relativo a las demás gráficas de la figura.
    pub weight: f32,
}

/// Gráficas apiladas que comparten el eje horizontal.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Figure {
    pub plots: Vec<Plot>,
}

impl Plot {
    /// Valor de cada serie de línea en `x`, por interpolación.
    pub fn read(&self, x: f64) -> Vec<(usize, f64)> {
        let mut out = Vec::new();
        for (i, s) in self.series.iter().enumerate() {
            if s.trace == Trace::Points || s.x.len() < 2 {
                continue;
            }
            let k = s.x.partition_point(|a| *a < x);
            if k == 0 && s.x[0] > x || k == s.x.len() {
                continue;
            }
            let k = k.max(1);
            let (a, b) = (s.x[k - 1], s.x[k]);
            let t = if b > a { (x - a) / (b - a) } else { 0.0 };
            let y = s.y[k - 1] + t * (s.y[k] - s.y[k - 1]);
            if y.is_finite() {
                out.push((i, y));
            }
        }
        out
    }

    /// Zona de predominio en un punto.
    pub fn zone_at(&self, x: f64, y: f64) -> Option<&Zone> {
        let z = self.zones.as_ref()?;
        let f = |v: f64, r: [f64; 2]| {
            let t = (v - r[0]) / (r[1] - r[0]);
            (0.0..=1.0)
                .contains(&t)
                .then(|| ((t * z.side as f64) as usize).min(z.side - 1))
        };
        let (i, j) = (f(x, z.x)?, f(y, z.y)?);
        z.names.get(usize::from(z.cells[j * z.side + i]))
    }

    /// Encuadre que contiene los datos visibles.
    pub fn fit(&mut self) {
        let pad = |r: [f64; 2], k: f64| {
            let d = if r[1] > r[0] {
                (r[1] - r[0]) * k
            } else {
                0.5 * r[0].abs().max(1.0) * k.max(0.1)
            };
            [r[0] - d, r[1] + d]
        };
        let span = |v: &mut dyn Iterator<Item = f64>| {
            let v = v.filter(|x| x.is_finite());
            v.fold([f64::INFINITY, f64::NEG_INFINITY], |r, x| {
                [r[0].min(x), r[1].max(x)]
            })
        };
        let x = span(&mut self.series.iter().flat_map(|s| s.x.iter().copied()));
        let y = span(&mut self.series.iter().flat_map(|s| s.y.iter().copied()));
        if x[0].is_finite() && self.x.range[1] <= self.x.range[0] {
            self.x.range = if x[1] > x[0] { x } else { pad(x, 0.0) };
        }
        if y[0].is_finite() && self.y.range[1] <= self.y.range[0] {
            self.y.range = pad(y, 0.05);
        }
    }
}

/// Nombre de una serie tal como se lee.
fn shown(name: &str) -> String {
    base().display(name)
}

fn name(l: Lang, es: &str, en: &str) -> String {
    l.t(es, en).to_owned()
}

fn axis(label: String, short: &str, unit: &'static str, range: [f64; 2]) -> Axis {
    Axis {
        label,
        short: short.into(),
        unit,
        log: false,
        range,
    }
}

/// Rótulo de la magnitud que recorre un diagrama.
pub fn variable_axis(v: &Variable, range: [f64; 2], l: Lang) -> Axis {
    match v {
        Variable::Ph => axis("pH".into(), "pH", "", range),
        Variable::Pe => axis("pe".into(), "pe", "", range),
        Variable::Free(s) => {
            let p = format!("p{}", shown(s));
            axis(format!("{p} = −log a({})", shown(s)), &p, "", range)
        }
        Variable::LogTotal(s) => axis(
            format!("log c({}) / (mol/L)", pretty(s),),
            "log c",
            "",
            range,
        ),
        Variable::Celsius => axis(
            name(l, "Temperatura (°C)", "Temperature (°C)"),
            "T",
            "°C",
            range,
        ),
    }
}

/// Rótulo de la señal de una valoración.
pub fn signal_axis(s: &Signal, l: Lang) -> Axis {
    match s {
        Signal::Ph => axis("pH".into(), "pH", "", [0.0; 2]),
        Signal::Potential => axis(name(l, "Eh (V)", "Eh (V)"), "Eh", "V", [0.0; 2]),
        Signal::Free(n) => {
            let p = format!("p{}", shown(n));
            axis(format!("{p} = −log a({})", shown(n)), &p, "", [0.0; 2])
        }
    }
}

/// Figura de un módulo, o `None` si su resultado no se dibuja.
pub fn figure(d: &Document, m: Module, r: &Results, l: Lang) -> Option<Figure> {
    let plots = match m {
        Module::Equilibrium => vec![species(r, l)?],
        Module::Diagrams => match d.diagrams.kind {
            DiagramKind::Curves => vec![curves(d, r, l)?],
            DiagramKind::Pourbaix => vec![pourbaix(d, r, l)?],
        },
        Module::Titration => titration(d, r, l)?,
        Module::Kinetics => kinetics(d, r, l)?,
        Module::Thermo => thermo(d, r, l)?,
        Module::Calc => return None,
    };
    let mut f = Figure { plots };
    for p in &mut f.plots {
        if p.weight == 0.0 {
            p.weight = 1.0;
        }
        p.fit();
    }
    Some(f)
}

/// Especies de un equilibrio, de la más a la menos concentrada.
fn species(r: &Results, l: Lang) -> Option<Plot> {
    let Outcome::Equilibrium(c) = &**r.get(&Slot::Equilibrium)? else {
        return None;
    };
    let e = c.value.as_ref()?;
    let mut v: Vec<(&str, f64)> = e
        .species
        .iter()
        .filter(|s| s.molality > 1e-14 && s.name != "e-")
        .map(|s| (s.name.as_str(), s.molality.log10()))
        .collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    let omitted = v.len().saturating_sub(18);
    v.truncate(18);
    let low = v.last()?.1.floor().min(-1.0);
    let high = v[0].1.ceil().max(low + 1.0);
    Some(Plot {
        title: name(l, "Especies en disolución", "Species in solution"),
        x: axis(
            name(
                l,
                "log₁₀ de la molalidad (mol/kg)",
                "log₁₀ of molality (mol/kg)",
            ),
            "log m",
            "",
            [low, high],
        ),
        series: vec![Series {
            key: "log m".into(),
            label: "log m".into(),
            trace: Trace::Points,
            color: 0,
            y: (0..v.len()).map(|i| i as f64).collect(),
            x: v.iter().map(|s| s.1).collect(),
        }],
        y: axis(String::new(), "", "", [-0.6, v.len() as f64 - 0.4]),
        rows: v.iter().map(|s| (s.0.to_owned(), shown(s.0))).collect(),
        omitted,
        ..Default::default()
    })
}

/// Se queda con las series más altas y conserva su orden.
fn strongest(list: Vec<(String, String, Vec<f64>, Trace)>, x: &[f64]) -> (Vec<Series>, usize) {
    let top = |y: &[f64]| y.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut order: Vec<usize> = (0..list.len()).collect();
    order.sort_by(|a, b| top(&list[*b].2).total_cmp(&top(&list[*a].2)));
    let omitted = list.len().saturating_sub(MAX_SERIES);
    order.truncate(MAX_SERIES);
    order.sort_unstable();
    let s = order
        .into_iter()
        .enumerate()
        .map(|(color, i)| {
            let (key, label, y, trace) = &list[i];
            Series {
                key: key.clone(),
                label: label.clone(),
                trace: *trace,
                color,
                x: x.to_vec(),
                y: y.clone(),
            }
        })
        .collect();
    (s, omitted)
}

fn curves(d: &Document, r: &Results, l: Lang) -> Option<Plot> {
    let Outcome::Curves(c) = &**r.get(&Slot::Curves)? else {
        return None;
    };
    let c = c.value.as_ref()?;
    let q = &d.diagrams.curves;
    let target = shown(&q.target);
    let (title, y) = match q.quantity {
        Quantity::Fraction => (
            if q.target.is_empty() {
                name(l, "Distribución de especies", "Species distribution")
            } else {
                format!(
                    "{} · {target}",
                    name(l, "Distribución de especies", "Species distribution")
                )
            },
            axis(name(l, "Fracción α", "Fraction α"), "α", "", [0.0, 1.02]),
        ),
        Quantity::LogC => (
            name(
                l,
                "Concentración de cada especie",
                "Concentration of each species",
            ),
            axis(
                name(l, "log m (mol/kg)", "log m (mol/kg)"),
                "log m",
                "",
                log_range(&c.series),
            ),
        ),
        Quantity::Solubility => (
            format!("{} · {target}", name(l, "Solubilidad", "Solubility")),
            axis(
                name(l, "log s (mol/kg)", "log s (mol/kg)"),
                "log s",
                "",
                log_range(&c.series),
            ),
        ),
        Quantity::Buffer => (
            name(l, "Capacidad tampón", "Buffer capacity"),
            axis("β (mol/L)".into(), "β", "", [0.0; 2]),
        ),
    };
    let list = c
        .series
        .iter()
        .map(|s| {
            let label = match s.kind {
                SeriesKind::Total => name(l, "Solubilidad total", "Total solubility"),
                SeriesKind::Value if q.quantity == Quantity::Buffer => "β".into(),
                SeriesKind::Solid => format!("{} (s)", shown(&s.name)),
                _ => shown(&s.name),
            };
            let t = if s.kind == SeriesKind::Solid {
                Trace::Dashed
            } else {
                Trace::Line
            };
            (s.name.clone(), label, s.y.clone(), t)
        })
        .collect();
    let (series, omitted) = strongest(list, &c.x);
    Some(Plot {
        title,
        x: variable_axis(&q.variable, [q.from, q.to], l),
        y,
        series,
        omitted,
        ..Default::default()
    })
}

/// Intervalo de log c: por debajo de 1e-14 no se distingue nada útil.
fn log_range(s: &[labaxis_solve::diagram::Series]) -> [f64; 2] {
    let v = s.iter().flat_map(|s| s.y.iter().copied());
    let (lo, hi) = v
        .filter(|y| y.is_finite())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), y| {
            (a.min(y), b.max(y))
        });
    if !lo.is_finite() {
        return [-14.0, 0.0];
    }
    let hi = (hi + 0.2).ceil().max(-10.0);
    [lo.floor().max(hi - 14.0).max(-16.0), hi]
}

fn pourbaix(d: &Document, r: &Results, l: Lang) -> Option<Plot> {
    let Outcome::Pourbaix(c) = &**r.get(&Slot::Pourbaix)? else {
        return None;
    };
    let m: &Map = c.value.as_ref()?;
    let q = &d.diagrams.pourbaix;
    let names = m
        .regions
        .iter()
        .map(|z| Zone {
            key: z.name.clone(),
            label: if z.solid {
                format!("{} (s)", shown(&z.name))
            } else {
                shown(&z.name)
            },
            solid: z.solid,
            at: z.at,
            area: z.area,
        })
        .collect();
    let water = |k: usize, es, en| Mark::Line {
        points: m.water[k].to_vec(),
        label: name(l, es, en),
    };
    Some(Plot {
        title: format!(
            "{} · {}",
            name(l, "Diagrama de Pourbaix", "Pourbaix diagram"),
            q.element
        ),
        x: axis("pH".into(), "pH", "", q.ph),
        y: axis("Eh (V)".into(), "Eh", "V", q.eh),
        zones: Some(Zones {
            side: m.side,
            cells: m.cells.clone(),
            names,
            boundaries: m.boundaries.clone(),
            x: q.ph,
            y: q.eh,
        }),
        marks: vec![
            water(0, "O₂ / H₂O", "O₂ / H₂O"),
            water(1, "H₂O / H₂", "H₂O / H₂"),
        ],
        ..Default::default()
    })
}

/// Fila de datos de un ajuste: puntos medidos y curva calculada.
fn fitted(f: &Fitted, color: usize, l: Lang, single: bool) -> [Series; 2] {
    let label = if single {
        name(l, "Medido", "Measured")
    } else {
        f.name.clone()
    };
    let calc = if single {
        name(l, "Ajuste", "Fit")
    } else {
        format!("{} · {}", f.name, name(l, "ajuste", "fit"))
    };
    [
        Series {
            key: format!("{}:data", f.name),
            label,
            trace: Trace::Points,
            color,
            x: f.x.clone(),
            y: f.observed.clone(),
        },
        Series {
            key: format!("{}:fit", f.name),
            label: calc,
            trace: Trace::Line,
            color,
            x: f.smooth[0].clone(),
            y: f.smooth[1].clone(),
        },
    ]
}

fn residuals(list: &[Fitted], x: Axis, unit: &str, first: usize, l: Lang) -> Plot {
    let mut label = name(l, "Residuo", "Residual");
    if !unit.is_empty() {
        label += &format!(" ({unit})");
    }
    Plot {
        title: name(l, "Residuos del ajuste", "Fit residuals"),
        x: x.clone(),
        y: axis(label, "Δ", "", [0.0; 2]),
        series: list
            .iter()
            .enumerate()
            .map(|(i, f)| Series {
                key: format!("{}:data", f.name),
                label: if list.len() == 1 {
                    name(l, "Residuo", "Residual")
                } else {
                    f.name.clone()
                },
                trace: Trace::Points,
                color: first + i,
                x: f.x.clone(),
                y: f.observed
                    .iter()
                    .zip(&f.calculated)
                    .map(|(a, b)| a - b)
                    .collect(),
            })
            .collect(),
        marks: vec![Mark::Line {
            points: vec![[x.range[0], 0.0], [x.range[1], 0.0]],
            label: String::new(),
        }],
        weight: 0.42,
        ..Default::default()
    }
}

fn point(e: &Equivalence, y: &Axis) -> Mark {
    Mark::Point {
        at: [e.volume, e.signal],
        label: format!(
            "{} mL · {} {}{}{}",
            num::fixed(e.volume, 2),
            y.short,
            num::fixed(e.signal, 2),
            if y.unit.is_empty() { "" } else { " " },
            y.unit
        ),
    }
}

fn titration(d: &Document, r: &Results, l: Lang) -> Option<Vec<Plot>> {
    let Outcome::Titration(c) = &**r.get(&Slot::Titration)? else {
        return None;
    };
    let c = c.value.as_ref()?;
    let t = &d.titration;
    let fit = match r.get(&Slot::TitrationFit).map(|f| &**f) {
        Some(Outcome::Fit(f)) => f.value.as_ref(),
        _ => None,
    };
    let x = axis(
        name(l, "Volumen de valorante (mL)", "Titrant volume (mL)"),
        "V",
        "mL",
        [0.0, t.setup.end],
    );
    let y = signal_axis(&t.setup.signal, l);
    let mut series = vec![Series {
        key: "curve".into(),
        label: name(l, "Curva calculada", "Calculated curve"),
        // Con un ajuste al lado, la de partida es solo una referencia.
        trace: if fit.is_some() {
            Trace::Dashed
        } else {
            Trace::Line
        },
        color: 0,
        x: c.v.clone(),
        y: c.signal.clone(),
    }];
    match fit.and_then(|f| f.series.first()) {
        Some(f) => series.extend(fitted(f, 1, l, true)),
        None if !t.data.v.is_empty() => series.push(Series {
            key: "data".into(),
            label: name(l, "Medido", "Measured"),
            trace: Trace::Points,
            color: 1,
            x: t.data.v.clone(),
            y: t.data.y.clone(),
        }),
        None => {}
    }
    let mut marks: Vec<Mark> = Vec::new();
    let wanted = t.setup.indicator.as_deref();
    if let Some(i) = indicators().iter().find(|i| Some(i.es) == wanted) {
        let same = match t.setup.signal {
            Signal::Ph => !i.redox,
            Signal::Potential => i.redox,
            Signal::Free(_) => false,
        };
        if same {
            marks.push(Mark::Band {
                y: i.range,
                label: l.t(i.es, i.en).to_owned(),
            });
        }
    }
    // Los puntos de la curva de partida estorban junto al ajuste.
    if fit.is_none() {
        marks.extend(c.equivalence.iter().map(|e| point(e, &y)));
    }
    let main = Plot {
        title: name(l, "Curva de valoración", "Titration curve"),
        x: x.clone(),
        y: y.clone(),
        series,
        marks,
        ..Default::default()
    };
    let mut out = vec![main];
    match t.companion {
        Companion::None => {}
        Companion::Derivative => {
            let per = if y.unit.is_empty() {
                "mL⁻¹".into()
            } else {
                format!("{}/mL", y.unit)
            };
            out.push(Plot {
                title: name(l, "Derivada", "Derivative"),
                x,
                y: axis(format!("Δ{}/ΔV ({per})", y.short), "Δ", "", [0.0; 2]),
                series: vec![Series {
                    key: "slope".into(),
                    label: name(l, "Derivada", "Derivative"),
                    trace: Trace::Line,
                    color: 0,
                    x: c.v.clone(),
                    y: c.slope.clone(),
                }],
                weight: 0.42,
                ..Default::default()
            });
        }
        Companion::Gran => {
            let top = |y: &[f64]| {
                y.iter()
                    .copied()
                    .filter(|v| v.is_finite())
                    .fold(0.0, f64::max)
            };
            out.push(Plot {
                title: name(l, "Funciones de Gran", "Gran functions"),
                x,
                y: axis(
                    name(l, "Relativo al máximo", "Relative to maximum"),
                    "G",
                    "",
                    [-0.03, 1.05],
                ),
                series: c
                    .gran
                    .iter()
                    .enumerate()
                    .map(|(i, g)| {
                        let m = top(&g.y).max(f64::MIN_POSITIVE);
                        Series {
                            key: format!("gran:{}", g.kind),
                            label: gran_name(&g.kind, l),
                            trace: Trace::Line,
                            color: i,
                            x: c.v.clone(),
                            y: g.y.iter().map(|v| v / m).collect(),
                        }
                    })
                    .collect(),
                weight: 0.6,
                ..Default::default()
            });
        }
        Companion::Species => {
            let list = c
                .species
                .iter()
                .map(|(n, m)| {
                    let y = m
                        .iter()
                        .map(|m| if *m > 0.0 { m.log10() } else { f64::NAN });
                    (n.clone(), shown(n), y.collect(), Trace::Line)
                })
                .collect();
            let (series, omitted) = strongest(list, &c.v);
            let hi = series
                .iter()
                .flat_map(|s| s.y.iter().copied())
                .filter(|v| v.is_finite())
                .fold(-12.0, f64::max)
                .ceil();
            out.push(Plot {
                title: name(
                    l,
                    "Especies durante la valoración",
                    "Species during the titration",
                ),
                x,
                y: axis(
                    name(l, "log m (mol/kg)", "log m (mol/kg)"),
                    "log m",
                    "",
                    [hi - 12.0, hi],
                ),
                series,
                omitted,
                weight: 0.8,
                ..Default::default()
            });
        }
    }
    if let Some(f) = fit {
        let x = out[0].x.clone();
        out.push(residuals(&f.series, x, y.unit, 1, l));
    }
    Some(out)
}

pub fn gran_name(kind: &str, l: Lang) -> String {
    match kind {
        "strong" => name(l, "Antes, muestra fuerte", "Before, strong sample"),
        "weak" => name(l, "Antes, muestra débil", "Before, weak sample"),
        "excess" => name(l, "Después, exceso", "After, excess"),
        k => k.to_owned(),
    }
}

fn kinetics(d: &Document, r: &Results, l: Lang) -> Option<Vec<Plot>> {
    let k = &d.kinetics;
    let fit = match r.get(&Slot::KineticFit).map(|f| &**f) {
        Some(Outcome::Fit(f)) => f.value.as_ref(),
        _ => None,
    };
    let c = match r.get(&Slot::Course).map(|c| &**c) {
        Some(Outcome::Course(c)) => c.value.as_ref(),
        _ => None,
    };
    let time = |log: bool, range| Axis {
        label: name(l, "Tiempo (s)", "Time (s)"),
        short: "t".into(),
        unit: "s",
        log,
        range,
    };
    let conc = || {
        axis(
            name(l, "Concentración (mol/L)", "Concentration (mol/L)"),
            "c",
            "mol/L",
            [0.0; 2],
        )
    };
    let measured = |list: Vec<Series>, title: String| {
        let end = list
            .iter()
            .flat_map(|s| s.x.iter().copied())
            .fold(0.0, f64::max);
        Plot {
            title,
            x: time(false, [0.0, end * 1.02]),
            y: conc(),
            series: list,
            ..Default::default()
        }
    };
    if let Some(f) = fit {
        let single = f.series.len() == 1;
        let list = f
            .series
            .iter()
            .enumerate()
            .flat_map(|(i, s)| fitted(s, i, l, single))
            .collect();
        let main = measured(list, name(l, "Datos y ajuste", "Data and fit"));
        let x = main.x.clone();
        let rest = residuals(&f.series, x, "mol/L", 0, l);
        return Some(vec![main, rest]);
    }
    let c = c?;
    let log = k.setup.log_time;
    // El instante inicial no tiene sitio en una escala logarítmica.
    let from = if log {
        c.t.partition_point(|t| *t <= 0.0)
    } else {
        0
    };
    let x: Vec<f64> = c.t[from..]
        .iter()
        .map(|t| if log { t.log10() } else { *t })
        .collect();
    let list = c
        .species
        .iter()
        .zip(&c.c)
        .map(|(n, y)| (n.clone(), pretty(n), y[from..].to_vec(), Trace::Line))
        .collect();
    let (mut series, omitted) = strongest(list, &x);
    if !log {
        for (i, e) in k.data.iter().enumerate() {
            for o in &e.series {
                let own = series.iter().find(|s| s.key == o.species).map(|s| s.color);
                series.push(Series {
                    key: format!("{} {}:data", e.name, o.species),
                    label: format!("{} · {}", pretty(&o.species), e.name),
                    trace: Trace::Points,
                    color: own.unwrap_or(i),
                    x: e.t.clone(),
                    y: o.y.iter().map(|y| y.unwrap_or(f64::NAN)).collect(),
                });
            }
        }
    }
    let range = [*x.first()?, *x.last()?];
    Some(vec![Plot {
        title: name(
            l,
            "Evolución de las concentraciones",
            "Concentrations over time",
        ),
        x: time(log, range),
        y: conc(),
        series,
        omitted,
        ..Default::default()
    }])
}

fn thermo(d: &Document, r: &Results, l: Lang) -> Option<Vec<Plot>> {
    let celsius = |range| {
        axis(
            name(l, "Temperatura (°C)", "Temperature (°C)"),
            "T",
            "°C",
            range,
        )
    };
    match d.thermo.kind {
        ThermoKind::Reaction => None,
        ThermoKind::Curve => {
            let Outcome::Temperatures(c) = &**r.get(&Slot::Temperatures)? else {
                return None;
            };
            let c = c.value.as_ref()?;
            let range = [*c.celsius.first()?, *c.celsius.last()?];
            let one = |key: &str, y: &[f64]| Series {
                key: key.into(),
                label: key.into(),
                trace: Trace::Line,
                color: 0,
                x: c.celsius.clone(),
                y: y.to_vec(),
            };
            Some(vec![
                Plot {
                    title: name(l, "Constante de equilibrio", "Equilibrium constant"),
                    x: celsius(range),
                    y: axis("log K".into(), "log K", "", [0.0; 2]),
                    series: vec![one("log K", &c.log_k)],
                    ..Default::default()
                },
                Plot {
                    title: name(l, "Energía de Gibbs estándar", "Standard Gibbs energy"),
                    x: celsius(range),
                    y: axis("ΔG° (kJ/mol)".into(), "ΔG°", "kJ/mol", [0.0; 2]),
                    series: vec![one("ΔG°", &c.dg)],
                    weight: 0.7,
                    ..Default::default()
                },
            ])
        }
        ThermoKind::Fit => {
            let Outcome::Fit(f) = &**r.get(&Slot::ThermoFit)? else {
                return None;
            };
            let f = f.value.as_ref()?;
            let s = f.series.first()?;
            let (a, b) = (*s.smooth[0].first()?, *s.smooth[0].last()?);
            let pad = 0.03 * (b - a).max(1.0);
            let x = celsius([a - pad, b + pad]);
            Some(vec![
                Plot {
                    title: name(l, "Ajuste de van 't Hoff", "Van 't Hoff fit"),
                    x: x.clone(),
                    y: axis("log K".into(), "log K", "", [0.0; 2]),
                    series: fitted(s, 0, l, true).into(),
                    ..Default::default()
                },
                residuals(std::slice::from_ref(s), x, "log K", 0, l),
            ])
        }
    }
}

/// Aviso de las series que no caben en la gráfica.
pub fn omitted(n: usize) -> Msg {
    Msg::new(
        "omitted",
        format!("+{n} en la tabla"),
        format!("+{n} in the table"),
    )
}
