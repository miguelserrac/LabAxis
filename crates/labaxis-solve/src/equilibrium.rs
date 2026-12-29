//! Resolución del equilibrio.
//!
//! Con coeficientes de actividad fijos, los balances son las condiciones de
//! mínimo de una función convexa de los potenciales `x = ln a` de los
//! componentes: F(x) = Σ c(x) − Σ T·x. Los sólidos son restricciones lineales
//! `IAP ≤ K` y sus cantidades, los multiplicadores. Se minimiza con Newton
//! amortiguado y un conjunto activo, y la fuerza iónica se cierra por fuera.

use crate::{
    activity::{Activity, LN10},
    build::{Phase, Problem},
};
use labaxis_chem::Msg;
use labaxis_numeric::{lu::Lu, roots::brent};
use std::collections::BTreeSet;

/// Estado de equilibrio.
#[derive(Clone, Debug)]
pub struct State {
    /// ln de actividad de cada componente; `NEG_INFINITY` si no está.
    pub x: Vec<f64>,
    /// Molalidad de cada especie.
    pub c: Vec<f64>,
    /// log10 γ de cada especie.
    pub log_gamma: Vec<f64>,
    pub ionic: f64,
    pub water: f64,
    /// Moles precipitados de cada fase activa, por kg de agua.
    pub solids: Vec<(usize, f64)>,
    /// Moles disueltos desde cada gas abierto, o contenidos en cada gas cerrado.
    pub gases: Vec<f64>,
    /// log10 del índice de saturación de cada fase (presión, en los gases).
    pub saturation: Vec<f64>,
    pub mass_error: f64,
    pub charge_error: f64,
    /// Carga neta en eq/kg.
    pub charge: f64,
    pub iterations: usize,
}

impl State {
    pub fn log_activity(&self, component: usize) -> f64 {
        self.x[component] / LN10
    }
}

/// Resuelve un problema muchas veces conservando el último estado.
#[derive(Clone)]
pub struct Solver<'a> {
    pub p: &'a Problem,
    pub totals: Vec<f64>,
    pub fixed: Vec<Option<f64>>,
    /// ln de lo que ha crecido la disolución: un gas encerrado con ella ocupa
    /// siempre lo mismo, pero menos por kg de agua.
    pub dilution: f64,
    warm: Option<Warm>,
    lu: Lu<f64>,
    work: Work,
}

#[derive(Clone)]
struct Warm {
    x: Vec<f64>,
    active: Vec<usize>,
    ionic: f64,
    water: f64,
}

#[derive(Clone, Default)]
struct Work {
    /// Componentes con incógnita.
    free: Vec<usize>,
    on: Vec<bool>,
    /// Especies que pueden existir.
    species: Vec<usize>,
    /// Fases que pueden existir.
    phases: Vec<usize>,
    offset: Vec<f64>,
    c: Vec<f64>,
    gas: Vec<f64>,
    hess: Vec<f64>,
    grad: Vec<f64>,
    scale: Vec<f64>,
}

const NEWTON: usize = 400;
/// Más allá de esta fuerza iónica ningún modelo de la aplicación tiene sentido:
/// Davies da γ > 1 y crece sin límite, con raíces espurias.
const MAX_IONIC: f64 = 6.0;
/// Actividad del agua mínima admisible.
const MIN_WATER: f64 = 0.5;
/// Tolerancia de los residuos relativos.
const TOL: f64 = 1e-13;

fn no_solution(es: &str, en: &str) -> Msg {
    Msg::new("no_solution", es, en)
}

impl<'a> Solver<'a> {
    pub fn new(p: &'a Problem) -> Solver<'a> {
        Solver {
            p,
            totals: p.totals.clone(),
            fixed: p.fixed.clone(),
            dilution: 0.0,
            warm: None,
            lu: Lu::default(),
            work: Work::default(),
        }
    }

    pub fn set_ph(&mut self, ph: f64) {
        self.fixed[self.p.hydrogen] = Some(-ph * LN10);
    }

    pub fn set_pe(&mut self, pe: f64) {
        if let Some(e) = self.p.electron {
            self.fixed[e] = Some(-pe * LN10);
        }
    }

    /// Olvida el último estado.
    pub fn restart(&mut self) {
        self.warm = None;
    }

    pub fn solve(&mut self) -> Result<State, Msg> {
        let h = self.p.hydrogen;
        if !self.p.balance || self.fixed[h].is_some() {
            return self.solve_fixed();
        }
        // Con actividades impuestas (también el pe) la carga no equivale al
        // balance de protones: se busca el pH que la anula.
        let conserved = (0..self.fixed.len()).all(|j| self.fixed[j].is_none());
        if conserved {
            self.totals[h] = self.p.neutral_protons(&self.totals);
            return self.solve_fixed();
        }
        let guess = self.warm.as_ref().map(|w| -w.x[h] / LN10);
        let charge = |s: &mut Self, ph: f64| {
            s.set_ph(ph);
            s.solve_fixed()
        };
        let mut out = Err(no_solution(
            "Ningún pH entre −2 y 16 anula la carga con las actividades impuestas. Libera alguna o añade un contraión.",
            "No pH between −2 and 16 balances the charge with the imposed activities. Release one or add a counter-ion.",
        ));
        let (mut a, mut b) = match guess {
            Some(g) => (g - 0.5, g + 0.5),
            None => (4.0, 10.0),
        };
        // La carga disminuye al subir el pH. Los extremos se alejan hasta que
        // cambia de signo; donde no haya solución, se retrocede.
        let mut bracket = false;
        let mut steps = (2.0, 2.0);
        let mut known = (None::<f64>, None::<f64>);
        for _ in 0..60 {
            let mut failed = None;
            if known.0.is_none() {
                match charge(self, a) {
                    Ok(r) => known.0 = Some(r.charge),
                    Err(e) => failed = Some((e, true)),
                }
            }
            if known.1.is_none() && failed.is_none() {
                match charge(self, b) {
                    Ok(r) => known.1 = Some(r.charge),
                    Err(e) => failed = Some((e, false)),
                }
            }
            match (failed, known) {
                (Some((e, low)), _) => {
                    let step = if low { &mut steps.0 } else { &mut steps.1 };
                    *step *= 0.5;
                    if *step < 1e-3 {
                        out = Err(e);
                        break;
                    }
                    if low {
                        a += *step;
                    } else {
                        b -= *step;
                    }
                }
                (None, (Some(qa), Some(qb))) => {
                    if qa >= 0.0 && qb <= 0.0 {
                        bracket = true;
                        break;
                    }
                    if qa < 0.0 {
                        (b, known.1) = (a, known.0);
                        a -= steps.0;
                        known.0 = None;
                    } else {
                        (a, known.0) = (b, known.1);
                        b += steps.1;
                        known.1 = None;
                    }
                }
                _ => {}
            }
            if a < -4.0 || b > 18.0 {
                break;
            }
        }
        if !bracket {
            if let Some(ends) = self.scan_charge() {
                (a, b) = ends;
                bracket = true;
            }
        }
        if bracket {
            let mut best: Option<State> = None;
            brent(a, b, 1e-14, |ph| {
                let r = charge(self, ph).ok()?;
                let q = r.charge;
                if best.as_ref().is_none_or(|b| q.abs() < b.charge.abs()) {
                    best = Some(r);
                }
                Some(q)
            });
            // La carga debe anularse; si no, no hay solución.
            if let Some(s) = best.filter(|s| s.charge_error < 1e-10) {
                out = Ok(s);
            }
        }
        self.fixed[h] = None;
        out
    }

    /// Recorre todo el intervalo de pH en busca de un cambio de signo de la
    /// carga. Con el pe impuesto puede haber pH sin solución junto al buscado.
    fn scan_charge(&mut self) -> Option<(f64, f64)> {
        let mut charge = |ph: f64| {
            self.set_ph(ph);
            self.solve_fixed().ok().map(|r| r.charge)
        };
        let mut last: Option<(f64, Option<f64>)> = None;
        for i in 0..=40 {
            let ph = -3.0 + 0.5 * f64::from(i);
            let q = charge(ph);
            if let Some((before, p)) = last {
                match (p, q) {
                    (Some(p), Some(q)) if p >= 0.0 && q <= 0.0 => return Some((before, ph)),
                    // El cambio puede estar entre un pH con solución y el
                    // borde de los que no la tienen.
                    (Some(p), None) if p > 0.0 => {
                        let (mut good, mut bad) = (before, ph);
                        for _ in 0..40 {
                            let m = 0.5 * (good + bad);
                            match charge(m) {
                                Some(q) if q <= 0.0 => return Some((good, m)),
                                Some(_) => good = m,
                                None => bad = m,
                            }
                        }
                    }
                    (None, Some(q)) if q < 0.0 => {
                        let (mut bad, mut good) = (before, ph);
                        for _ in 0..40 {
                            let m = 0.5 * (good + bad);
                            match charge(m) {
                                Some(q) if q >= 0.0 => return Some((m, good)),
                                Some(_) => good = m,
                                None => bad = m,
                            }
                        }
                    }
                    _ => {}
                }
            }
            last = Some((ph, q));
        }
        None
    }

    /// Con el pe impuesto, los cambios de estado de oxidación pueden anular la
    /// carga a más de un pH. Devuelve todos los que lo hacen, si son varios.
    pub fn other_ph(&self) -> Vec<f64> {
        let p = self.p;
        let imposed = p.electron.is_some_and(|e| self.fixed[e].is_some());
        if !imposed || !p.balance || self.fixed[p.hydrogen].is_some() {
            return Vec::new();
        }
        let mut s = self.clone();
        let mut out = Vec::new();
        let mut last: Option<(f64, f64)> = None;
        for i in 0..=80 {
            let ph = -3.0 + 0.25 * f64::from(i);
            s.set_ph(ph);
            let q = s.solve_fixed().ok().map(|r| r.charge);
            if let Some(((a, qa), qb)) = last.zip(q) {
                if (qa > 0.0) != (qb > 0.0) {
                    out.push(a + (ph - a) * qa / (qa - qb));
                }
            }
            last = q.map(|q| (ph, q));
        }
        if out.len() < 2 {
            out.clear();
        }
        out
    }

    /// Equilibrio con el pH conocido o dado por su balance de protones.
    fn solve_fixed(&mut self) -> Result<State, Msg> {
        self.prepare()?;
        let warm = self.warm.clone();
        let mut out = match &warm {
            Some(w) if w.x.len() == self.totals.len() => self.close_ionic(w.clone()),
            _ => Err(no_solution("", "")),
        };
        // Otros puntos de partida si el anterior no sirve.
        for start in 0..4 {
            // Sin fuerza iónica posible no depende del punto de partida.
            if out.is_ok() || (start > 0 && no_ionic(&out)) {
                break;
            }
            let w = self.guess(start);
            out = self.close_ionic(w);
        }
        if out.is_err() && !no_ionic(&out) {
            out = self.continuation();
        }
        match &out {
            Ok(s) => {
                self.warm = Some(Warm {
                    x: s.x.clone(),
                    active: s.solids.iter().map(|x| x.0).collect(),
                    ionic: s.ionic,
                    water: s.water,
                });
            }
            Err(_) => self.warm = None,
        }
        out
    }

    /// Resuelve primero versiones más diluidas del mismo sistema.
    fn continuation(&mut self) -> Result<State, Msg> {
        let full = self.totals.clone();
        let mut w = self.guess(0);
        let mut last = Err(no_solution("", ""));
        for k in (0..=12).rev() {
            let f = 0.5f64.powi(k);
            for (t, x) in self.totals.iter_mut().zip(&full) {
                *t = x * f;
            }
            last = self.close_ionic(w.clone());
            if let Ok(s) = &last {
                w = Warm {
                    x: s.x.clone(),
                    active: s.solids.iter().map(|x| x.0).collect(),
                    ionic: s.ionic,
                    water: s.water,
                };
            }
        }
        self.totals = full;
        last
    }

    /// Decide qué componentes, especies y fases pueden existir.
    fn prepare(&mut self) -> Result<(), Msg> {
        let p = self.p;
        let n = p.components.len();
        let w = &mut self.work;
        w.on = vec![true; n];
        for j in 0..n {
            let supplied = self.fixed[j].is_some()
                || self.totals[j] != 0.0
                || p.gases
                    .iter()
                    .any(|g| g.closed.is_none() && p.phases[g.phase].nu.iter().any(|x| x.0 == j));
            w.on[j] = supplied || j == p.hydrogen || Some(j) == p.electron;
        }
        let on = |nu: &[(usize, f64)]| nu.iter().all(|(j, _)| w.on[*j]);
        w.species = (0..p.species.len())
            .filter(|i| on(&p.species[*i].nu))
            .collect();
        w.phases = (0..p.phases.len())
            .filter(|k| on(&p.phases[*k].nu))
            .collect();
        w.free = (0..n)
            .filter(|j| w.on[*j] && self.fixed[*j].is_none())
            .collect();
        if let Some(e) = p.electron.filter(|e| self.fixed[*e].is_none()) {
            let mut signs = (false, false);
            for i in &w.species {
                for (j, v) in &p.species[*i].nu {
                    if *j == e {
                        signs.0 |= *v < 0.0;
                        signs.1 |= *v > 0.0;
                    }
                }
            }
            let t = self.totals[e];
            let gas = p
                .gases
                .iter()
                .any(|g| p.phases[g.phase].nu.iter().any(|x| x.0 == e));
            if !gas && ((!signs.0 && t <= 0.0) || (!signs.1 && t >= 0.0)) {
                return Err(Msg::new(
                    "pe_undefined",
                    "El pe no está definido: solo hay un estado de oxidación. Añade el otro miembro del par o fija el pe.",
                    "pe is undefined: only one oxidation state is present. Add the other half of the couple or fix pe.",
                ));
            }
        }
        Ok(())
    }

    fn guess(&self, k: usize) -> Warm {
        let p = self.p;
        let ph = [7.0, 3.0, 11.0, 5.0][k];
        let mut x = vec![f64::NEG_INFINITY; p.components.len()];
        for j in 0..x.len() {
            if !self.work.on[j] {
                continue;
            }
            x[j] = match self.fixed[j] {
                Some(f) => f,
                None if j == p.hydrogen => -ph * LN10,
                None if Some(j) == p.electron => -[4.0, 12.0, -4.0, 0.0][k] * LN10,
                None => self.totals[j].abs().max(1e-12).ln() - 2.0 * k as f64,
            };
        }
        // Un complejo muy estable con todo el metal libre daría concentraciones
        // sin sentido, donde Newton no avanza: se bajan sus componentes.
        let most = self.totals.iter().fold(1e-12f64, |a, t| a.max(t.abs()));
        let top = most.ln() + 2.0;
        let moves = |j: usize| self.fixed[j].is_none() && j != p.hydrogen && Some(j) != p.electron;
        for _ in 0..3 {
            for i in &self.work.species {
                let s = &p.species[*i];
                let over = s.ln_k + s.nu.iter().map(|(j, v)| v * x[*j]).sum::<f64>() - top;
                let sum: f64 =
                    s.nu.iter()
                        .filter(|n| moves(n.0))
                        .map(|n| n.1.max(0.0))
                        .sum();
                if over > 0.0 && sum > 0.0 {
                    for (j, _) in s.nu.iter().filter(|n| moves(n.0) && n.1 > 0.0) {
                        x[*j] -= over / sum;
                    }
                }
            }
        }
        Warm {
            x,
            active: Vec::new(),
            ionic: p.ionic.unwrap_or(0.0),
            water: 1.0,
        }
    }

    /// Busca la fuerza iónica que coincide con la que resulta de la especiación.
    fn close_ionic(&mut self, w: Warm) -> Result<State, Msg> {
        let mut w = w;
        for j in 0..w.x.len() {
            if let Some(f) = self.fixed[j] {
                w.x[j] = f;
            } else if !self.work.on[j] {
                w.x[j] = f64::NEG_INFINITY;
            } else if !w.x[j].is_finite() {
                w.x[j] = self.totals[j].abs().max(1e-12).ln();
            }
        }
        w.active.retain(|k| self.work.phases.contains(k));
        let mut iterations = 0;
        let simple = self.p.activity == Activity::Ideal;
        let (mut lo, mut hi) = (0.0f64, f64::INFINITY);
        let mut previous: Option<(f64, f64)> = None;
        let mut i = self.p.ionic.unwrap_or(w.ionic).clamp(0.0, 50.0);
        let mut water = if simple { 1.0 } else { w.water };
        for _ in 0..200 {
            let solids = self.active_set(&mut w, i, water, &mut iterations)?;
            let (found, sum) = self.ionic();
            let next_water = self.p.activity.water(sum).max(MIN_WATER);
            let g = found - i;
            let drift = (next_water - water).abs();
            let settled = self.p.ionic.is_some() || g.abs() <= 1e-12 * (1.0 + i);
            if simple || (settled && drift < 1e-13) {
                if !simple && (water <= MIN_WATER || (self.p.ionic.is_none() && i > MAX_IONIC)) {
                    break;
                }
                return self.finish(
                    &w.x,
                    solids,
                    if simple { found } else { i },
                    water,
                    iterations,
                );
            }
            water = next_water;
            // El intervalo solo vale si la actividad del agua ya no se mueve.
            if self.p.ionic.is_some() || drift > 0.01 * g.abs().max(1e-12) {
                continue;
            }
            if lo > MAX_IONIC {
                break;
            }
            // Secante protegida por el intervalo en que cambia de signo.
            if g > 0.0 {
                lo = lo.max(i);
            } else {
                hi = hi.min(i);
            }
            let mut next = match previous {
                Some((a, ga)) if (g - ga).abs() > 1e-300 && a != i => i - g * (i - a) / (g - ga),
                _ => found,
            };
            // Cerca de la solución las diferencias son ruido: vale el punto fijo.
            if g.abs() < 1e-12 {
                next = found;
                (lo, hi) = (0.0, f64::INFINITY);
            } else if !(next > lo && next < hi) {
                next = if hi.is_finite() {
                    0.5 * (lo + hi)
                } else {
                    found.min(2.0 * i + 1.0)
                };
            }
            previous = Some((i, g));
            i = next.clamp(0.0, 100.0);
        }
        Err(Msg::new(
            "ionic_strength",
            "La fuerza iónica no converge: la disolución es demasiado concentrada para el modelo de actividad. Prueba a diluir, a fijar la fuerza iónica o a usar el modelo ideal.",
            "The ionic strength does not converge: the solution is too concentrated for the activity model. Dilute it, fix the ionic strength or use the ideal model.",
        ))
    }

    fn ionic(&self) -> (f64, f64) {
        let mut i = 0.0;
        let mut m = 0.0;
        for s in &self.work.species {
            let c = self.work.c[*s];
            let z = self.p.species[*s].charge;
            i += 0.5 * z * z * c;
            m += c;
        }
        (i, m)
    }

    /// Mínimo con las fases que correspondan. Devuelve los moles de cada una.
    fn active_set(
        &mut self,
        w: &mut Warm,
        ionic: f64,
        water: f64,
        iterations: &mut usize,
    ) -> Result<Vec<(usize, f64)>, Msg> {
        let p = self.p;
        let lw = water.ln();
        self.work.offset.resize(p.species.len(), 0.0);
        for i in &self.work.species {
            let s = &p.species[*i];
            self.work.offset[*i] =
                s.ln_k + s.water * lw - LN10 * p.activity.log_gamma(p.debye, s.charge, ionic);
        }
        let open: Vec<usize> = p
            .gases
            .iter()
            .filter(|g| g.closed.is_none())
            .map(|g| g.phase)
            .collect();
        let limit = |k: usize| -> f64 {
            let pressure = p.gases.iter().find(|g| g.phase == k && g.closed.is_none());
            p.phases[k].ln_k + pressure.map_or(0.0, |g| g.ln_p) - p.phases[k].water * lw
        };
        let candidates: Vec<usize> = (self.work.phases.iter().copied())
            .filter(|k| p.phases[*k].allowed && !open.contains(k))
            .collect();
        w.active.retain(|k| candidates.contains(k));
        let mut seen: BTreeSet<Vec<usize>> = BTreeSet::new();
        for round in 0..300 {
            let mut set = open.clone();
            set.extend(&w.active);
            let amounts = match self.newton(&mut w.x, &set, &limit, iterations) {
                Ok(a) => a,
                Err(e) if w.active.is_empty() => {
                    return Err(e);
                }
                Err(_) => {
                    if round > 0 && seen.is_empty() {
                        return Err(self.failure());
                    }
                    w.active.clear();
                    w.x = self.guess(round % 4).x;
                    seen.clear();
                    seen.insert(vec![usize::MAX, round]);
                    if round > 20 {
                        return Err(self.failure());
                    }
                    continue;
                }
            };
            let solids = &amounts[open.len()..];
            // Una cantidad negativa indica una fase que se disuelve del todo.
            let worst = (0..solids.len())
                .filter(|i| solids[*i] < 0.0)
                .min_by(|a, b| solids[*a].total_cmp(&solids[*b]));
            let mut key = w.active.clone();
            key.sort_unstable();
            let cycling = !seen.insert(key);
            if let Some(i) = worst {
                // Si se repite un conjunto se sigue el orden de los índices,
                // que no puede entrar en ciclo.
                let i = if cycling {
                    (0..solids.len())
                        .filter(|i| solids[*i] < 0.0)
                        .min_by_key(|i| w.active[*i])
                        .unwrap_or(i)
                } else {
                    i
                };
                w.active.remove(i);
                continue;
            }
            let over = |x: &[f64], k: usize| product(&p.phases[k], x) - limit(k);
            let new = candidates
                .iter()
                .copied()
                .filter(|k| !w.active.contains(k) && over(&w.x, *k) > 1e-10);
            let new = if cycling {
                new.min()
            } else {
                new.max_by(|a, b| over(&w.x, *a).total_cmp(&over(&w.x, *b)))
            };
            let Some(k) = new else {
                return Ok(w
                    .active
                    .iter()
                    .copied()
                    .zip(solids.iter().copied())
                    .collect());
            };
            // Regla de las fases: si la nueva depende de las activas, sale la
            // que antes se agota al formarla.
            if let Some(alpha) = self.dependence(&set, k) {
                let out = (0..w.active.len())
                    .filter(|i| alpha[open.len() + i] > 1e-9)
                    .min_by(|a, b| {
                        let r = |i: usize| solids[i] / alpha[open.len() + i];
                        r(*a).total_cmp(&r(*b))
                    });
                match out {
                    Some(i) => {
                        w.active.remove(i);
                    }
                    None => {
                        return Err(Msg::new(
                            "infeasible",
                            format!(
                                "{} precipitaría sin límite con las actividades impuestas.",
                                p.phases[k].name
                            ),
                            format!(
                                "{} would precipitate without limit at the imposed activities.",
                                p.phases[k].name
                            ),
                        ))
                    }
                }
            }
            w.active.push(k);
        }
        Err(self.failure())
    }

    /// Coeficientes con que `k` se escribe en función de `set`, si depende de él.
    fn dependence(&self, set: &[usize], k: usize) -> Option<Vec<f64>> {
        let free = &self.work.free;
        let row = |k: usize| -> Vec<f64> {
            let mut r = vec![0.0; free.len()];
            for (j, v) in &self.p.phases[k].nu {
                if let Some(i) = free.iter().position(|f| f == j) {
                    r[i] = *v;
                }
            }
            r
        };
        let rows: Vec<Vec<f64>> = set.iter().map(|s| row(*s)).collect();
        let target = row(k);
        let m = rows.len();
        let mut sol = vec![0.0; m];
        if m > 0 {
            let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
            let mut lu = Lu::default();
            if !lu.factor(m, |i, j| dot(&rows[i], &rows[j]), 1e-12) {
                return None;
            }
            for i in 0..m {
                sol[i] = dot(&rows[i], &target);
            }
            lu.solve(&mut sol);
        }
        let mut rest = target;
        for (r, a) in rows.iter().zip(&sol) {
            for (x, y) in rest.iter_mut().zip(r) {
                *x -= a * y;
            }
        }
        rest.iter().all(|x| x.abs() < 1e-7).then_some(sol)
    }

    /// Concentraciones, gradiente, hessiano y valor de la función en `x`.
    fn evaluate(&mut self, x: &[f64], derivatives: bool) -> f64 {
        let p = self.p;
        let w = &mut self.work;
        let m = w.free.len();
        let slot = |j: usize| w.free.iter().position(|f| *f == j);
        let mut value = 0.0;
        w.c.clear();
        w.c.resize(p.species.len(), 0.0);
        if derivatives {
            w.grad.clear();
            w.scale.clear();
            for j in &w.free {
                w.grad.push(-self.totals[*j]);
                w.scale.push(self.totals[*j].abs());
            }
            w.hess.clear();
            w.hess.resize(m * m, 0.0);
        }
        let mut term = |nu: &[(usize, f64)], c: f64| {
            if !derivatives {
                return;
            }
            for (a, va) in nu {
                let Some(a) = slot(*a) else { continue };
                w.grad[a] += va * c;
                w.scale[a] += va.abs() * c;
                for (b, vb) in nu {
                    if let Some(b) = slot(*b) {
                        w.hess[a * m + b] += va * vb * c;
                    }
                }
            }
        };
        for i in &w.species {
            let s = &p.species[*i];
            let e = w.offset[*i] + s.nu.iter().map(|(j, v)| v * x[*j]).sum::<f64>();
            let c = e.min(300.0).exp();
            w.c[*i] = c;
            value += c;
            term(&s.nu, c);
        }
        w.gas.clear();
        for g in &p.gases {
            let ph = &p.phases[g.phase];
            let mut n = 0.0;
            if let Some(v) = g.closed {
                if ph.nu.iter().all(|(j, _)| w.on[*j]) {
                    n = (product(ph, x) - ph.ln_k + v - self.dilution)
                        .min(300.0)
                        .exp();
                    value += n;
                    term(&ph.nu, n);
                }
            }
            w.gas.push(n);
        }
        for j in &w.free {
            value -= self.totals[*j] * x[*j];
        }
        value
    }

    /// Minimiza con las fases de `set` en equilibrio; devuelve sus moles.
    fn newton(
        &mut self,
        x: &mut [f64],
        set: &[usize],
        limit: &dyn Fn(usize) -> f64,
        iterations: &mut usize,
    ) -> Result<Vec<f64>, Msg> {
        let p = self.p;
        let m = self.work.free.len();
        let q = set.len();
        let n = m + q;
        let mut b = vec![0.0; q * m];
        for (r, k) in set.iter().enumerate() {
            for (j, v) in &p.phases[*k].nu {
                if let Some(a) = self.work.free.iter().position(|f| f == j) {
                    b[r * m + a] = *v;
                }
            }
        }
        let gap = |x: &[f64]| -> Vec<f64> {
            set.iter()
                .map(|k| limit(*k) - product(&p.phases[*k], x))
                .collect()
        };
        let mut amounts = vec![0.0; q];
        let mut value = self.evaluate(x, true);
        let mut rest = gap(x);
        let mut polished = false;
        let mut trial = x.to_vec();
        for _ in 0..NEWTON {
            *iterations += 1;
            let w = &self.work;
            let d: Vec<f64> = (0..m)
                .map(|j| 1.0 / w.hess[j * m + j].max(1e-280).sqrt())
                .collect();
            // Cada restricción se escala con su fila.
            let e: Vec<f64> = (0..q)
                .map(|r| {
                    let s: f64 = (0..m)
                        .map(|j| (b[r * m + j] * d[j]).abs())
                        .fold(0.0, f64::max);
                    1.0 / s.max(1e-300)
                })
                .collect();
            let a = |r: usize, c: usize, ridge: f64| match (r < m, c < m) {
                (true, true) => w.hess[r * m + c] * d[r] * d[c] + if r == c { ridge } else { 0.0 },
                (false, true) => b[(r - m) * m + c] * d[c] * e[r - m],
                (true, false) => b[(c - m) * m + r] * d[r] * e[c - m],
                _ => 0.0,
            };
            if !self.lu.factor(n, |r, c| a(r, c, 0.0), 1e-15)
                && !self.lu.factor(n, |r, c| a(r, c, 1e-10), 1e-18)
            {
                return Err(self.failure());
            }
            // Se resuelve el incremento de las cantidades, no su valor: así el
            // redondeo disminuye al converger.
            let mut step: Vec<f64> = (0..m)
                .map(|j| {
                    let solid: f64 = (0..q).map(|r| b[r * m + j] * amounts[r]).sum();
                    -(w.grad[j] + solid) * d[j]
                })
                .collect();
            step.extend((0..q).map(|r| rest[r] * e[r]));
            self.lu.solve(&mut step);
            if step.iter().any(|v| !v.is_finite()) {
                return Err(self.failure());
            }
            for j in 0..m {
                step[j] *= d[j];
            }
            for r in 0..q {
                amounts[r] += step[m + r] * e[r];
            }
            let big = step[..m].iter().fold(0.0f64, |a, s| a.max(s.abs()));
            // Residuo de los balances con los moles de fase actuales.
            let small = (0..m).all(|j| {
                let solid: f64 = (0..q).map(|r| b[r * m + j] * amounts[r]).sum();
                let size: f64 = (0..q).map(|r| (b[r * m + j] * amounts[r]).abs()).sum();
                (w.grad[j] + solid).abs() <= TOL * (w.scale[j] + size)
            }) && rest.iter().all(|r| r.abs() < 1e-11);
            if small && (polished || big < 1e-12) {
                return Ok(amounts);
            }
            // Un paso más cuando ya cumple: Newton duplica las cifras exactas.
            polished = small;
            let mut t = (8.0 / big).min(1.0);
            // Función de mérito con penalización exacta de las restricciones.
            let mu = 2.0 * amounts.iter().fold(0.0f64, |a, s| a.max(s.abs())) + 1e-30;
            let penalty = |g: &[f64]| mu * g.iter().map(|x| x.abs()).sum::<f64>();
            let slope: f64 = (0..m).map(|j| w.grad[j] * step[j]).sum::<f64>() - penalty(&rest);
            let merit = value + penalty(&rest);
            let noise = 1e-13 * (merit.abs() + self.totals.iter().map(|t| t.abs()).sum::<f64>());
            let mut done = false;
            for _ in 0..60 {
                trial.copy_from_slice(x);
                for (a, j) in self.work.free.iter().enumerate() {
                    trial[*j] += t * step[a];
                }
                let v = self.evaluate(&trial, true);
                let g = gap(&trial);
                if v.is_finite() && v + penalty(&g) <= merit + 1e-4 * t * slope.min(0.0) + noise {
                    value = v;
                    rest = g;
                    done = true;
                    break;
                }
                t *= 0.4;
            }
            if !done {
                return Err(self.failure());
            }
            x.copy_from_slice(&trial);
        }
        Err(self.failure())
    }

    fn failure(&self) -> Msg {
        no_solution(
            "El equilibrio no converge. Revisa que las cantidades sean razonables y que no haya actividades impuestas incompatibles con los sólidos o los gases.",
            "The equilibrium does not converge. Check that the amounts are reasonable and that no imposed activity conflicts with the solids or gases.",
        )
    }

    /// Reúne el resultado y mide los errores de balance por separado.
    fn finish(
        &mut self,
        x: &[f64],
        solids: Vec<(usize, f64)>,
        ionic: f64,
        water: f64,
        iterations: usize,
    ) -> Result<State, Msg> {
        let p = self.p;
        self.evaluate(x, false);
        let c = self.work.c.clone();
        let mut gases = self.work.gas.clone();
        // Lo que aporta cada gas abierto se deduce de un balance.
        let n = p.components.len();
        let mut have = vec![0.0; n];
        let mut size = vec![0.0; n];
        let mut add = |nu: &[(usize, f64)], q: f64| {
            for (j, v) in nu {
                have[*j] += v * q;
                size[*j] += (v * q).abs();
            }
        };
        for (s, c) in p.species.iter().zip(&c) {
            add(&s.nu, *c);
        }
        for (k, q) in &solids {
            add(&p.phases[*k].nu, *q);
        }
        for (g, q) in p.gases.iter().zip(&gases) {
            add(&p.phases[g.phase].nu, *q);
        }
        let open: Vec<usize> = (0..p.gases.len())
            .filter(|i| p.gases[*i].closed.is_none())
            .collect();
        if !open.is_empty() {
            // Mínimos cuadrados sobre los balances que tocan los gases abiertos.
            let row = |g: usize, j: usize| {
                let nu = &p.phases[p.gases[open[g]].phase].nu;
                nu.iter().find(|x| x.0 == j).map_or(0.0, |x| x.1)
                    / (size[j] + self.totals[j].abs()).max(1e-300)
            };
            let free = &self.work.free;
            let mut lu = Lu::default();
            let ok = lu.factor(
                open.len(),
                |a, b| free.iter().map(|j| row(a, *j) * row(b, *j)).sum(),
                1e-13,
            );
            if ok {
                let mut v: Vec<f64> = (0..open.len())
                    .map(|a| {
                        free.iter()
                            .map(|j| {
                                row(a, *j) * (have[*j] - self.totals[*j])
                                    / (size[*j] + self.totals[*j].abs()).max(1e-300)
                            })
                            .sum()
                    })
                    .collect();
                lu.solve(&mut v);
                for (i, g) in open.iter().enumerate() {
                    gases[*g] = v[i];
                    for (j, k) in &p.phases[p.gases[*g].phase].nu {
                        have[*j] -= k * v[i];
                        size[*j] += (k * v[i]).abs();
                    }
                }
            }
        }
        let mut mass_error = 0.0f64;
        for j in &self.work.free {
            let e =
                (have[*j] - self.totals[*j]).abs() / (size[*j] + self.totals[*j].abs()).max(1e-300);
            mass_error = mass_error.max(e);
        }
        let (mut q, mut total) = (0.0, 0.0);
        for (s, c) in p.species.iter().zip(&c) {
            q += s.charge * c;
            total += s.charge.abs() * c;
        }
        let charge_error = q.abs() / total.max(1e-300);
        let lw = water.ln();
        let saturation = p
            .phases
            .iter()
            .enumerate()
            .map(|(k, ph)| {
                if self.work.phases.contains(&k) {
                    (product(ph, x) + ph.water * lw - ph.ln_k) / LN10
                } else {
                    f64::NEG_INFINITY
                }
            })
            .collect();
        let state = State {
            log_gamma: p
                .species
                .iter()
                .map(|s| p.activity.log_gamma(p.debye, s.charge, ionic))
                .collect(),
            x: x.to_vec(),
            c,
            ionic,
            water,
            solids,
            gases,
            saturation,
            mass_error,
            charge_error,
            charge: q,
            iterations,
        };
        let neutral = p.balance && self.fixed.iter().all(Option::is_none);
        if !(mass_error < 1e-10) || (neutral && !(charge_error < 1e-10)) {
            return Err(Msg::new(
                "balance",
                "El resultado no cumple los balances de masa o de carga, así que no se muestra.",
                "The result does not satisfy the mass or charge balances, so it is not shown.",
            ));
        }
        Ok(state)
    }
}

fn no_ionic(r: &Result<State, Msg>) -> bool {
    matches!(r, Err(e) if e.code == "ionic_strength")
}

/// ln del producto de actividades de una fase, sin el agua.
fn product(p: &Phase, x: &[f64]) -> f64 {
    p.nu.iter().map(|(j, v)| v * x[*j]).sum()
}
