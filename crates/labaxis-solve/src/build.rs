//! Convierte la descripción del usuario en el problema numérico: componentes,
//! especies, fases y las constantes que usan.

use crate::{
    activity::{debye_a, Activity, LN10, R},
    system::{Custom, Input, Pe, Ph, Solids, System},
};
use labaxis_chem::{balance::Equation, Msg};
use labaxis_data::{base, charge, reagent, Base, Kind, Reaction, Review};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Ficha de una constante usada en un cálculo.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Constant {
    pub name: String,
    pub kind: Kind,
    pub reaction: String,
    /// A 25 °C e I = 0, como está en la fuente.
    pub log_k: f64,
    /// A la temperatura del cálculo.
    pub log_k_t: f64,
    pub delta_h: Option<f64>,
    pub id: String,
    pub source: String,
    pub source_h: String,
    /// Fuerza iónica y temperatura de la medida original.
    pub ionic: Option<f64>,
    pub celsius: Option<f64>,
    pub database: String,
    pub review: Review,
    pub correction: String,
    /// Falta la entalpía para llevarla a la temperatura del cálculo.
    pub uncorrected: bool,
}

/// Actividad de una especie en función de las maestras: `a = 10^log_k · Π m^ν`.
/// En las fases, cuya actividad es 1, `log_k` es el opuesto del de disolución.
#[derive(Clone, Debug, Default)]
struct Expr {
    nu: BTreeMap<String, f64>,
    log_k: f64,
    refs: BTreeSet<usize>,
}

impl Expr {
    fn add(&mut self, o: &Expr, k: f64) {
        for (s, n) in &o.nu {
            *self.nu.entry(s.clone()).or_insert(0.0) += n * k;
        }
        self.nu.retain(|_, n| n.abs() > 1e-12);
        self.log_k += o.log_k * k;
        self.refs.extend(&o.refs);
    }

    /// Sustituye una especie por su expresión.
    fn replace(&mut self, s: &str, by: &Expr) {
        if let Some(k) = self.nu.remove(s) {
            self.add(by, k);
        }
    }

    fn one(s: &str) -> Expr {
        Expr {
            nu: BTreeMap::from([(s.to_owned(), 1.0)]),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug)]
pub struct Species {
    pub name: String,
    pub charge: f64,
    /// Índice de componente y coeficiente.
    pub nu: Vec<(usize, f64)>,
    pub water: f64,
    pub ln_k: f64,
    /// Constantes que intervienen, como índices de `Problem::constants`.
    pub refs: Vec<usize>,
}

/// Sólido o gas en equilibrio: producto de actividades al disolverse.
#[derive(Clone, Debug)]
pub struct Phase {
    pub name: String,
    pub formula: String,
    pub gas: bool,
    pub nu: Vec<(usize, f64)>,
    pub water: f64,
    pub ln_k: f64,
    pub refs: Vec<usize>,
    /// Puede precipitar en este sistema.
    pub allowed: bool,
}

/// Gas mantenido a presión constante o encerrado con la disolución.
#[derive(Clone, Copy, Debug)]
pub struct GasIn {
    pub phase: usize,
    pub ln_p: f64,
    /// ln(V/RT) en mol/bar por kg de agua, si es cerrado.
    pub closed: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Component {
    pub name: String,
    pub charge: f64,
}

/// Problema de equilibrio listo para resolver.
#[derive(Clone, Debug)]
pub struct Problem {
    pub components: Vec<Component>,
    pub species: Vec<Species>,
    pub phases: Vec<Phase>,
    pub gases: Vec<GasIn>,
    pub constants: Vec<Constant>,
    /// Total de cada componente; el de H+ no se usa si el pH va por carga.
    pub totals: Vec<f64>,
    /// ln de actividad impuesto.
    pub fixed: Vec<Option<f64>>,
    pub hydrogen: usize,
    pub electron: Option<usize>,
    /// El pH sale del balance de carga.
    pub balance: bool,
    pub activity: Activity,
    pub debye: f64,
    pub ionic: Option<f64>,
    pub celsius: f64,
    /// Fases de la base que no se pueden evaluar porque el pe no está definido.
    pub undefined: Vec<String>,
    /// Componentes nuevos de las reacciones propias sin concentración.
    pub loose: Vec<String>,
    /// Especies propias que no actúan porque su reacción necesita un pe.
    pub idle: Vec<String>,
    /// Carga neta de las sustancias tal como se han escrito, en eq/kg.
    pub ions: f64,
    /// Cómo se reparte cada entrada en componentes.
    pub parts: Vec<Vec<(usize, f64)>>,
}

fn err(code: &str, es: String, en: String) -> Msg {
    Msg::new(code, es, en)
}

fn own_error(name: &str, es: &str, en: &str) -> Msg {
    err(
        "custom",
        format!("Especie propia {name}: {es}"),
        format!("Custom species {name}: {en}"),
    )
}

/// Carga neta de una lista de sustancias; cero si todas son neutras o si los
/// iones se compensan.
pub fn written_charge(inputs: &[Input]) -> f64 {
    let b = base();
    let of = |n: &str| {
        let known = b.master(n).is_some() || b.species(n).is_some();
        match labaxis_chem::Formula::parse(n) {
            Ok(f) if !known => f.charge,
            _ => charge(n),
        }
    };
    let (mut q, mut size) = (0.0, 0.0);
    for i in inputs {
        let z = f64::from(of(i.name.trim())) * i.total;
        q += z;
        size += z.abs();
    }
    if q.abs() > 1e-3 * size {
        q
    } else {
        0.0
    }
}

/// log10 K a otra temperatura.
fn at_temperature(log_k: f64, dh: Option<f64>, analytic: Option<[f64; 5]>, celsius: f64) -> f64 {
    if celsius == 25.0 {
        return log_k;
    }
    let t = celsius + 273.15;
    match (analytic, dh) {
        (Some(a), _) => a[0] + a[1] * t + a[2] / t + a[3] * t.log10() + a[4] / (t * t),
        (None, Some(h)) => log_k + h * 1000.0 / (R * LN10) * (1.0 / 298.15 - 1.0 / t),
        (None, None) => log_k,
    }
}

/// log K y ΔH° de una ecuación cualquiera a 25 °C, combinando las constantes de
/// la base. `None` si alguna especie no está o no se puede llegar a los
/// productos sin un equilibrio redox. ΔH° falta si falta en alguna constante.
pub fn combine(eq: &Equation) -> Option<(f64, Option<f64>, Vec<Constant>)> {
    let s = System::default();
    let mut b = Builder {
        s: &s,
        b: base(),
        constants: Vec::new(),
        used: HashMap::new(),
        custom: Vec::new(),
        masters: Vec::new(),
        idle: Vec::new(),
    };
    let mut sum = Expr::default();
    let mut dh = Some(0.0);
    for (side, k) in [(&eq.right, 1.0), (&eq.left, -1.0)] {
        for t in side.iter() {
            let k = k * t.coeff;
            let name = t.name.as_str();
            let bare = ["(aq)", "(l)"]
                .iter()
                .find_map(|x| name.strip_suffix(x))
                .unwrap_or(name);
            let part = match b.formation(bare) {
                _ if bare == "e-" => Expr::one("e-"),
                Some(e) => e,
                None => {
                    let r = b.b.phase(name)?;
                    b.expr(r)
                }
            };
            for i in &part.refs {
                let c = &b.constants[*i];
                let sign = if matches!(c.kind, Kind::Solid | Kind::Gas) {
                    -1.0
                } else {
                    1.0
                };
                dh = dh.zip(c.delta_h).map(|(a, h)| a + sign * k * h);
            }
            sum.add(&part, k);
        }
    }
    sum.nu.retain(|_, v| v.abs() > 1e-9);
    // Lo que quede son estados de oxidación del mismo elemento: se unen con los
    // pares de la base.
    for _ in 0..20 {
        let found = sum.nu.keys().find_map(|n| {
            let r = b.b.species(n).filter(|r| r.kind == Kind::Couple)?;
            Some((n.clone(), r))
        });
        let Some((n, r)) = found else { break };
        let v = sum.nu.remove(&n)?;
        let part = b.expr(r);
        dh = dh.zip(r.delta_h).map(|(a, h)| a + v * h);
        sum.add(&part, v);
        sum.nu.retain(|_, v| v.abs() > 1e-9);
    }
    if !sum.nu.is_empty() {
        return None;
    }
    let used: Vec<Constant> = sum.refs.iter().map(|i| b.constants[*i].clone()).collect();
    Some((sum.log_k, dh, used))
}

/// Ficha de una constante de la base, llevada a una temperatura.
pub fn record(r: &Reaction, celsius: f64) -> Constant {
    let b = base();
    Constant {
        name: r.name.clone(),
        kind: r.kind,
        reaction: r.text.clone(),
        log_k: r.log_k,
        log_k_t: constant_at(r, celsius),
        delta_h: r.delta_h,
        id: r.id.clone(),
        source: b.source(&r.source_k),
        source_h: if r.source_h.is_empty() {
            String::new()
        } else {
            b.source(&r.source_h)
        },
        ionic: r.ionic,
        celsius: r.celsius,
        database: labaxis_data::BASE_NAME.into(),
        review: if r.correction.is_empty() {
            Review::Unreviewed
        } else {
            Review::Corrected
        },
        correction: r.correction.clone(),
        uncorrected: celsius != 25.0 && r.delta_h.is_none() && r.analytic.is_none(),
    }
}

/// log10 K de una reacción de la base a la temperatura dada.
pub fn constant_at(r: &Reaction, celsius: f64) -> f64 {
    at_temperature(r.log_k, r.delta_h, r.analytic, celsius)
}

struct Builder<'a> {
    s: &'a System,
    b: &'static Base,
    constants: Vec<Constant>,
    used: HashMap<String, usize>,
    /// Especies propias: nombre, reacción de formación y constante.
    custom: Vec<(String, Expr, bool)>,
    /// Componentes nuevos, que no son de la base.
    masters: Vec<String>,
    /// Especies propias cuya reacción lleva electrones, sin un pe definido.
    idle: Vec<String>,
}

impl Builder<'_> {
    fn constant(&mut self, r: &Reaction) -> usize {
        let key = format!("{:?} {}", r.kind, r.name);
        if let Some(i) = self.used.get(&key) {
            return *i;
        }
        self.constants.push(record(r, self.s.celsius));
        let i = self.constants.len() - 1;
        self.used.insert(key, i);
        self.shift(i);
        i
    }

    /// Aplica el valor que está probando un ajuste.
    fn shift(&mut self, i: usize) {
        let c = &mut self.constants[i];
        let phase = matches!(c.kind, Kind::Solid | Kind::Gas);
        let all = self.s.shifts.iter();
        let d: f64 = all
            .filter(|x| x.name == c.name && x.phase == phase)
            .map(|x| x.by)
            .sum();
        if d != 0.0 {
            c.correction = format!("log K tabulado: {}", labaxis_chem::num::sig(c.log_k, 6));
            c.source = "Ajuste a los datos experimentales".into();
            c.database = "ajuste".into();
            c.review = Review::User;
            c.log_k += d;
            c.log_k_t += d;
        }
    }

    fn expr(&mut self, r: &Reaction) -> Expr {
        let i = self.constant(r);
        Expr {
            nu: r.stoichiometry.iter().cloned().collect(),
            log_k: match r.kind {
                Kind::Solid | Kind::Gas => -self.constants[i].log_k_t,
                _ => self.constants[i].log_k_t,
            },
            refs: BTreeSet::from([i]),
        }
    }

    fn is_master(&self, s: &str) -> bool {
        s == "H2O" || self.b.master(s).is_some() || self.masters.iter().any(|m| m == s)
    }

    /// Nombre de la base para una especie escrita de otra forma.
    fn called<'n>(&self, n: &'n str) -> &'n str {
        let own = self.custom.iter().any(|c| c.0 == n && !c.2);
        if self.is_master(n) || self.b.species(n).is_some() || own {
            return n;
        }
        self.b.alias(n).unwrap_or(n)
    }

    /// Especie cualquiera en función de las maestras.
    fn formation(&mut self, s: &str) -> Option<Expr> {
        if self.is_master(s) {
            return Some(Expr::one(s));
        }
        if let Some(c) = self.custom.iter().find(|c| c.0 == s && !c.2) {
            return Some(c.1.clone());
        }
        let r = self.b.species(s).filter(|r| r.kind == Kind::Aqueous)?;
        Some(self.expr(r))
    }

    /// Término de la reacción que define una especie propia. Las especies
    /// maestras no se pueden redefinir: `NH3 + H+ = NH4+` da la constante de NH3.
    fn defined<'e>(&self, c: &Custom, eq: &'e Equation) -> Option<&'e str> {
        let master = |n: &str| {
            let n = self.called(n);
            n == "H2O" || n == "e-" || self.b.master(n).is_some()
        };
        let mut terms = eq.left.iter().chain(&eq.right);
        let written = c.name.trim();
        if c.solid || !master(written) {
            return terms.find(|t| t.name == written).map(|t| t.name.as_str());
        }
        let mut rest = terms.filter(|t| t.name != written && !master(&t.name));
        let only = rest.next().filter(|t| t.coeff == 1.0)?;
        rest.next().is_none().then_some(only.name.as_str())
    }

    /// Las especies propias, cada una después de las que usa.
    fn sorted(&self) -> Result<Vec<(Custom, Equation, String)>, Msg> {
        let mut left = Vec::new();
        for c in &self.s.custom {
            let eq = Equation::parse(&c.reaction).map_err(|m| own_error(&c.name, &m.es, &m.en))?;
            let name = self.defined(c, &eq).unwrap_or(c.name.trim()).to_owned();
            left.push((c.clone(), eq, name));
        }
        let mut out = Vec::new();
        while !left.is_empty() {
            let uses = |a: &(Custom, Equation, String), b: &(Custom, Equation, String)| {
                let mut terms = a.1.left.iter().chain(&a.1.right);
                !b.0.solid && b.2 != a.2 && terms.any(|t| self.called(&t.name) == self.called(&b.2))
            };
            let ready = (0..left.len()).find(|i| !left.iter().any(|b| uses(&left[*i], b)));
            let i = ready.ok_or_else(|| {
                own_error(
                    &left[0].2,
                    "depende de otra especie propia que a su vez depende de ella.",
                    "it depends on another custom species that in turn depends on it.",
                )
            })?;
            out.push(left.remove(i));
        }
        Ok(out)
    }

    fn read_custom(&mut self) -> Result<(), Msg> {
        for (c, eq, written) in self.sorted()? {
            let written = written.as_str();
            // Con el nombre de la base sustituye a la suya en vez de duplicarla.
            let name = if c.solid {
                written
            } else {
                self.called(written)
            };
            let here = |es: &str, en: &str| own_error(name, es, en);
            if c.source.trim().is_empty() {
                return Err(here(
                    "falta la fuente de la constante.",
                    "the source of the constant is missing.",
                ));
            }
            if !c.log_k.is_finite() {
                return Err(here("falta log K.", "log K is missing."));
            }
            if !c.solid && (name == "H2O" || self.b.master(name).is_some()) {
                return Err(here(
                    "es una especie básica de la base y no se puede redefinir. Escribe la reacción que forma otra especie a partir de ella.",
                    "it is a basic species of the database and cannot be redefined. Write the reaction that forms another species from it.",
                ));
            }
            if self.custom.iter().any(|x| x.0 == name && x.2 == c.solid)
                || self.idle.iter().any(|x| x == name)
            {
                return Err(here(
                    "está escrita dos veces. Deja una sola.",
                    "it is written twice. Keep only one.",
                ));
            }
            let on_right = eq.right.iter().find(|t| t.name == written);
            let on_left = eq.left.iter().find(|t| t.name == written);
            let (own, formation) = match (on_right, on_left) {
                (Some(t), None) => (t, true),
                (None, Some(t)) => (t, false),
                _ => {
                    return Err(here(
                        "debe aparecer en un solo lado de su reacción.",
                        "it must appear on exactly one side of its reaction.",
                    ))
                }
            };
            if own.coeff != 1.0 {
                return Err(here(
                    "su coeficiente debe ser 1.",
                    "its coefficient must be 1.",
                ));
            }
            // El resto pasa a función de las maestras; lo desconocido es un
            // componente nuevo.
            let mut z = 0.0;
            let mut e = Expr::default();
            for (side, k) in [(&eq.right, 1.0), (&eq.left, -1.0)] {
                for t in side.iter() {
                    if t.name == written {
                        if !c.solid {
                            z += f64::from(charge(name)) * k;
                        }
                        continue;
                    }
                    z += f64::from(charge(&t.name)) * t.coeff * k;
                    let part = match self.formation(self.called(&t.name)) {
                        Some(p) => p,
                        None => {
                            self.masters.push(t.name.clone());
                            Expr::one(&t.name)
                        }
                    };
                    e.add(&part, t.coeff * k);
                }
            }
            if z.abs() > 1e-9 {
                return Err(here(
                    "las cargas de la reacción no están ajustadas.",
                    "the charges of the reaction do not balance.",
                ));
            }
            // Los elementos solo se comprueban si todo son fórmulas de verdad.
            if let Ok((bad, _)) = eq.defects() {
                if let Some((el, _)) = bad.first() {
                    return Err(here(
                        &format!("la reacción no está ajustada en {el}."),
                        &format!("the reaction is not balanced in {el}."),
                    ));
                }
            }
            // Sin un pe, un par redox no actúa: cada estado va por su cuenta.
            if self.s.pe == Pe::Off && e.nu.get("e-").is_some_and(|v| v.abs() > 1e-9) {
                if !c.solid && self.b.species(name).is_none() {
                    self.masters.push(name.to_owned());
                }
                self.idle.push(name.to_owned());
                continue;
            }
            let log_k_t = at_temperature(c.log_k, c.delta_h, None, self.s.celsius);
            let i = self.constants.len();
            self.constants.push(Constant {
                name: name.into(),
                kind: if c.solid { Kind::Solid } else { Kind::Aqueous },
                reaction: c.reaction.trim().into(),
                log_k: c.log_k,
                log_k_t,
                delta_h: c.delta_h,
                id: String::new(),
                source: c.source.trim().into(),
                source_h: String::new(),
                ionic: None,
                celsius: None,
                database: "usuario".into(),
                review: Review::User,
                correction: String::new(),
                uncorrected: self.s.celsius != 25.0 && c.delta_h.is_none(),
            });
            self.shift(i);
            let log_k_t = self.constants[i].log_k_t;
            // e = Σ resto en el sentido escrito. Formación: especie = −resto.
            let mut out = Expr {
                refs: BTreeSet::from([i]),
                ..Default::default()
            };
            // Con la especie a la derecha: resto_izq → resto_der + X, luego
            // X = −e y log K_f = log K. A la izquierda, X = e y log K_f = −log K.
            let k = if formation { -1.0 } else { 1.0 };
            let log_e = e.log_k;
            out.add(&Expr { log_k: 0.0, ..e }, k);
            out.log_k = if formation {
                log_k_t - log_e
            } else {
                log_e - log_k_t
            };
            self.custom.push((name.to_owned(), out, c.solid));
        }
        Ok(())
    }

    /// Reparto de una entrada en especies maestras, sin H+ ni agua. Los
    /// electrones solo cuentan si hay un pe.
    fn split(&mut self, name: &str) -> Result<Vec<(String, f64)>, Msg> {
        let n = name.trim();
        if n == "H+" || n == "OH-" || n == "H2O" || n == "e-" {
            return Err(err(
                "input",
                format!("{n} no se añade por separado. Usa un ácido o una base, como HCl o NaOH, o fija el pH."),
                format!("{n} cannot be added on its own. Use an acid or a base such as HCl or NaOH, or fix the pH."),
            ));
        }
        if self.is_master(n) {
            return Ok(vec![(n.into(), 1.0)]);
        }
        if let Some(r) = reagent(n) {
            return Ok(r
                .components
                .iter()
                .map(|(s, k)| ((*s).to_owned(), *k))
                .collect());
        }
        let redox = self.s.pe != Pe::Off;
        if let Some(e) = self.formation(self.called(n)) {
            return Ok(e
                .nu
                .into_iter()
                .filter(|(s, _)| s != "H+" && s != "H2O" && (redox || s != "e-"))
                .collect());
        }
        // Sal doble: cada parte, con su coeficiente.
        let salts = labaxis_data::salt_parts(n);
        if salts.len() > 1 {
            let mut out = Vec::new();
            for (k, part) in salts.into_iter().filter(|p| p.1 != "H2O") {
                out.extend(self.split(part)?.into_iter().map(|(m, v)| (m, v * k)));
            }
            return Ok(out);
        }
        // `Fe3+` o `SO42-` se escriben de otra forma en la base.
        let f = labaxis_chem::Formula::parse(n).ok();
        if let Some(m) = f.and_then(|f| {
            let all = self.b.masters.iter();
            let mut m = all.filter(|m| self.b.composition(&m.species).as_ref() == Some(&f));
            m.next().map(|m| m.species.clone())
        }) {
            return Ok(vec![(m, 1.0)]);
        }
        Err(err(
            "unknown",
            format!("«{n}» no está en la base ni entre tus especies. Búscala por su nombre o añádela con su constante y su fuente."),
            format!("\"{n}\" is neither in the database nor among your species. Search it by name, or add it with its constant and source."),
        ))
    }
}

impl Problem {
    pub fn build(s: &System) -> Result<Problem, Msg> {
        Problem::with_components(s, &[])
    }

    /// `extra` son sustancias que intervendrán más tarde, como el valorante.
    pub fn with_components(s: &System, extra: &[String]) -> Result<Problem, Msg> {
        if !(0.0..=100.0).contains(&s.celsius) {
            return Err(Msg::new(
                "temperature",
                "La temperatura debe estar entre 0 y 100 °C.",
                "The temperature must be between 0 and 100 °C.",
            ));
        }
        if s.ionic.is_some_and(|i| !(0.0..=6.0).contains(&i)) {
            return Err(Msg::new(
                "ionic",
                "La fuerza iónica impuesta debe estar entre 0 y 6 mol/kg.",
                "The imposed ionic strength must be between 0 and 6 mol/kg.",
            ));
        }
        let mut b = Builder {
            s,
            b: base(),
            constants: Vec::new(),
            used: HashMap::new(),
            custom: Vec::new(),
            masters: Vec::new(),
            idle: Vec::new(),
        };
        b.read_custom()?;
        // Total de cada especie maestra, sumando todas las entradas.
        let mut given: BTreeMap<String, f64> = BTreeMap::new();
        let mut parts: Vec<Vec<(String, f64)>> = Vec::new();
        for i in &s.inputs {
            if !(i.total.is_finite() && i.total >= 0.0) {
                return Err(err(
                    "input",
                    format!("La cantidad de {} no puede ser negativa.", i.name),
                    format!("The amount of {} cannot be negative.", i.name),
                ));
            }
            let p = b.split(&i.name)?;
            for (m, k) in &p {
                *given.entry(m.clone()).or_insert(0.0) += k * i.total;
            }
            parts.push(p);
        }
        for n in extra {
            let p = b.split(n)?;
            for (m, _) in &p {
                given.entry(m.clone()).or_insert(0.0);
            }
            parts.push(p);
        }
        for f in &s.fixed {
            if !b.is_master(&f.name) || f.name == "H+" || f.name == "e-" || f.name == "H2O" {
                return Err(err(
                    "fixed",
                    format!(
                        "Solo se puede fijar la actividad de una especie maestra, no la de {}.",
                        f.name
                    ),
                    format!(
                        "Only the activity of a master species can be fixed, not that of {}.",
                        f.name
                    ),
                ));
            }
            given.entry(f.name.clone()).or_insert(0.0);
        }
        let has_pe = s.pe != Pe::Off;
        let coupled = |e: &str| has_pe && s.coupled.iter().any(|c| c == e);
        // Gases: sus componentes entran aunque no se hayan escrito.
        for (n, g) in s.gases.iter().enumerate() {
            if s.gases[..n].iter().any(|x| x.name == g.name) {
                return Err(err(
                    "gas",
                    format!("{} está dos veces. Deja uno solo.", g.name),
                    format!("{} is listed twice. Keep only one.", g.name),
                ));
            }
            let r =
                b.b.phase(&g.name)
                    .filter(|r| r.kind == Kind::Gas)
                    .ok_or_else(|| {
                        err(
                            "gas",
                            format!("{} no es un gas de la base.", g.name),
                            format!("{} is not a gas in the database.", g.name),
                        )
                    })?;
            if !(g.pressure > 0.0 && g.pressure.is_finite()) || g.volume.is_some_and(|v| !(v > 0.0))
            {
                return Err(err(
                    "gas",
                    format!(
                        "La presión y el volumen de {} deben ser mayores que cero.",
                        g.name
                    ),
                    format!(
                        "The pressure and volume of {} must be greater than zero.",
                        g.name
                    ),
                ));
            }
            for (m, _) in &r.stoichiometry {
                if !matches!(m.as_str(), "H+" | "H2O" | "e-") {
                    given.entry(m.clone()).or_insert(0.0);
                }
            }
            let own = match r.name.as_str() {
                "O2(g)" => Some(("O", "O2")),
                "H2(g)" => Some(("H", "H2")),
                _ => None,
            };
            if let Some((e, m)) = own {
                if !coupled(e) {
                    given.entry(m.into()).or_insert(0.0);
                }
            }
        }
        // Par redox acoplado: los estados de un elemento comparten componente.
        // Se toma como tal el más abundante, para no perder cifras.
        let mut basis: BTreeMap<String, Expr> = BTreeMap::new();
        for e in s.coupled.iter().filter(|_| has_pe) {
            let states: Vec<String> =
                b.b.masters
                    .iter()
                    .filter(|m| m.element == *e && m.species != "H+" && m.species != "H2O")
                    .map(|m| m.species.clone())
                    .collect();
            if e == "O" || e == "H" {
                // El agua es la referencia: O2 y H2 se forman a partir de ella.
                for m in states {
                    let r = b.b.species(&m).cloned();
                    if let Some(r) = r {
                        let x = b.expr(&r);
                        basis.insert(m, x);
                    }
                }
                continue;
            }
            if states.len() < 2 {
                return Err(err(
                    "couple",
                    format!("{e} tiene un solo estado de oxidación en la base: no hay nada que acoplar."),
                    format!("{e} has a single oxidation state in the database: there is nothing to couple."),
                ));
            }
            // Cada estado, en función de uno que no tenga reacción propia.
            let mut exprs: BTreeMap<String, Expr> = BTreeMap::new();
            for m in &states {
                let mut x = Expr::one(m);
                for _ in 0..states.len() {
                    let next = states
                        .iter()
                        .find(|k| x.nu.contains_key(*k) && b.b.species(k).is_some());
                    let Some(k) = next.cloned() else { break };
                    let r = b.b.species(&k).cloned();
                    let Some(r) = r else { break };
                    let by = b.expr(&r);
                    x.replace(&k, &by);
                }
                exprs.insert(m.clone(), x);
            }
            let total = |m: &String| given.get(m).copied().unwrap_or(0.0);
            let main = states
                .iter()
                .fold(None::<&String>, |a, m| match a {
                    Some(x) if total(x) >= total(m) => Some(x),
                    _ => Some(m),
                })
                .cloned()
                .unwrap_or_default();
            // root = (main − resto)/k
            let own = &exprs[&main];
            let root = states
                .iter()
                .find(|k| own.nu.contains_key(*k))
                .cloned()
                .unwrap_or_default();
            let mut inverse = Expr::one(&main);
            if root != main {
                let k = own.nu[&root];
                let mut rest = own.clone();
                rest.nu.remove(&root);
                inverse = Expr::default();
                inverse.add(&Expr::one(&main), 1.0 / k);
                inverse.add(&rest, -1.0 / k);
            }
            for (m, mut x) in exprs {
                if m != main {
                    x.replace(&root, &inverse);
                    basis.insert(m, x);
                }
            }
        }
        // Componentes.
        let mut names: Vec<String> = vec!["H+".into()];
        if has_pe {
            names.push("e-".into());
        }
        let place = |names: &mut Vec<String>, m: &str| {
            for k in basis
                .get(m)
                .map_or(vec![m.to_owned()], |x| x.nu.keys().cloned().collect())
            {
                if k != "H2O" && !names.contains(&k) {
                    names.push(k);
                }
            }
        };
        for m in given.keys() {
            place(&mut names, m);
        }
        let at: HashMap<&str, usize> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.as_str(), i))
            .collect();
        let mut totals = vec![0.0; names.len()];
        let to_basis = |e: &Expr| {
            let mut x = e.clone();
            let swap: Vec<&String> = basis.keys().filter(|k| e.nu.contains_key(*k)).collect();
            for k in swap {
                x.replace(k, &basis[k]);
            }
            x
        };
        for (m, t) in &given {
            for (k, n) in &to_basis(&Expr::one(m)).nu {
                if let Some(i) = at.get(k.as_str()) {
                    totals[*i] += n * t;
                }
            }
        }
        let h = 0;
        let electron = at.get("e-").copied();
        let mut loose = b.masters.clone();
        loose.retain(|m| !names.contains(m) && !b.idle.contains(m));
        loose.dedup();
        let mut fixed = vec![None; names.len()];
        if let Ph::Fixed(p) = s.ph {
            if !(-3.0..=17.0).contains(&p) {
                return Err(Msg::new(
                    "ph",
                    "El pH debe estar entre −3 y 17.",
                    "The pH must be between −3 and 17.",
                ));
            }
            fixed[h] = Some(-p * LN10);
        }
        if let (Pe::Fixed(p), Some(e)) = (s.pe, electron) {
            fixed[e] = Some(-p * LN10);
        }
        for f in &s.fixed {
            let i = at.get(f.name.as_str()).ok_or_else(|| {
                err(
                    "fixed",
                    format!(
                        "La actividad de {} no se puede fijar con su par redox acoplado.",
                        f.name
                    ),
                    format!(
                        "The activity of {} cannot be fixed while its redox couple is linked.",
                        f.name
                    ),
                )
            })?;
            fixed[*i] = Some(f.total * LN10);
        }
        // Especies que se pueden formar con esos componentes.
        let mut species = Vec::new();
        let excluded = |n: &str| {
            let mut list = s.excluded.iter();
            list.any(|x| x == n || b.b.alias(x) == Some(n))
        };
        let resolve = |x: &Expr| -> Option<(Vec<(usize, f64)>, f64)> {
            let mut nu = Vec::new();
            let mut water = 0.0;
            for (k, n) in &x.nu {
                if k == "H2O" {
                    water = *n;
                } else {
                    nu.push((*at.get(k.as_str())?, *n));
                }
            }
            Some((nu, water))
        };
        let push = |name: &str, x: &Expr, species: &mut Vec<Species>| {
            if let Some((nu, water)) = resolve(x) {
                species.push(Species {
                    name: name.to_owned(),
                    charge: f64::from(charge(name)),
                    nu,
                    water,
                    ln_k: x.log_k * LN10,
                    refs: x.refs.iter().copied().collect(),
                });
            }
        };
        let free: Vec<String> = names.iter().filter(|n| *n != "e-").cloned().collect();
        for n in &free {
            push(n, &Expr::one(n), &mut species);
        }
        for (m, x) in &basis {
            if !excluded(m) {
                push(m, x, &mut species);
            }
        }
        let reachable = |r: &Reaction, basis: &BTreeMap<String, Expr>| {
            r.stoichiometry
                .iter()
                .all(|(m, _)| m == "H2O" || at.contains_key(m.as_str()) || basis.contains_key(m))
        };
        // Una especie disuelta y un sólido pueden llamarse igual.
        let taken = |n: &str, solid: bool| b.custom.iter().any(|c| c.0 == n && c.2 == solid);
        let replaced: Vec<bool> =
            b.b.reactions
                .iter()
                .map(|r| taken(&r.name, r.kind != Kind::Aqueous))
                .collect();
        let own_solids: Vec<String> = b
            .custom
            .iter()
            .filter(|c| c.2)
            .map(|c| c.0.clone())
            .collect();
        for (r, replaced) in b.b.reactions.iter().zip(&replaced) {
            if r.kind == Kind::Aqueous && reachable(r, &basis) && !excluded(&r.name) && !replaced {
                let x = b.expr(r);
                push(&r.name, &to_basis(&x), &mut species);
            }
        }
        for (n, x, solid) in b.custom.clone() {
            if !solid && !excluded(&n) {
                push(&n, &to_basis(&x), &mut species);
            }
        }
        // Fases.
        let mut phases = Vec::new();
        let mut undefined = Vec::new();
        let allowed = |n: &str| match &s.solids {
            Solids::None => false,
            Solids::All => true,
            Solids::List(v) => v.iter().any(|x| x == n),
        };
        for (r, replaced) in b.b.reactions.iter().zip(&replaced) {
            let gas = r.kind == Kind::Gas;
            if !(gas || r.kind == Kind::Solid) || *replaced || excluded(&r.name) {
                continue;
            }
            let electrons = r.stoichiometry.iter().any(|(m, _)| m == "e-");
            let mut stoich = r.clone();
            if electrons {
                // Las fases con salto redox solo se consideran si todos sus
                // elementos están acoplados. O2 y H2 disueltos se tratan aparte.
                let own = match r.name.as_str() {
                    "O2(g)" => Some(("O", "O2")),
                    "H2(g)" => Some(("H", "H2")),
                    _ => None,
                };
                if let Some((e, m)) = own {
                    if !coupled(e) {
                        if !at.contains_key(m) {
                            continue;
                        }
                        // Gas = (electrones) y especie = (electrones): se resta.
                        let couple = b.b.species(m).cloned();
                        let Some(c) = couple else { continue };
                        let mut x = b.expr(r);
                        let y = b.expr(&c);
                        let k = x.nu["e-"] / y.nu["e-"];
                        x.add(&y, -k);
                        x.add(&Expr::one(m), k);
                        if let Some((nu, water)) = resolve(&x) {
                            phases.push(Phase {
                                name: r.name.clone(),
                                formula: r.formula.clone(),
                                gas,
                                nu,
                                water,
                                ln_k: -x.log_k * LN10,
                                refs: x.refs.iter().copied().collect(),
                                allowed: false,
                            });
                        }
                        continue;
                    }
                } else {
                    let f = b.b.composition(&r.formula).unwrap_or_default();
                    stoich.stoichiometry.retain(|(m, _)| m != "e-");
                    if !f.atoms.keys().all(|e| e == "H" || e == "O" || coupled(e)) {
                        if reachable(&stoich, &basis) && !gas {
                            undefined.push(r.name.clone());
                        }
                        continue;
                    }
                }
            }
            if !reachable(r, &basis) {
                continue;
            }
            let x = b.expr(r);
            if let Some((nu, water)) = resolve(&to_basis(&x)) {
                let x = to_basis(&x);
                phases.push(Phase {
                    name: r.name.clone(),
                    formula: r.formula.clone(),
                    gas,
                    nu,
                    water,
                    ln_k: -x.log_k * LN10,
                    refs: x.refs.iter().copied().collect(),
                    allowed: !gas && allowed(&r.name),
                });
            }
        }
        for (n, x, solid) in b.custom.clone() {
            if solid && !excluded(&n) {
                if let Some((nu, water)) = resolve(&to_basis(&x)) {
                    let x = to_basis(&x);
                    phases.push(Phase {
                        name: n.clone(),
                        formula: n.trim_end_matches("(s)").into(),
                        gas: false,
                        nu,
                        water,
                        ln_k: -x.log_k * LN10,
                        refs: x.refs.iter().copied().collect(),
                        allowed: allowed(&n),
                    });
                }
            }
        }
        if let Solids::List(v) = &s.solids {
            for n in v {
                if b.b.phase(n).is_none() && !own_solids.contains(n) {
                    return Err(err(
                        "solid",
                        format!("El sólido {n} no está en la base."),
                        format!("The solid {n} is not in the database."),
                    ));
                }
            }
        }
        let mut gases = Vec::new();
        for g in &s.gases {
            let i = phases
                .iter()
                .position(|p| p.name == g.name)
                .ok_or_else(|| {
                    err(
                        "gas",
                        format!(
                            "{} necesita un equilibrio redox: acopla sus elementos y define el pe.",
                            g.name
                        ),
                        format!(
                            "{} needs a redox equilibrium: couple its elements and define pe.",
                            g.name
                        ),
                    )
                })?;
            let rt = R * 1e-2 * (s.celsius + 273.15);
            let closed = g.volume.map(|v| (v / rt).ln());
            if closed.is_some() {
                // Lo que había en la fase gas entra en los balances.
                let n = g.pressure * g.volume.unwrap_or(0.0) / rt;
                for (k, c) in &phases[i].nu {
                    totals[*k] += n * c;
                }
            }
            gases.push(GasIn {
                phase: i,
                ln_p: g.pressure.ln(),
                closed,
            });
        }
        let components: Vec<Component> = names
            .iter()
            .map(|n| Component {
                name: n.clone(),
                charge: f64::from(charge(n)),
            })
            .collect();
        let index_parts = parts
            .iter()
            .map(|p| {
                let mut x = Expr::default();
                for (m, k) in p {
                    x.add(&to_basis(&Expr::one(m)), *k);
                }
                x.nu.iter()
                    .filter_map(|(k, n)| Some((*at.get(k.as_str())?, *n)))
                    .collect()
            })
            .collect();
        Ok(Problem {
            components,
            species,
            phases,
            gases,
            constants: b.constants,
            totals,
            fixed,
            hydrogen: h,
            electron,
            balance: s.ph == Ph::Balance,
            activity: s.activity,
            debye: debye_a(s.celsius),
            ionic: s.ionic,
            celsius: s.celsius,
            undefined,
            loose,
            idle: b.idle,
            ions: written_charge(&s.inputs),
            parts: index_parts,
        })
    }

    pub fn component(&self, name: &str) -> Option<usize> {
        self.components.iter().position(|c| c.name == name)
    }

    /// Total de H+ que hace neutra la disolución.
    pub fn neutral_protons(&self, totals: &[f64]) -> f64 {
        let others = self.components.iter().zip(totals).enumerate();
        -others
            .filter(|(i, _)| *i != self.hydrogen)
            .map(|(_, (c, t))| c.charge * t)
            .sum::<f64>()
    }
}
