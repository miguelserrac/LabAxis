//! Valoraciones: un equilibrio por volumen añadido, con dilución.

use crate::{
    build::{written_charge, Constant, Problem},
    diagram::{cancelled, Cancel},
    equilibrium::{Solver, State},
    report::{lone_ions, several_ph, used, volts_per_pe, Checked, Watch},
    system::{Input, Pe, Ph, System},
};
use labaxis_chem::{num, Msg};
use labaxis_data::base;
use serde::{Deserialize, Serialize};

/// Magnitud que se sigue.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    #[default]
    Ph,
    /// Potencial frente al electrodo normal de hidrógeno, en V.
    Potential,
    /// −log10 de la concentración de una especie, como pCa o pAg.
    Free(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Titration {
    /// Volumen de muestra en mL.
    pub volume: f64,
    /// Composición del valorante en mol/L.
    pub titrant: Vec<Input>,
    /// Volumen final añadido, en mL.
    pub end: f64,
    pub points: usize,
    pub signal: Signal,
    /// Indicador elegido, por su nombre en inglés.
    pub indicator: Option<String>,
}

impl Default for Titration {
    fn default() -> Titration {
        Titration {
            volume: 25.0,
            titrant: Vec::new(),
            end: 50.0,
            points: 120,
            signal: Signal::Ph,
            indicator: None,
        }
    }
}

/// Punto de equivalencia: máximo de la derivada.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Equivalence {
    pub volume: f64,
    pub signal: f64,
    pub ph: f64,
    /// Pendiente en ese punto, por mL.
    pub slope: f64,
    /// Distancia relativa entre el máximo y el centro del salto a media altura.
    /// Un salto asimétrico tiene el máximo fuera de la equivalencia.
    pub skew: f64,
}

/// Recta de Gran con el volumen que predice.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Gran {
    /// Función: `strong` (V0+V)·10^∓pH, `weak` V·10^∓pH o `excess`.
    pub kind: String,
    pub y: Vec<f64>,
    /// Corte con el eje y puntos usados en la recta.
    pub volume: Option<f64>,
    pub from: f64,
    pub to: f64,
    pub r2: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Curve {
    /// Volumen añadido en mL.
    pub v: Vec<f64>,
    pub signal: Vec<f64>,
    pub ph: Vec<f64>,
    pub potential: Vec<f64>,
    /// Derivada de la señal respecto al volumen, por mL.
    pub slope: Vec<f64>,
    pub equivalence: Vec<Equivalence>,
    pub gran: Vec<Gran>,
    /// Molalidad de las especies que llegan a verse.
    pub species: Vec<(String, Vec<f64>)>,
    pub constants: Vec<Constant>,
    pub gaps: usize,
}

/// Valoración preparada para calcular puntos sueltos.
pub struct Runner<'a> {
    pub p: &'a Problem,
    solver: Solver<'a>,
    /// Totales de la muestra y del valorante, por componente.
    pub sample: Vec<f64>,
    pub titrant: Vec<f64>,
    volume: f64,
    signal: Signal,
    species: Option<usize>,
    volts: f64,
}

/// Monta el problema con los componentes de la muestra y del valorante.
pub fn problem(s: &System, t: &Titration) -> Result<Problem, Msg> {
    if !(t.volume > 0.0 && t.volume.is_finite() && t.end > 0.0 && t.end.is_finite()) {
        return Err(Msg::new(
            "volume",
            "Los volúmenes de muestra y de valorante deben ser mayores que cero.",
            "The sample and titrant volumes must be greater than zero.",
        ));
    }
    if !t.titrant.iter().any(|i| i.total > 0.0) {
        return Err(Msg::new(
            "titrant",
            "Indica el valorante y su concentración, por ejemplo NaOH 0,1 M.",
            "Give the titrant and its concentration, for example 0.1 M NaOH.",
        ));
    }
    if let Some(i) = t
        .titrant
        .iter()
        .find(|i| !(i.total >= 0.0 && i.total.is_finite()))
    {
        return Err(Msg::new(
            "titrant",
            format!("La concentración de {} no puede ser negativa.", i.name),
            format!("The concentration of {} cannot be negative.", i.name),
        ));
    }
    let extra: Vec<String> = t.titrant.iter().map(|i| i.name.clone()).collect();
    Problem::with_components(s, &extra)
}

impl<'a> Runner<'a> {
    pub fn new(p: &'a Problem, s: &System, t: &Titration) -> Result<Runner<'a>, Msg> {
        let mut titrant = vec![0.0; p.totals.len()];
        for (i, part) in t.titrant.iter().zip(&p.parts[s.inputs.len()..]) {
            for (j, k) in part {
                titrant[*j] += k * i.total;
            }
        }
        let species = match &t.signal {
            Signal::Free(n) => Some(p.species.iter().position(|x| x.name == *n).ok_or_else(|| {
                Msg::new(
                    "signal",
                    format!("{n} no aparece en esta valoración: elige otra especie para seguirla."),
                    format!("{n} does not appear in this titration: choose another species to follow."),
                )
            })?),
            Signal::Potential if s.pe == Pe::Off => {
                return Err(Msg::new(
                    "signal",
                    "Para seguir el potencial, activa el equilibrio redox y acopla los elementos que cambian de estado de oxidación.",
                    "To follow the potential, enable redox equilibrium and couple the elements that change oxidation state.",
                ))
            }
            Signal::Ph if matches!(s.ph, Ph::Fixed(_)) => {
                return Err(Msg::new(
                    "signal",
                    "Con el pH fijado la curva de pH es una recta. Calcula el pH por balance de carga o sigue otra señal.",
                    "With the pH fixed the pH curve is a flat line. Let the charge balance set the pH or follow another signal.",
                ))
            }
            _ => None,
        };
        Ok(Runner {
            solver: Solver::new(p),
            sample: p.totals.clone(),
            titrant,
            volume: t.volume,
            signal: t.signal.clone(),
            species,
            volts: volts_per_pe(p.celsius),
            p,
        })
    }

    /// Equilibrio tras añadir `v` mL.
    pub fn state(&mut self, v: f64) -> Result<State, Msg> {
        self.state_with(v, 0.0)
    }

    /// Igual, con `blank` mL que consume el disolvente y no la muestra.
    pub fn state_with(&mut self, v: f64, blank: f64) -> Result<State, Msg> {
        let total = self.volume + v;
        for j in 0..self.sample.len() {
            self.solver.totals[j] =
                (self.sample[j] * self.volume + self.titrant[j] * (v - blank)) / total;
        }
        self.solver.dilution = (total / self.volume).ln();
        self.solver.solve()
    }

    pub fn read(&self, r: &State) -> f64 {
        match self.signal {
            Signal::Ph => -r.log_activity(self.p.hydrogen),
            Signal::Potential => self.potential(r),
            Signal::Free(_) => self.species.map_or(f64::NAN, |i| {
                if r.c[i] > 0.0 {
                    -r.c[i].log10()
                } else {
                    f64::NAN
                }
            }),
        }
    }

    fn potential(&self, r: &State) -> f64 {
        let e = self.p.electron;
        e.map_or(f64::NAN, |e| -r.log_activity(e) * self.volts)
    }

    /// Pendiente de la señal por mL, con diferencias centradas.
    fn slope(&mut self, v: f64, h: f64) -> Option<f64> {
        let a = self.state(v - h).ok()?;
        let b = self.state(v + h).ok()?;
        Some((self.read(&b) - self.read(&a)) / (2.0 * h)).filter(|x| x.is_finite())
    }
}

pub fn simulate(s: &System, t: &Titration, cancel: Cancel) -> Checked<Curve> {
    Checked::from_result(run(s, t, cancel))
}

fn run(s: &System, t: &Titration, cancel: Cancel) -> Result<Checked<Curve>, Msg> {
    let p = problem(s, t)?;
    let mut r = Runner::new(&p, s, t)?;
    let n = t.points.clamp(20, 500);
    let mut rows: Vec<(f64, Option<State>)> = Vec::new();
    let mut last_error = None;
    let mut eval = |r: &mut Runner, v: f64| match r.state(v) {
        Ok(x) => Some(x),
        Err(e) => {
            last_error = Some(e);
            None
        }
    };
    for i in 0..=n {
        if cancel() {
            return Err(cancelled());
        }
        let v = t.end * i as f64 / n as f64;
        rows.push((v, eval(&mut r, v)));
    }
    // Más puntos donde la señal salta.
    for _ in 0..12 {
        let y: Vec<f64> = rows
            .iter()
            .map(|x| x.1.as_ref().map_or(f64::NAN, |s| r.read(s)))
            .collect();
        let finite = || y.iter().copied().filter(|v| v.is_finite());
        let range =
            finite().fold(f64::NEG_INFINITY, f64::max) - finite().fold(f64::INFINITY, f64::min);
        let add: Vec<f64> = (1..rows.len())
            .filter(|i| {
                (y[*i] - y[i - 1]).abs() > 0.02 * range && rows[*i].0 - rows[i - 1].0 > 2e-6 * t.end
            })
            .map(|i| 0.5 * (rows[i].0 + rows[i - 1].0))
            .collect();
        if add.is_empty() || rows.len() + add.len() > 1500 {
            break;
        }
        for v in add {
            if cancel() {
                return Err(cancelled());
            }
            let x = eval(&mut r, v);
            rows.push((v, x));
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let gaps = rows.iter().filter(|x| x.1.is_none()).count();
    if gaps == rows.len() {
        return Err(last_error.unwrap_or_else(cancelled));
    }
    let v: Vec<f64> = rows.iter().map(|x| x.0).collect();
    let map = |f: &dyn Fn(&State) -> f64| -> Vec<f64> {
        rows.iter()
            .map(|x| x.1.as_ref().map_or(f64::NAN, f))
            .collect()
    };
    let signal = map(&|s| r.read(s));
    let ph = map(&|s| -s.log_activity(p.hydrogen));
    let potential = map(&|s| r.potential(s));
    let slope = derivative(&v, &signal);
    // Avisos del punto más desfavorable de la curva.
    let mut watch = Watch::new(&p);
    let mut constants: Vec<Constant> = Vec::new();
    let states: Vec<&State> = rows.iter().filter_map(|x| x.1.as_ref()).collect();
    let strongest = states.iter().max_by(|a, b| a.ionic.total_cmp(&b.ionic));
    for x in strongest.into_iter().chain([
        &states[0],
        &states[states.len() / 2],
        &states[states.len() - 1],
    ]) {
        for c in used(&p, x) {
            if !constants
                .iter()
                .any(|k| k.name == c.name && k.kind == c.kind)
            {
                constants.push(c);
            }
        }
    }
    for x in &states {
        watch.see(&p, x);
    }
    let mut warnings = watch.messages(&p);
    for k in 0..=4 {
        let _ = r.state(t.end * f64::from(k) / 4.0);
        if let Some(m) = several_ph(&r.solver.other_ph()) {
            warnings.push(m);
            break;
        }
    }
    if p.balance && p.ions == 0.0 {
        warnings.extend(lone_ions(written_charge(&t.titrant)));
    }
    let mut notes = Vec::new();
    // El primer punto de una valoración redox no define el potencial.
    let only_start = gaps == 1 && rows[0].1.is_none();
    if only_start {
        notes.push(Msg::new(
            "start",
            "Antes de añadir valorante solo hay un estado de oxidación: el potencial no está definido y la curva empieza en el punto siguiente.",
            "Before any titrant is added only one oxidation state is present: the potential is undefined and the curve starts at the next point.",
        ));
    } else if gaps > 0 {
        warnings.push(Msg::new(
            "gaps",
            format!(
                "{gaps} de {} puntos no tienen solución y quedan como huecos.",
                rows.len()
            ),
            format!(
                "{gaps} of {} points have no solution and are left as gaps.",
                rows.len()
            ),
        ));
    }
    notes.push(Msg::new(
        "molal",
        "Se supone que 1 L equivale a 1 kg de agua y que los volúmenes son aditivos. Es válido en disolución diluida.",
        "1 L is taken as 1 kg of water and volumes as additive. This holds for dilute solutions.",
    ));
    let species = p
        .species
        .iter()
        .enumerate()
        .filter(|(i, _)| states.iter().any(|x| x.c[*i] > 1e-9))
        .map(|(i, x)| (x.name.clone(), map(&|s| s.c[i])))
        .collect();
    let equivalence = equivalence(&mut r, &v, &signal, &slope, t.end);
    let gran = if t.signal == Signal::Ph {
        gran(
            &v,
            &ph,
            t.volume,
            equivalence.first().map(|e| e.volume),
            equivalence.last().map(|e| e.volume),
        )
    } else {
        Vec::new()
    };
    let uneven = equivalence.iter().filter(|e| e.skew > 1e-3);
    let uneven: Vec<String> = uneven.map(|e| num::sig(e.volume, 4)).collect();
    if !uneven.is_empty() {
        let list = uneven.join(", ");
        warnings.push(Msg::new(
            "uneven_jump",
            format!("El salto de {list} mL es asimétrico o poco brusco: el máximo de la derivada no coincide del todo con la equivalencia estequiométrica. Usa disoluciones más concentradas para acercarlo."),
            format!("The jump at {list} mL is uneven or not sharp: the maximum of the derivative does not quite match the stoichiometric equivalence. Use more concentrated solutions to bring it closer."),
        ));
    }
    if equivalence.is_empty() {
        notes.push(Msg::new(
            "no_equivalence",
            "No se ve ningún salto: el punto de equivalencia no se alcanza con este volumen o la reacción es demasiado débil.",
            "No jump is visible: the equivalence point is not reached with this volume or the reaction is too weak.",
        ));
    }
    Ok(Checked::new(
        Curve {
            v,
            signal,
            ph,
            potential,
            slope,
            equivalence,
            gran,
            species,
            constants,
            gaps,
        },
        warnings,
        notes,
    ))
}

/// Derivada en una malla no uniforme.
pub fn derivative(x: &[f64], y: &[f64]) -> Vec<f64> {
    let n = x.len();
    (0..n)
        .map(|i| {
            if n < 2 {
                f64::NAN
            } else if i == 0 {
                (y[1] - y[0]) / (x[1] - x[0])
            } else if i == n - 1 {
                (y[n - 1] - y[n - 2]) / (x[n - 1] - x[n - 2])
            } else {
                let (a, b) = (x[i] - x[i - 1], x[i + 1] - x[i]);
                let (p, q) = ((y[i] - y[i - 1]) / a, (y[i + 1] - y[i]) / b);
                (p * b + q * a) / (a + b)
            }
        })
        .collect()
}

/// Máximos de la derivada, afinados con el propio equilibrio.
fn equivalence(r: &mut Runner, v: &[f64], y: &[f64], slope: &[f64], end: f64) -> Vec<Equivalence> {
    let mut out = Vec::new();
    for i in peaks(v, slope) {
        let (mut a, mut b) = (v[i - 1], v[(i + 1).min(v.len() - 1)]);
        let h = (0.05 * (b - a)).max(1e-7 * end);
        let f = |r: &mut Runner, x: f64| r.slope(x, h).map_or(0.0, f64::abs);
        // Sección áurea.
        let g = 0.618_033_988_749_894_9;
        let (mut c, mut d) = (b - g * (b - a), a + g * (b - a));
        let (mut fc, mut fd) = (f(r, c), f(r, d));
        for _ in 0..40 {
            if fc > fd {
                b = d;
                d = c;
                fd = fc;
                c = b - g * (b - a);
                fc = f(r, c);
            } else {
                a = c;
                c = d;
                fc = fd;
                d = a + g * (b - a);
                fd = f(r, d);
            }
        }
        let x = 0.5 * (a + b);
        let Ok(s) = r.state(x) else { continue };
        let signal = r.read(&s);
        if signal.is_finite() && (y[i] - signal).abs() < 5.0 {
            let skew = skew(r, v, slope, i, x, h);
            out.push(Equivalence {
                volume: x,
                signal,
                ph: -s.log_activity(r.p.hydrogen),
                slope: r.slope(x, h).unwrap_or(slope[i]),
                skew,
            });
        }
    }
    out
}

/// Asimetría a media altura del máximo de la derivada en `x`, cercano a `v[i]`.
fn skew(r: &mut Runner, v: &[f64], slope: &[f64], i: usize, x: f64, h: f64) -> f64 {
    let half = 0.5 * r.slope(x, h).map_or(0.0, f64::abs);
    let low = |k: &usize| !(slope[*k].abs() > half);
    let left = (0..i).rev().find(low).unwrap_or(0);
    let right = (i + 1..v.len()).find(low).unwrap_or(v.len() - 1);
    let mut edge = |mut far: f64| {
        let mut near = x;
        for _ in 0..30 {
            let m = 0.5 * (near + far);
            if r.slope(m, h).is_some_and(|s| s.abs() > half) {
                near = m;
            } else {
                far = m;
            }
        }
        near
    };
    ((0.5 * (edge(v[left]) + edge(v[right])) - x) / x).abs()
}

/// Máximos claros del valor absoluto de la derivada, sin contar los extremos.
pub fn peaks(x: &[f64], slope: &[f64]) -> Vec<usize> {
    // Junto a un hueco no se puede saber si hay un máximo.
    let s: Vec<f64> = slope
        .iter()
        .map(|v| {
            if v.is_finite() {
                v.abs()
            } else {
                f64::INFINITY
            }
        })
        .collect();
    let n = s.len();
    let mut out: Vec<usize> = Vec::new();
    for i in 1..n.saturating_sub(1) {
        if !(s[i] >= s[i - 1] && s[i] > s[i + 1]) || s[i] == 0.0 || s[i].is_infinite() {
            continue;
        }
        // El valle a cada lado, hasta un máximo mayor o el extremo.
        let valley = |it: &mut dyn Iterator<Item = usize>| {
            let mut low = f64::INFINITY;
            for k in it {
                if s[k] > s[i] {
                    break;
                }
                low = low.min(s[k]);
            }
            low
        };
        let left = valley(&mut (0..i).rev());
        let right = valley(&mut (i + 1..n));
        let span = x[n - 1] - x[0];
        if s[i] > 1.6 * left.max(right) && x[i] - x[0] > 1e-3 * span {
            out.push(i);
        }
    }
    out
}

/// Funciones de Gran y sus rectas cerca de la equivalencia.
fn gran(v: &[f64], ph: &[f64], v0: f64, first: Option<f64>, last: Option<f64>) -> Vec<Gran> {
    let ends: Vec<f64> = ph.iter().copied().filter(|x| x.is_finite()).collect();
    let Some(rises) = ends.first().zip(ends.last()).map(|(a, b)| b > a) else {
        return Vec::new();
    };
    // Al añadir base se consume H+; al añadir ácido, OH−.
    let sign = if rises { -1.0 } else { 1.0 };
    // Se normaliza para no manejar exponentes extremos.
    let scale = if rises { 0.0 } else { 14.0 };
    let before = |x: f64| 10f64.powf(sign * x - scale * sign);
    let after = |x: f64| 10f64.powf(-sign * x - (14.0 - scale) * -sign);
    let table: [(&str, Vec<f64>, Option<(f64, f64)>); 3] = [
        (
            "strong",
            v.iter()
                .zip(ph)
                .map(|(v, p)| (v0 + v) * before(*p))
                .collect(),
            first.map(|e| (0.8 * e, 0.97 * e)),
        ),
        (
            "weak",
            v.iter().zip(ph).map(|(v, p)| v * before(*p)).collect(),
            first.map(|e| (0.8 * e, 0.97 * e)),
        ),
        (
            "excess",
            v.iter()
                .zip(ph)
                .map(|(v, p)| (v0 + v) * after(*p))
                .collect(),
            last.map(|e| (1.03 * e, 1.2 * e)),
        ),
    ];
    let mut out: Vec<Gran> = table
        .into_iter()
        .map(|(kind, y, window)| {
            let (from, to) = window.unwrap_or((0.0, 0.0));
            let pts: Vec<(f64, f64)> = v
                .iter()
                .zip(&y)
                .filter(|(v, y)| **v >= from && **v <= to && y.is_finite())
                .map(|(a, b)| (*a, *b))
                .collect();
            let (volume, r2) = line(&pts);
            // Si no es una recta de verdad, cada mitad corta en un sitio y no
            // sirve para extrapolar, por alto que sea R².
            let (left, right) = pts.split_at(pts.len() / 2);
            let straight = |x: f64| {
                [left, right].iter().all(|h| {
                    let cut = line(h).0;
                    cut.is_some_and(|c| (c - x).abs() < 2e-3 * x.abs())
                })
            };
            Gran {
                kind: kind.into(),
                y,
                volume: volume.filter(|x| window.is_some() && r2 > 0.99997 && straight(*x)),
                from,
                to,
                r2,
            }
        })
        .collect();
    // Antes de la equivalencia solo vale una: la del ácido fuerte o la del débil.
    if out[0].volume.is_some() && out[1].volume.is_some() {
        let worse = usize::from(out[0].r2 >= out[1].r2);
        out[worse].volume = None;
    }
    out
}

/// Corte con el eje horizontal y R² de la recta por unos puntos.
fn line(p: &[(f64, f64)]) -> (Option<f64>, f64) {
    let n = p.len() as f64;
    if p.len() < 3 {
        return (None, 0.0);
    }
    let (mx, my) = (
        p.iter().map(|q| q.0).sum::<f64>() / n,
        p.iter().map(|q| q.1).sum::<f64>() / n,
    );
    let sxx: f64 = p.iter().map(|q| (q.0 - mx).powi(2)).sum();
    let syy: f64 = p.iter().map(|q| (q.1 - my).powi(2)).sum();
    let sxy: f64 = p.iter().map(|q| (q.0 - mx) * (q.1 - my)).sum();
    if sxx == 0.0 || sxy == 0.0 {
        return (None, 0.0);
    }
    (Some(mx - my * sxx / sxy), sxy * sxy / (sxx * syy))
}

/// Volúmenes en los que la señal pasa por un valor.
pub fn crossings(v: &[f64], y: &[f64], level: f64) -> Vec<f64> {
    (1..v.len())
        .filter(|i| (y[i - 1] - level) * (y[*i] - level) < 0.0)
        .map(|i| v[i - 1] + (v[i] - v[i - 1]) * (level - y[i - 1]) / (y[i] - y[i - 1]))
        .collect()
}

/// Nombre visible de la señal.
pub fn signal_name(s: &Signal) -> String {
    match s {
        Signal::Ph => "pH".into(),
        Signal::Potential => "E (V)".into(),
        Signal::Free(n) => format!("p[{}]", base().display(n)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        activity::Activity,
        report::Status,
        system::{Ph, Solids},
    };

    fn titrant(n: &str, c: f64) -> Vec<Input> {
        vec![Input {
            name: n.into(),
            total: c,
        }]
    }

    fn go(s: &System, t: &Titration) -> Checked<Curve> {
        simulate(s, t, &|| false)
    }

    #[test]
    fn strong_and_weak_acids() {
        let t = Titration {
            titrant: titrant("NaOH", 0.1),
            ..Default::default()
        };
        let r = go(&System::with(&[("HCl", 0.1)]), &t);
        assert_eq!(r.status, Status::Verified, "{:?}", r.warnings);
        let c = r.value.unwrap();
        assert_eq!(c.equivalence.len(), 1);
        assert!(
            (c.equivalence[0].volume - 25.0).abs() < 1e-3,
            "{:?}",
            c.equivalence
        );
        assert!((c.equivalence[0].ph - 7.0).abs() < 0.05);
        for g in c.gran.iter().filter(|g| g.kind != "weak") {
            assert!(
                (g.volume.unwrap() - 25.0).abs() < 0.3,
                "{} {:?}",
                g.kind,
                g.volume
            );
        }
        let s = System {
            activity: Activity::Ideal,
            ..System::with(&[("CH3COOH", 0.1)])
        };
        let c = go(&s, &t).value.unwrap();
        assert!((c.equivalence[0].volume - 25.0).abs() < 1e-3);
        // En la semiequivalencia el pH es el pKa.
        let i = c.v.iter().position(|v| (*v - 12.5).abs() < 0.2).unwrap();
        assert!((c.ph[i] - 4.757).abs() < 0.03, "{}", c.ph[i]);
        assert!(
            (c.gran[1].volume.unwrap() - 25.0).abs() < 0.1,
            "{:?}",
            c.gran[1].volume
        );
    }

    #[test]
    fn polyprotic_and_mixtures() {
        let t = Titration {
            titrant: titrant("NaOH", 0.1),
            end: 70.0,
            ..Default::default()
        };
        let c = go(&System::with(&[("H3PO4", 0.1)]), &t).value.unwrap();
        let v: Vec<f64> = c.equivalence.iter().map(|e| e.volume).collect();
        assert_eq!(v.len(), 2, "{v:?}");
        assert!(
            (v[0] - 25.0).abs() < 0.05 && (v[1] - 50.0).abs() < 0.1,
            "{v:?}"
        );
        // Carbonato con ácido: dos saltos.
        let t = Titration {
            titrant: titrant("HCl", 0.1),
            end: 60.0,
            ..Default::default()
        };
        let c = go(&System::with(&[("Na2CO3", 0.1)]), &t).value.unwrap();
        assert_eq!(c.equivalence.len(), 2, "{:?}", c.equivalence);
    }

    #[test]
    fn complexometric_precipitation_and_redox() {
        let s = System {
            ph: Ph::Fixed(10.0),
            ..System::with(&[("CaCl2", 0.01)])
        };
        let t = Titration {
            titrant: titrant("Na2H2C10H12N2O8", 0.01),
            signal: Signal::Free("Ca+2".into()),
            ..Default::default()
        };
        let c = go(&s, &t).value.unwrap();
        assert!(
            (c.equivalence[0].volume - 25.0).abs() < 0.01,
            "{:?}",
            c.equivalence
        );
        let s = System {
            solids: Solids::List(vec!["Cerargyrite".into(), "Iodyrite".into()]),
            ..System::with(&[("NaCl", 0.05), ("KI", 0.05)])
        };
        let t = Titration {
            titrant: titrant("AgNO3", 0.1),
            signal: Signal::Free("Ag+".into()),
            end: 40.0,
            ..Default::default()
        };
        let c = go(&s, &t).value.unwrap();
        let v: Vec<f64> = c.equivalence.iter().map(|e| e.volume).collect();
        assert_eq!(v.len(), 2, "{v:?}");
        assert!(
            (v[0] - 12.5).abs() < 0.05 && (v[1] - 25.0).abs() < 0.05,
            "{v:?}"
        );
        let s = System {
            pe: Pe::Balance,
            coupled: vec!["Fe".into(), "Mn".into()],
            ..System::with(&[("FeSO4", 0.05), ("H2SO4", 0.5)])
        };
        let t = Titration {
            titrant: titrant("KMnO4", 0.01),
            signal: Signal::Potential,
            ..Default::default()
        };
        let r = go(&s, &t);
        let c = r.value.unwrap();
        assert!(c.signal[0].is_nan() && c.gaps == 1);
        assert_eq!(c.equivalence.len(), 1, "{:?}", c.equivalence);
        assert!(
            (c.equivalence[0].volume - 25.0).abs() < 0.01,
            "{:?}",
            c.equivalence
        );
    }

    #[test]
    fn explains_missing_data() {
        let s = System::with(&[("HCl", 0.1)]);
        assert_eq!(go(&s, &Titration::default()).warnings[0].code, "titrant");
        let t = Titration {
            titrant: titrant("NaOH", 0.1),
            signal: Signal::Potential,
            ..Default::default()
        };
        assert_eq!(go(&s, &t).warnings[0].code, "signal");
    }
}
