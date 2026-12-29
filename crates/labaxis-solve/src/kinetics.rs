//! Cinética en un reactor discontinuo de volumen constante.
//!
//! Una reacción por línea: `A + 2 B -> C ; k1` o `A <-> B ; k1, k2`. Tras la
//! constante se pueden dar órdenes propios: `A + B -> C ; k1 ; A^1 B^0.5`.

use crate::{
    activity::R,
    diagram::{cancelled, Cancel},
    report::Checked,
    system::Input,
};
use labaxis_chem::{num, Msg};
use labaxis_numeric::{
    flow::{self, Method, Settings},
    radau::End,
};
use serde::{Deserialize, Serialize};

/// Constante de Boltzmann entre la de Planck, en 1/(s·K); exacta en el SI.
pub const KB_OVER_H: f64 = 1.380_649e-23 / 6.626_070_15e-34;

/// Cómo se obtiene una constante de velocidad.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Law {
    /// Valor fijo, en unidades de mol/L y segundos.
    Value(f64),
    /// k = A·exp(−Ea/RT), con Ea en kJ/mol.
    Arrhenius { a: f64, ea: f64 },
    /// k = (kB·T/h)·exp(ΔS‡/R)·exp(−ΔH‡/RT), con ΔH‡ en kJ/mol y ΔS‡ en
    /// J/(mol·K).
    Eyring { dh: f64, ds: f64 },
}

impl Law {
    pub fn at(&self, celsius: f64) -> f64 {
        let t = celsius + 273.15;
        match *self {
            Law::Value(k) => k,
            Law::Arrhenius { a, ea } => a * (-1000.0 * ea / (R * t)).exp(),
            Law::Eyring { dh, ds } => KB_OVER_H * t * (ds / R - 1000.0 * dh / (R * t)).exp(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rate {
    pub name: String,
    pub law: Law,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kinetics {
    /// Reacciones en texto, una por línea.
    pub reactions: String,
    pub rates: Vec<Rate>,
    /// Concentraciones iniciales en mol/L.
    pub initial: Vec<Input>,
    pub celsius: f64,
    /// Tiempo final en segundos.
    pub end: f64,
    /// Puntos repartidos en escala logarítmica.
    pub log_time: bool,
    pub points: usize,
}

impl Default for Kinetics {
    fn default() -> Kinetics {
        Kinetics {
            reactions: String::new(),
            rates: Vec::new(),
            initial: Vec::new(),
            celsius: 25.0,
            end: 100.0,
            log_time: false,
            points: 300,
        }
    }
}

/// Sentido de una reacción ya leído.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Path {
    /// Línea del texto de la que procede.
    pub line: usize,
    pub constant: String,
    /// Orden respecto a cada especie.
    pub orders: Vec<(usize, f64)>,
    /// Cambio neto de cada especie por mol de reacción.
    pub change: Vec<(usize, f64)>,
    /// Reacción escrita.
    pub text: String,
}

/// Mecanismo leído del texto.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Mechanism {
    pub species: Vec<String>,
    pub constants: Vec<String>,
    pub paths: Vec<Path>,
}

fn line_error(n: usize, es: &str, en: &str) -> Msg {
    Msg::new(
        "reaction",
        format!("Línea {}: {es}", n + 1),
        format!("Line {}: {en}", n + 1),
    )
}

type Side = Vec<(String, f64)>;

fn side(text: &str, n: usize) -> Result<Side, Msg> {
    let mut out = Side::new();
    let t = text.trim();
    if t.is_empty() || t == "0" || t == "∅" {
        return Ok(out);
    }
    // El signo + separa si lleva espacios; así `Fe+2 + A` se lee bien.
    let parts: Vec<&str> = if t.contains(" + ") {
        t.split(" + ").collect()
    } else if t.contains('+') && !t.contains(|c: char| c.is_whitespace()) && !t.ends_with('+') {
        // `A+B` sin espacios: solo si lo que sigue a cada + es un nombre.
        let ok = t
            .split('+')
            .all(|p| p.trim_start().starts_with(char::is_alphabetic));
        if ok {
            t.split('+').collect()
        } else {
            vec![t]
        }
    } else {
        vec![t]
    };
    for p in parts {
        let p = p.trim();
        let digits = p.len()
            - p.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.')
                .len();
        let (coeff, name) = if digits == 0 {
            (1.0, p)
        } else {
            (p[..digits].parse().unwrap_or(f64::NAN), p[digits..].trim())
        };
        // Un + seguido de letra une dos nombres, como en `B+C`.
        let mut c = name.chars().peekable();
        let mut joined = false;
        while let Some(x) = c.next() {
            joined |= x == '+' && c.peek().is_some_and(|x| x.is_alphabetic());
        }
        let good =
            name.starts_with(char::is_alphabetic) && !name.contains(char::is_whitespace) && !joined;
        if !good || !(coeff > 0.0) {
            return Err(line_error(
                n,
                &format!("no se entiende «{p}». Escribe por ejemplo A + 2 B -> C ; k1."),
                &format!("cannot read \"{p}\". Write for example A + 2 B -> C ; k1."),
            ));
        }
        match out.iter_mut().find(|x| x.0 == name) {
            Some(x) => x.1 += coeff,
            None => out.push((name.to_owned(), coeff)),
        }
    }
    Ok(out)
}

impl Mechanism {
    pub fn parse(text: &str) -> Result<Mechanism, Msg> {
        let mut m = Mechanism::default();
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let mut parts = line.split(';').map(str::trim);
            let eq = parts.next().unwrap_or("");
            let arrows = [
                ("<->", true),
                ("<=>", true),
                ("⇌", true),
                ("->", false),
                ("→", false),
            ];
            let found = arrows
                .iter()
                .find_map(|(a, r)| Some((eq.split_once(a)?, *r)));
            let Some(((left, right), reversible)) = found else {
                return Err(line_error(
                    n,
                    "falta la flecha: usa -> o <->.",
                    "the arrow is missing: use -> or <->.",
                ));
            };
            let (left, right) = (side(left, n)?, side(right, n)?);
            if left.is_empty() && right.is_empty() {
                return Err(line_error(
                    n,
                    "la reacción está vacía.",
                    "the reaction is empty.",
                ));
            }
            let names: Vec<&str> = parts
                .next()
                .unwrap_or("")
                .split(',')
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .collect();
            let want = if reversible { 2 } else { 1 };
            let valid = |k: &&str| {
                k.starts_with(|c: char| c.is_alphabetic())
                    && k.chars().all(|c| c.is_alphanumeric() || c == '_')
            };
            if names.len() != want || !names.iter().all(valid) {
                return Err(if reversible {
                    line_error(
                        n,
                        "una reacción reversible necesita dos constantes, como ; k1, k2.",
                        "a reversible reaction needs two constants, such as ; k1, k2.",
                    )
                } else {
                    line_error(
                        n,
                        "falta el nombre de la constante, como ; k1.",
                        "the name of the constant is missing, such as ; k1.",
                    )
                });
            }
            let orders = match parts.next().filter(|t| !t.is_empty()) {
                Some(t) if !reversible => Some(read_orders(t, n)?),
                Some(_) => {
                    return Err(line_error(
                        n,
                        "los órdenes propios solo se admiten en reacciones de un sentido. Escribe la inversa en otra línea.",
                        "custom orders are only allowed in one-way reactions. Write the reverse on another line.",
                    ))
                }
                None => None,
            };
            let mut index = |s: &str| match m.species.iter().position(|x| x == s) {
                Some(i) => i,
                None => {
                    m.species.push(s.to_owned());
                    m.species.len() - 1
                }
            };
            let a: Vec<(usize, f64)> = left.iter().map(|(s, k)| (index(s), *k)).collect();
            let b: Vec<(usize, f64)> = right.iter().map(|(s, k)| (index(s), *k)).collect();
            let own = orders.map(|o| o.iter().map(|(s, k)| (index(s), *k)).collect::<Vec<_>>());
            let mut change = b.clone();
            for (i, k) in &a {
                match change.iter_mut().find(|x| x.0 == *i) {
                    Some(x) => x.1 -= k,
                    None => change.push((*i, -k)),
                }
            }
            change.retain(|x| x.1 != 0.0);
            for k in &names {
                if !m.constants.iter().any(|x| x == k) {
                    m.constants.push((*k).to_owned());
                }
            }
            if reversible {
                m.paths.push(Path {
                    line: n,
                    constant: names[1].into(),
                    orders: b,
                    change: change.iter().map(|(i, k)| (*i, -k)).collect(),
                    text: eq.into(),
                });
            }
            let at = m.paths.len() - usize::from(reversible);
            m.paths.insert(
                at,
                Path {
                    line: n,
                    constant: names[0].into(),
                    orders: own.unwrap_or(a),
                    change,
                    text: eq.into(),
                },
            );
        }
        if m.paths.is_empty() {
            return Err(Msg::new(
                "reaction",
                "Escribe al menos una reacción, por ejemplo A -> B ; k1.",
                "Write at least one reaction, for example A -> B ; k1.",
            ));
        }
        Ok(m)
    }

    /// Unidades de una constante, en M y s.
    pub fn unit(&self, constant: &str) -> String {
        let p = self.paths.iter().find(|p| p.constant == constant);
        let n: f64 = p.map_or(1.0, |p| p.orders.iter().map(|x| x.1).sum());
        let e = 1.0 - n;
        if e.abs() < 1e-9 {
            "s⁻¹".into()
        } else if (e - 1.0).abs() < 1e-9 {
            "M s⁻¹".into()
        } else {
            let sup: String = num::exact((e * 1e4).round() / 1e4)
                .chars()
                .map(|c| match c {
                    '-' | '−' => '⁻',
                    '1' => '¹',
                    '2' => '²',
                    '3' => '³',
                    '.' | ',' => '·',
                    d => char::from_u32(0x2070 + d as u32 - '0' as u32).unwrap_or(d),
                })
                .collect();
            format!("M{sup} s⁻¹")
        }
    }

    /// Combinaciones lineales de especies que no cambian con el tiempo.
    pub fn conserved(&self) -> Vec<Vec<f64>> {
        let n = self.species.len();
        // Núcleo por la izquierda de la matriz estequiométrica.
        let mut rows: Vec<Vec<f64>> = self
            .paths
            .iter()
            .map(|p| {
                let mut r = vec![0.0; n];
                for (i, k) in &p.change {
                    r[*i] += k;
                }
                r
            })
            .collect();
        let mut pivots = Vec::new();
        let mut at = 0;
        for c in (0..n).rev() {
            let best =
                (at..rows.len()).max_by(|a, b| rows[*a][c].abs().total_cmp(&rows[*b][c].abs()));
            let Some(b) = best.filter(|b| rows[*b][c].abs() > 1e-9) else {
                continue;
            };
            rows.swap(at, b);
            let d = rows[at][c];
            rows[at].iter_mut().for_each(|x| *x /= d);
            let pivot = rows[at].clone();
            for (k, r) in rows.iter_mut().enumerate() {
                if k != at {
                    let f = r[c];
                    r.iter_mut().zip(&pivot).for_each(|(x, p)| *x -= f * p);
                }
            }
            pivots.push(c);
            at += 1;
        }
        (0..n)
            .filter(|c| !pivots.contains(c))
            .map(|c| {
                let mut v = vec![0.0; n];
                v[c] = 1.0;
                for (r, p) in rows.iter().zip(&pivots) {
                    v[*p] = -r[c];
                }
                v
            })
            .collect()
    }
}

/// `A^1 B^0.5` o `A:1 B:0.5`; sin exponente es orden uno.
fn read_orders(text: &str, n: usize) -> Result<Side, Msg> {
    text.split([' ', ','])
        .filter(|t| !t.is_empty())
        .map(|t| {
            let (s, k) = t.split_once(['^', ':']).unwrap_or((t, "1"));
            let s = s.trim_matches(['[', ']']);
            match k.parse::<f64>() {
                Ok(k) if (-3.0..=5.0).contains(&k) && s.starts_with(char::is_alphabetic) => {
                    Ok((s.to_owned(), k))
                }
                _ => Err(line_error(
                    n,
                    &format!("no se entiende el orden «{t}». Escribe por ejemplo A^1 B^0.5."),
                    &format!("cannot read the order \"{t}\". Write for example A^1 B^0.5."),
                )),
            }
        })
        .collect()
}

/// Mecanismo con sus constantes, listo para integrar.
pub struct Model {
    pub m: Mechanism,
    pub k: Vec<f64>,
}

impl Model {
    /// Velocidad de cada camino.
    fn rate(&self, p: usize, y: &[f64]) -> f64 {
        let q = &self.m.paths[p];
        q.orders
            .iter()
            .fold(self.k[p], |r, (i, n)| r * power(y[*i], *n))
    }
}

/// c^n con las concentraciones negativas de redondeo tomadas como cero.
fn power(c: f64, n: f64) -> f64 {
    if n == 1.0 {
        c
    } else if n == 2.0 {
        c * c.abs()
    } else if n == 0.0 {
        1.0
    } else {
        c.max(0.0).powf(n)
    }
}

fn slope(c: f64, n: f64) -> f64 {
    if n == 1.0 {
        1.0
    } else if n == 2.0 {
        2.0 * c.abs()
    } else if n == 0.0 {
        0.0
    } else {
        n * c.max(1e-30).powf(n - 1.0)
    }
}

impl flow::System for Model {
    fn rhs(&self, _: f64, y: &[f64], out: &mut [f64]) {
        out.fill(0.0);
        for (p, path) in self.m.paths.iter().enumerate() {
            let r = self.rate(p, y);
            for (i, k) in &path.change {
                out[*i] += k * r;
            }
        }
    }

    fn jacobian(&self, _: f64, y: &[f64], out: &mut [f64]) {
        let n = y.len();
        out.fill(0.0);
        for (p, path) in self.m.paths.iter().enumerate() {
            for (a, (j, nj)) in path.orders.iter().enumerate() {
                let mut d = self.k[p] * slope(y[*j], *nj);
                for (b, (i, ni)) in path.orders.iter().enumerate() {
                    if a != b {
                        d *= power(y[*i], *ni);
                    }
                }
                for (i, k) in &path.change {
                    out[i * n + j] += k * d;
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Course {
    pub t: Vec<f64>,
    pub species: Vec<String>,
    /// Concentraciones en mol/L, una curva por especie.
    pub c: Vec<Vec<f64>>,
    /// Nombre, valor a la temperatura elegida y unidades.
    pub constants: Vec<(String, f64, String)>,
    /// Leyes de conservación, como `[A] + [B] + [C]`, y su valor.
    pub conserved: Vec<(String, f64)>,
    /// Mayor desviación relativa de las leyes de conservación.
    pub drift: f64,
    /// Mayor diferencia, relativa a la concentración máxima, con otro cálculo
    /// de tolerancias distintas.
    pub check: f64,
    pub implicit: bool,
    pub steps: usize,
}

/// Lee el mecanismo y evalúa las constantes.
pub fn model(k: &Kinetics) -> Result<Model, Msg> {
    let m = Mechanism::parse(&k.reactions)?;
    if !(-273.0..=1000.0).contains(&k.celsius) {
        return Err(Msg::new(
            "temperature",
            "La temperatura no es válida.",
            "The temperature is not valid.",
        ));
    }
    let mut values = Vec::new();
    for p in &m.paths {
        let r = k.rates.iter().find(|r| r.name == p.constant);
        let v = r.map(|r| r.law.at(k.celsius));
        let v = v.filter(|v| *v >= 0.0 && v.is_finite()).ok_or_else(|| {
            Msg::new(
                "rate",
                format!("Da un valor positivo a la constante {}.", p.constant),
                format!("Give a positive value to the constant {}.", p.constant),
            )
        })?;
        values.push(v);
    }
    Ok(Model { m, k: values })
}

pub fn initial(k: &Kinetics, m: &Mechanism) -> Result<Vec<f64>, Msg> {
    let mut y = vec![0.0; m.species.len()];
    for i in &k.initial {
        if !(i.total >= 0.0 && i.total.is_finite()) {
            return Err(Msg::new(
                "initial",
                format!(
                    "La concentración inicial de {} no puede ser negativa.",
                    i.name
                ),
                format!(
                    "The initial concentration of {} cannot be negative.",
                    i.name
                ),
            ));
        }
        if let Some(j) = m.species.iter().position(|s| *s == i.name) {
            y[j] = i.total;
        }
    }
    if y.iter().all(|v| *v == 0.0) && m.paths.iter().all(|p| p.orders.iter().any(|o| o.1 > 0.0)) {
        return Err(Msg::new(
            "initial",
            "Todas las concentraciones iniciales son cero: da valor al menos a un reactivo.",
            "All initial concentrations are zero: give a value to at least one reactant.",
        ));
    }
    Ok(y)
}

/// Agotamiento de una especie que se consume con orden menor que uno.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exhausted {
    pub t: f64,
    pub species: usize,
    /// Otra reacción la sigue produciendo: la ley de velocidad ya no dice
    /// cuánto se consume y el cálculo termina ahí.
    pub stops: bool,
}

/// Resultado de una integración: valores en los tiempos pedidos.
pub struct Samples {
    /// Una fila por tiempo alcanzado.
    pub rows: Vec<Vec<f64>>,
    pub steps: usize,
    pub implicit: bool,
    pub exhausted: Vec<Exhausted>,
}

impl Model {
    /// Camino que consume `i` a una velocidad que no se anula con ella.
    fn drains(&self, p: usize, i: usize) -> bool {
        let q = &self.m.paths[p];
        let order = q.orders.iter().find(|o| o.0 == i).map_or(0.0, |o| o.1);
        self.k[p] > 0.0 && order < 1.0 && q.change.iter().any(|c| c.0 == i && c.1 < 0.0)
    }

    fn makes(&self, p: usize, i: usize) -> bool {
        self.k[p] > 0.0 && self.m.paths[p].change.iter().any(|c| c.0 == i && c.1 > 0.0)
    }

    /// Variación neta de `i` cuando ya no queda nada de ella.
    fn net_without(&self, i: usize, y: &[f64]) -> f64 {
        let mut y = y.to_vec();
        y[i] = 0.0;
        let all = self.m.paths.iter().enumerate();
        all.map(|(p, q)| {
            let k = q.change.iter().find(|c| c.0 == i).map_or(0.0, |c| c.1);
            if k == 0.0 {
                0.0
            } else {
                k * self.rate(p, &y)
            }
        })
        .sum()
    }
}

/// Integra y muestrea. Una especie que se consume con orden menor que uno puede
/// agotarse en un instante finito: desde ahí su consumo se detiene.
pub fn integrate(
    m: &Model,
    y0: &[f64],
    times: &[f64],
    rtol: f64,
    cancel: Cancel,
) -> Result<Samples, Msg> {
    let top = y0.iter().fold(0.0f64, |a, b| a.max(*b)).max(1e-30);
    let set = Settings {
        method: Method::Auto,
        rtol,
        atol: rtol * 1e-4 * top,
        ..Default::default()
    };
    let mut start = times.first().copied().unwrap_or(0.0).min(0.0);
    let mut out = Samples {
        rows: Vec::with_capacity(times.len()),
        steps: 0,
        implicit: false,
        exhausted: Vec::new(),
    };
    while out.rows.len() < times.len() && times[out.rows.len()] <= start {
        out.rows.push(y0.to_vec());
    }
    let Some(end) = times.last().copied().filter(|e| *e > start) else {
        return Ok(out);
    };
    let mut model = Model {
        m: m.m.clone(),
        k: m.k.clone(),
    };
    let mut from = y0.to_vec();
    let mut v = vec![0.0; y0.len()];
    // Cada vuelta termina en el final o con una especie menos que consumir.
    loop {
        let now = &model;
        let risky: Vec<usize> = (0..y0.len())
            .filter(|i| (0..now.k.len()).any(|p| now.drains(p, *i)))
            .collect();
        let rows = &mut out.rows;
        let mut empty: Option<(f64, usize)> = None;
        let mut state = Vec::new();
        let r = flow::integrate(now, start, &from, end, &set, &|| cancel(), &mut |s| {
            for i in &risky {
                if s.y1[*i] >= 0.0 {
                    continue;
                }
                // Instante del cero, por bisección en la salida densa.
                let (mut a, mut b) = (s.t0, s.t1);
                for _ in 0..60 {
                    let c = 0.5 * (a + b);
                    s.at(c, &mut v);
                    if v[*i] < 0.0 {
                        b = c;
                    } else {
                        a = c;
                    }
                }
                s.at(a, &mut v);
                // Si se sigue formando más deprisa de lo que se gasta, es un
                // redondeo del integrador y no un agotamiento.
                if now.net_without(*i, &v) <= 0.0 && empty.is_none_or(|e| a < e.0) {
                    empty = Some((a, *i));
                    state.clone_from(&v);
                }
            }
            let limit = empty.map_or(s.t1, |e| e.0);
            while rows.len() < times.len() && times[rows.len()] <= limit {
                if times[rows.len()] == s.t1 {
                    rows.push(s.y1.to_vec());
                } else {
                    s.at(times[rows.len()], &mut v);
                    rows.push(v.clone());
                }
            }
            empty.is_none()
        });
        out.steps += r.steps;
        out.implicit |= r.switched.is_some();
        let stop = |es: &str, en: &str| {
            let t = num::sig(r.t, 3);
            Err(Msg::new(
                "integration",
                format!("El cálculo se detuvo en t = {t} s: {es}"),
                format!("The calculation stopped at t = {t} s: {en}"),
            ))
        };
        match r.end {
            End::Done => {}
            End::Asked if empty.is_some() => {}
            End::Cancelled | End::Asked => return Err(cancelled()),
            End::TooManySteps => {
                return stop(
                    "hacen falta demasiados pasos. Reduce el tiempo final o revisa las constantes.",
                    "too many steps are needed. Reduce the end time or check the constants.",
                )
            }
            End::MinStep | End::Undefined => {
                return stop(
                    "las concentraciones crecen sin límite o la ley de velocidad no está definida. Revisa los órdenes y las constantes.",
                    "concentrations grow without bound or the rate law is undefined. Check the orders and constants.",
                )
            }
        }
        let Some((t, i)) = empty else {
            return Ok(out);
        };
        let stops = (0..model.k.len()).any(|p| model.makes(p, i));
        out.exhausted.push(Exhausted {
            t,
            species: i,
            stops,
        });
        if stops || out.rows.len() >= times.len() {
            return Ok(out);
        }
        for p in 0..model.k.len() {
            if model.drains(p, i) {
                model.k[p] = 0.0;
            }
        }
        state[i] = 0.0;
        from.clone_from(&state);
        start = t;
    }
}

fn times(k: &Kinetics) -> Result<Vec<f64>, Msg> {
    if !(k.end > 0.0 && k.end.is_finite()) {
        return Err(Msg::new(
            "time",
            "El tiempo final debe ser mayor que cero.",
            "The end time must be greater than zero.",
        ));
    }
    let n = k.points.clamp(20, 2000);
    Ok((0..=n)
        .map(|i| {
            let f = i as f64 / n as f64;
            if i == n {
                k.end
            } else if !k.log_time || i == 0 {
                k.end * f
            } else {
                // Seis décadas por debajo del final.
                k.end * 10f64.powf(-6.0 * (1.0 - f))
            }
        })
        .collect())
}

pub fn simulate(k: &Kinetics, cancel: Cancel) -> Checked<Course> {
    Checked::from_result(run(k, cancel))
}

fn run(k: &Kinetics, cancel: Cancel) -> Result<Checked<Course>, Msg> {
    let m = model(k)?;
    let y0 = initial(k, &m.m)?;
    let mut t = times(k)?;
    let a = integrate(&m, &y0, &t, 1e-9, cancel)?;
    // Segundo cálculo con otra tolerancia: si no coinciden, no hay resultado.
    let b = integrate(&m, &y0, &t, 1e-7, cancel)?;
    let rows = a.rows.len().min(b.rows.len());
    let top: Vec<f64> = (0..y0.len())
        .map(|i| a.rows.iter().map(|r| r[i].abs()).fold(1e-300, f64::max))
        .collect();
    let mut check = 0.0f64;
    for (x, y) in a.rows.iter().zip(&b.rows) {
        for i in 0..y0.len() {
            check = check.max((x[i] - y[i]).abs() / top[i]);
        }
    }
    if check > 1e-3 {
        return Err(Msg::new(
            "accuracy",
            "Dos cálculos con distinta tolerancia no coinciden. Ocurre en sistemas muy sensibles o cuando una especie queda miles de millones de veces por debajo de las demás.",
            "Two calculations with different tolerances disagree. This happens in very sensitive systems or when a species stays billions of times below the others.",
        ));
    }
    t.truncate(rows);
    let mut warnings = Vec::new();
    let mut notes = Vec::new();
    warnings.extend(a.exhausted.iter().map(|e| e.message(&m.m)));
    if let Some(w) = mixed_units(&m.m) {
        warnings.push(w);
    }
    for (i, s) in m.m.species.iter().enumerate() {
        let reacts = m.m.paths.iter().any(|p| p.change.iter().any(|c| c.0 == i));
        if !reacts && y0[i] == 0.0 {
            warnings.push(Msg::new(
                "order_species",
                format!("{s} solo aparece en los órdenes y su concentración es cero. Revisa cómo está escrita o dale un valor."),
                format!("{s} only appears in the orders and its concentration is zero. Check its spelling or give it a value."),
            ));
        }
    }
    // Conservación y concentraciones negativas.
    let laws = m.m.conserved();
    let total = |l: &[f64], y: &[f64]| l.iter().zip(y).map(|(a, b)| a * b).sum::<f64>();
    let mut drift = 0.0f64;
    for l in &laws {
        let start = total(l, &y0);
        // El total puede ser cero, como en [B] − [C]: se compara con lo que
        // llega a haber de cada especie.
        let size: f64 = l
            .iter()
            .zip(&top)
            .map(|(a, b)| (a * b).abs())
            .sum::<f64>()
            .max(1e-300);
        for r in &a.rows {
            drift = drift.max((total(l, r) - start).abs() / size);
        }
    }
    if drift > 1e-8 {
        return Err(Msg::new(
            "conservation",
            "El cálculo no conserva la materia con la precisión exigida.",
            "The calculation does not conserve matter to the required precision.",
        ));
    }
    let all = y0.iter().fold(0.0f64, |a, b| a.max(*b)).max(1e-300);
    let negative = a.rows.iter().flatten().fold(0.0f64, |a, b| a.min(*b));
    if negative < -1e-6 * all {
        return Err(Msg::new(
            "negative",
            "Alguna concentración se hace negativa: revisa los órdenes de reacción.",
            "Some concentration becomes negative: check the reaction orders.",
        ));
    }
    if a.implicit {
        notes.push(Msg::new(
            "stiff",
            "El sistema es rígido: conviven reacciones muy rápidas y muy lentas. Se ha usado el método implícito Radau IIA.",
            "The system is stiff: very fast and very slow reactions coexist. The implicit Radau IIA method was used.",
        ));
    }
    for i in &k.initial {
        if !m.m.species.contains(&i.name) && i.total > 0.0 {
            notes.push(Msg::new(
                "unused",
                format!(
                    "{} tiene concentración inicial pero no aparece en ninguna reacción.",
                    i.name
                ),
                format!(
                    "{} has an initial concentration but appears in no reaction.",
                    i.name
                ),
            ));
        }
    }
    let c = (0..y0.len())
        .map(|i| a.rows[..rows].iter().map(|r| r[i].max(0.0)).collect())
        .collect();
    let mut constants: Vec<(String, f64, String)> = Vec::new();
    for (p, v) in m.m.paths.iter().zip(&m.k) {
        if !constants.iter().any(|x| x.0 == p.constant) {
            constants.push((p.constant.clone(), *v, m.m.unit(&p.constant)));
        }
    }
    let conserved = laws
        .iter()
        .map(|l| (law_text(l, &m.m.species), total(l, &y0)))
        .collect();
    Ok(Checked::new(
        Course {
            t,
            species: m.m.species.clone(),
            c,
            constants,
            conserved,
            drift,
            check,
            implicit: a.implicit,
            steps: a.steps,
        },
        warnings,
        notes,
    ))
}

impl Exhausted {
    pub fn message(&self, m: &Mechanism) -> Msg {
        let (s, t) = (&m.species[self.species], num::sig(self.t, 4));
        if self.stops {
            Msg::new(
                "exhausted",
                format!("{s} se agota en t = {t} s mientras otra reacción la forma. Con un orden menor que uno la ley de velocidad deja de valer ahí y la curva se corta."),
                format!("{s} runs out at t = {t} s while another reaction forms it. With an order below one the rate law stops being valid there and the curve ends."),
            )
        } else {
            Msg::new(
                "exhausted",
                format!("{s} se agota en t = {t} s. Con un orden menor que uno la velocidad no se anula sola: desde ahí se toma como cero."),
                format!("{s} runs out at t = {t} s. With an order below one the rate does not vanish by itself: from there it is taken as zero."),
            )
        }
    }
}

/// Una constante usada con órdenes distintos no puede tener unidades únicas.
fn mixed_units(m: &Mechanism) -> Option<Msg> {
    let order = |p: &Path| p.orders.iter().map(|x| x.1).sum::<f64>();
    let bad = m.constants.iter().find(|k| {
        let mut all = m.paths.iter().filter(|p| p.constant == **k).map(order);
        let first = all.next();
        all.any(|n| first.is_some_and(|f| (f - n).abs() > 1e-9))
    })?;
    Some(Msg::new(
        "mixed_units",
        format!("{bad} se usa en reacciones de distinto orden: sus unidades no son las mismas en todas. Usa una constante para cada una."),
        format!("{bad} is used in reactions of different order: its units are not the same in all of them. Use one constant for each."),
    ))
}

fn law_text(l: &[f64], names: &[String]) -> String {
    let mut out = String::new();
    for (k, n) in l.iter().zip(names).filter(|x| x.0.abs() > 1e-9) {
        let sign = match (out.is_empty(), *k < 0.0) {
            (true, false) => "",
            (true, true) => "−",
            (false, false) => " + ",
            (false, true) => " − ",
        };
        let c = if (k.abs() - 1.0).abs() < 1e-9 {
            String::new()
        } else {
            format!("{} ", num::sig(k.abs(), 3))
        };
        out += &format!("{sign}{c}[{n}]");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Status;

    fn system(text: &str, rates: &[(&str, f64)], initial: &[(&str, f64)], end: f64) -> Kinetics {
        Kinetics {
            reactions: text.into(),
            rates: rates
                .iter()
                .map(|(n, k)| Rate {
                    name: (*n).into(),
                    law: Law::Value(*k),
                })
                .collect(),
            initial: initial
                .iter()
                .map(|(n, c)| Input {
                    name: (*n).into(),
                    total: *c,
                })
                .collect(),
            end,
            ..Default::default()
        }
    }

    #[test]
    fn consecutive_reactions_follow_bateman() {
        let (k1, k2) = (0.3, 0.1);
        let k = system(
            "A -> B ; k1\nB -> C ; k2",
            &[("k1", k1), ("k2", k2)],
            &[("A", 1.0)],
            40.0,
        );
        let r = simulate(&k, &|| false);
        assert_eq!(r.status, Status::Verified, "{:?}", r.warnings);
        let c = r.value.unwrap();
        for (i, t) in c.t.iter().enumerate() {
            let a = (-k1 * t).exp();
            let b = k1 / (k2 - k1) * ((-k1 * t).exp() - (-k2 * t).exp());
            assert!(
                (c.c[0][i] - a).abs() < 1e-8 && (c.c[1][i] - b).abs() < 1e-8,
                "{t}"
            );
            assert!((c.c[2][i] - (1.0 - a - b)).abs() < 1e-8);
        }
        assert_eq!(c.conserved, [("[A] + [B] + [C]".to_owned(), 1.0)]);
    }

    #[test]
    fn robertson_through_the_text() {
        let k = Kinetics {
            log_time: true,
            ..system(
                "A -> B ; k1\n2 B -> B + C ; k2\nB + C -> A + C ; k3",
                &[("k1", 0.04), ("k2", 3e7), ("k3", 1e4)],
                &[("A", 1.0)],
                1e11,
            )
        };
        let r = simulate(&k, &|| false);
        assert_eq!(r.status, Status::Verified, "{:?}", r.warnings);
        assert!(r.notes.iter().any(|n| n.code == "stiff"));
        let c = r.value.unwrap();
        let last = c.t.len() - 1;
        // Bari Test Set for IVP Solvers, problema ROBER.
        assert!(
            (c.c[0][last] / 2.083340149701255e-8 - 1.0).abs() < 1e-5,
            "{}",
            c.c[0][last]
        );
        assert!((c.c[1][last] / 8.333360770334713e-14 - 1.0).abs() < 1e-5);
    }

    fn case(text: &str, rates: &[(&str, f64)], y0: &[(&str, f64)], end: f64) -> Checked<Course> {
        simulate(&system(text, rates, y0, end), &|| false)
    }

    /// Una ley de conservación con total cero no es una deriva.
    #[test]
    fn conserved_totals_may_be_zero() {
        let r = case(
            "A -> B + C ; k1\nB -> D ; k2",
            &[("k1", 0.3), ("k2", 0.1)],
            &[("A", 1.0)],
            40.0,
        );
        assert_eq!(r.status, Status::Verified, "{:?}", r.warnings);
        assert!(r.value.unwrap().drift < 1e-12);
        let r = case(
            "0 -> A + B ; k0\nA -> C ; k1",
            &[("k0", 0.1), ("k1", 0.2)],
            &[],
            40.0,
        );
        assert_eq!(r.status, Status::Verified, "{:?}", r.warnings);
    }

    /// Tras agotarse A, lo que queda sigue reaccionando.
    #[test]
    fn exhausted_species_stop_reacting() {
        let r = case(
            "A -> B ; k0 ; A^0\nB -> C ; k1",
            &[("k0", 0.1), ("k1", 0.2)],
            &[("A", 1.0)],
            30.0,
        );
        assert_eq!(r.warnings[0].code, "exhausted");
        let c = r.value.unwrap();
        assert_eq!(*c.t.last().unwrap(), 30.0);
        let top = 0.5 * (1.0 - (-2.0f64).exp());
        for (i, t) in c.t.iter().enumerate() {
            let b = if *t < 10.0 {
                0.5 * (1.0 - (-0.2 * t).exp())
            } else {
                top * (-0.2 * (t - 10.0)).exp()
            };
            assert!((c.c[0][i] - (1.0 - 0.1 * t).max(0.0)).abs() < 1e-7, "{t}");
            assert!((c.c[1][i] - b).abs() < 1e-7, "{t}");
        }
        // Si otra reacción la forma, la ley de velocidad no basta.
        let r = case(
            "A -> B ; k0 ; A^0\nC -> A ; k1",
            &[("k0", 0.1), ("k1", 0.001)],
            &[("A", 1.0), ("C", 1.0)],
            30.0,
        );
        assert_eq!(r.warnings[0].code, "exhausted");
        assert!(*r.value.unwrap().t.last().unwrap() < 11.0);
    }

    /// Con producción continua, B se hace pequeña pero no se agota.
    #[test]
    fn small_is_not_exhausted() {
        for (k1, k2) in [(1.0, 100.0), (0.1, 10.0)] {
            let end = 5.0 / k1;
            let r = case(
                "A -> B ; k1\nB -> C ; k2 ; B^0.5",
                &[("k1", k1), ("k2", k2)],
                &[("A", 1.0)],
                end,
            );
            assert_eq!(r.status, Status::Verified, "{:?}", r.warnings);
            let c = r.value.unwrap();
            let want = (k1 * (-5.0f64).exp() / k2).powi(2);
            let b = *c.c[1].last().unwrap();
            assert!((b / want - 1.0).abs() < 0.1, "{b} {want}");
        }
    }

    #[test]
    fn suspicious_mechanisms_are_reported() {
        assert!(Mechanism::parse("A + B+C -> D ; k").is_err());
        let v = [("A", 1.0)];
        let r = case("A -> B ; k ; a^1", &[("k", 1.0)], &v, 1.0);
        assert_eq!(r.warnings[0].code, "order_species");
        let r = case("A -> B ; k\n2 A -> C ; k", &[("k", 1.0)], &v, 1.0);
        assert_eq!(r.warnings[0].code, "mixed_units");
    }

    #[test]
    fn reversible_and_custom_orders() {
        let k = system(
            "A <-> B ; kf, kr",
            &[("kf", 2.0), ("kr", 0.5)],
            &[("A", 1.0)],
            20.0,
        );
        let c = simulate(&k, &|| false).value.unwrap();
        assert!((c.c[1].last().unwrap() - 0.8).abs() < 1e-8);
        let m = Mechanism::parse("A + B -> C ; k ; A^1 B^0.5").unwrap();
        assert_eq!(m.paths[0].orders, [(0, 1.0), (1, 0.5)]);
        assert_eq!(m.unit("k"), "M⁻⁰·⁵ s⁻¹");
        assert_eq!(
            Mechanism::parse("Fe+2 + H2O2 -> Fe+3 ; k").unwrap().species[0],
            "Fe+2"
        );
        // Orden cero: al agotarse, el consumo se detiene.
        let k = system("A -> B ; k ; A^0", &[("k", 0.1)], &[("A", 1.0)], 20.0);
        let r = simulate(&k, &|| false);
        assert_eq!(r.warnings[0].code, "exhausted");
        let c = r.value.unwrap();
        assert_eq!(*c.t.last().unwrap(), 20.0);
        assert!((c.c[1].last().unwrap() - 1.0).abs() < 1e-9);
        assert!((c.c[0][30] - (1.0 - 0.1 * c.t[30])).abs() < 1e-9);
    }

    #[test]
    fn temperature_laws() {
        let a = Law::Arrhenius { a: 1e13, ea: 80.0 };
        let ratio = a.at(35.0) / a.at(25.0);
        let want = (80_000.0 / R * (1.0 / 298.15 - 1.0 / 308.15)).exp();
        assert!((ratio - want).abs() < 1e-9);
        let e = Law::Eyring { dh: 80.0, ds: 0.0 };
        let want = KB_OVER_H * 298.15 * (-80_000.0 / (R * 298.15)).exp();
        assert!((e.at(25.0) / want - 1.0).abs() < 1e-12);
    }

    #[test]
    fn explains_mistakes() {
        for (t, code) in [
            ("A + B", "reaction"),
            ("A -> B", "reaction"),
            ("A <-> B ; k", "reaction"),
            ("", "reaction"),
        ] {
            assert_eq!(Mechanism::parse(t).unwrap_err().code, code);
        }
        let k = system("A -> B ; k", &[], &[("A", 1.0)], 1.0);
        assert_eq!(simulate(&k, &|| false).warnings[0].code, "rate");
        let k = system("2 A -> 3 A ; k", &[("k", 1.0)], &[("A", 1.0)], 10.0);
        assert_eq!(simulate(&k, &|| false).status, Status::NoSolution);
    }
}
