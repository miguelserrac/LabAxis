//! Resultado con su estado y sus avisos.

use crate::{
    activity::{Activity, LN10, R},
    build::{Constant, Problem},
    equilibrium::{Solver, State},
    system::{Pe, Ph, Solids, System},
};
use labaxis_chem::{num, Msg};
use labaxis_data::{base, Kind};
use serde::Serialize;

/// Constante de Faraday en C/mol, exacta en el SI.
pub const FARADAY: f64 = 96_485.332_123_310_02;

/// Estado visible de cualquier resultado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Superó las comprobaciones numéricas.
    Verified,
    Warnings,
    NoSolution,
}

/// Valor calculado junto con su estado. Sin solución no hay valor.
#[derive(Clone, Debug, Serialize)]
pub struct Checked<T> {
    pub status: Status,
    /// Lo que puede hacer que el resultado no sea fiable.
    pub warnings: Vec<Msg>,
    /// Aclaraciones que no ponen en duda el resultado.
    pub notes: Vec<Msg>,
    pub value: Option<T>,
}

impl<T> Checked<T> {
    pub fn new(value: T, warnings: Vec<Msg>, notes: Vec<Msg>) -> Checked<T> {
        Checked {
            status: if warnings.is_empty() {
                Status::Verified
            } else {
                Status::Warnings
            },
            warnings,
            notes,
            value: Some(value),
        }
    }

    pub fn failed(e: Msg) -> Checked<T> {
        Checked {
            status: Status::NoSolution,
            warnings: vec![e],
            notes: Vec::new(),
            value: None,
        }
    }

    pub fn from_result(r: Result<Checked<T>, Msg>) -> Checked<T> {
        r.unwrap_or_else(Checked::failed)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpeciesRow {
    pub name: String,
    pub molality: f64,
    pub log_activity: f64,
    pub gamma: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PhaseRow {
    pub name: String,
    pub formula: String,
    pub gas: bool,
    /// Índice de saturación, o log10 de la presión en bar si es un gas.
    pub saturation: f64,
    /// Moles precipitados por kg de agua. En un gas, los moles que hay en la
    /// fase gas o los que ha cedido la atmósfera.
    pub moles: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ComponentRow {
    pub name: String,
    pub total: f64,
    pub dissolved: f64,
}

/// Composición de equilibrio.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Equilibrium {
    pub ph: f64,
    pub pe: Option<f64>,
    /// Potencial frente al electrodo normal de hidrógeno, en V.
    pub eh: Option<f64>,
    pub ionic: f64,
    pub water_activity: f64,
    /// Carga neta en eq/kg: solo es nula si el pH sale del balance de carga.
    pub charge: f64,
    pub species: Vec<SpeciesRow>,
    pub phases: Vec<PhaseRow>,
    pub components: Vec<ComponentRow>,
    pub constants: Vec<Constant>,
    pub mass_error: f64,
    pub charge_error: f64,
}

/// Voltios por unidad de pe.
pub fn volts_per_pe(celsius: f64) -> f64 {
    R * (celsius + 273.15) * LN10 / FARADAY
}

pub fn solve(s: &System) -> Checked<Equilibrium> {
    Checked::from_result(run(s))
}

fn run(s: &System) -> Result<Checked<Equilibrium>, Msg> {
    let p = Problem::build(s)?;
    let mut solver = Solver::new(&p);
    let r = solver.solve()?;
    let (mut warnings, notes) = messages(s, &p, &r);
    warnings.extend(several_ph(&solver.other_ph()));
    Ok(Checked::new(equilibrium(&p, &r), warnings, notes))
}

pub fn equilibrium(p: &Problem, r: &State) -> Equilibrium {
    let mut species: Vec<SpeciesRow> = p
        .species
        .iter()
        .zip(&r.c)
        .zip(&r.log_gamma)
        .filter(|((_, c), _)| **c > 0.0)
        .map(|((s, c), g)| SpeciesRow {
            name: s.name.clone(),
            molality: *c,
            log_activity: c.log10() + g,
            gamma: 10f64.powf(*g),
        })
        .collect();
    species.sort_by(|a, b| b.molality.total_cmp(&a.molality));
    let mut phases: Vec<PhaseRow> = p
        .phases
        .iter()
        .enumerate()
        .filter(|(k, _)| r.saturation[*k].is_finite())
        .map(|(k, f)| {
            let solid = r.solids.iter().find(|x| x.0 == k).map(|x| x.1);
            let gas = p
                .gases
                .iter()
                .position(|g| g.phase == k)
                .map(|g| r.gases[g]);
            PhaseRow {
                name: f.name.clone(),
                formula: f.formula.clone(),
                gas: f.gas,
                saturation: r.saturation[k],
                moles: solid.or(gas),
            }
        })
        .collect();
    phases.sort_by(|a, b| {
        (b.moles.is_some(), b.saturation)
            .partial_cmp(&(a.moles.is_some(), a.saturation))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let pe = p.electron.map(|e| -r.log_activity(e));
    Equilibrium {
        ph: -r.log_activity(p.hydrogen),
        pe,
        eh: pe.map(|e| e * volts_per_pe(p.celsius)),
        ionic: r.ionic,
        water_activity: r.water,
        charge: r.charge,
        components: components(p, r),
        species,
        phases,
        constants: used(p, r),
        mass_error: r.mass_error,
        charge_error: r.charge_error,
    }
}

/// Total y parte disuelta de cada componente.
fn components(p: &Problem, r: &State) -> Vec<ComponentRow> {
    (0..p.components.len())
        .filter(|j| *j != p.hydrogen && Some(*j) != p.electron && r.x[*j].is_finite())
        .map(|j| {
            let dissolved = dissolved(p, r, j);
            let solid: f64 = r
                .solids
                .iter()
                .map(|(k, q)| q * coefficient(&p.phases[*k].nu, j))
                .sum();
            ComponentRow {
                name: p.components[j].name.clone(),
                total: dissolved + solid,
                dissolved,
            }
        })
        .collect()
}

pub fn coefficient(nu: &[(usize, f64)], j: usize) -> f64 {
    nu.iter().find(|x| x.0 == j).map_or(0.0, |x| x.1)
}

pub fn dissolved(p: &Problem, r: &State, j: usize) -> f64 {
    let c = p.species.iter().zip(&r.c);
    c.map(|(s, c)| c * coefficient(&s.nu, j)).sum()
}

/// Constantes de las especies presentes y de las fases en equilibrio.
pub fn used(p: &Problem, r: &State) -> Vec<Constant> {
    let mut weight = vec![-1.0f64; p.constants.len()];
    for (s, c) in p.species.iter().zip(&r.c).filter(|x| *x.1 > 0.0) {
        for i in &s.refs {
            weight[*i] = weight[*i].max(*c);
        }
    }
    let active = r.solids.iter().map(|x| x.0);
    for k in active.chain(p.gases.iter().map(|g| g.phase)) {
        for i in &p.phases[k].refs {
            weight[*i] = f64::INFINITY;
        }
    }
    let mut order: Vec<usize> = (0..weight.len()).filter(|i| weight[*i] >= 0.0).collect();
    order.sort_by(|a, b| weight[*b].total_cmp(&weight[*a]).then(a.cmp(b)));
    order.iter().map(|i| p.constants[*i].clone()).collect()
}

fn names(v: &[String]) -> String {
    let n = v.len();
    let shown = v[..n.min(5)].join(", ");
    if n > 5 {
        format!("{shown}… (+{})", n - 5)
    } else {
        shown
    }
}

/// Avisos y aclaraciones de un estado.
pub fn messages(s: &System, p: &Problem, r: &State) -> (Vec<Msg>, Vec<Msg>) {
    let b = base();
    let mut watch = Watch::new(p);
    watch.see(p, r);
    let mut w = watch.messages(p);
    let mut notes = Vec::new();
    if matches!(s.ph, Ph::Fixed(_)) {
        let total: f64 = p
            .species
            .iter()
            .zip(&r.c)
            .map(|(s, c)| s.charge.abs() * c)
            .sum();
        if r.charge.abs() > 1e-3 * total && r.charge.abs() > 1e-8 {
            let q = num::sig(r.charge.abs(), 3);
            let ion = if r.charge > 0.0 { "Cl-" } else { "Na+" };
            w.push(Msg::new(
                "charge",
                format!("Con el pH fijado la carga no está compensada. Añade {q} mol/kg de {}, o calcula el pH por balance de carga.", b.display(ion)),
                format!("With the pH fixed the charge is not balanced. Add {q} mol/kg of {}, or let the charge balance set the pH.", b.display(ion)),
            ));
        }
    }
    let mut several: Vec<String> = Vec::new();
    for c in &p.components {
        if let Some(m) = b.master(&c.name) {
            let states = b.masters.iter().filter(|x| x.element == m.element).count();
            let coupled = s.pe != Pe::Off && s.coupled.contains(&m.element);
            if states > 1 && !coupled && m.element != "H" && !several.contains(&m.element) {
                several.push(m.element.clone());
            }
        }
    }
    if !several.is_empty() {
        notes.push(Msg::new(
                "decoupled",
                format!("Los estados de oxidación de {} se tratan por separado: no se supone equilibrio redox entre ellos.", names(&several)),
                format!("The oxidation states of {} are kept separate: no redox equilibrium between them is assumed.", names(&several)),
            ));
    }
    if s.pe != Pe::Off {
        let slow: Vec<String> = ["N", "S", "Se", "O", "H"]
            .iter()
            .filter(|e| s.coupled.iter().any(|c| c == *e))
            .map(|e| (*e).to_owned())
            .collect();
        if !slow.is_empty() {
            notes.push(Msg::new(
                "slow",
                format!("Has acoplado {}: esos equilibrios redox suelen ser muy lentos y la disolución real puede no alcanzarlos.", names(&slow)),
                format!("You coupled {}: those redox equilibria are usually very slow and the real solution may not reach them.", names(&slow)),
            ));
        }
    }
    if !p.undefined.is_empty() && s.solids != Solids::None {
        notes.push(Msg::new(
            "undefined",
            format!(
                "No se evalúan {}: necesitan un pe y sus elementos acoplados.",
                names(&p.undefined)
            ),
            format!(
                "{} are not evaluated: they need a pe and their elements coupled.",
                names(&p.undefined)
            ),
        ));
    }
    if s.activity == Activity::Ideal {
        notes.push(Msg::new(
            "ideal",
            "Modelo ideal: actividades iguales a molalidades. Es una simplificación para docencia.",
            "Ideal model: activities equal molalities. This is a teaching simplification.",
        ));
    }
    let custom = p.constants.iter().any(|c| c.database == "usuario");
    if custom {
        notes.push(Msg::new(
            "custom",
            "Hay constantes propias: LabAxis no puede comprobar su valor.",
            "There are custom constants: LabAxis cannot check their value.",
        ));
    }
    (w, notes)
}

/// Aviso de las fases sobresaturadas que no se dejan precipitar.
fn oversaturated(p: &Problem, saturation: &[f64]) -> Option<Msg> {
    let mut over: Vec<(f64, String)> = p
        .phases
        .iter()
        .enumerate()
        .filter(|(k, f)| !f.allowed && !f.gas && saturation[*k] > 0.005)
        .map(|(k, f)| (saturation[k], f.name.clone()))
        .collect();
    over.sort_by(|a, b| b.0.total_cmp(&a.0));
    if over.is_empty() {
        return None;
    }
    let list: Vec<String> = over
        .iter()
        .map(|(si, n)| format!("{n} (SI {})", num::fixed(*si, 2)))
        .collect();
    Some(Msg::new(
            "oversaturated",
            format!("Precipitaría {}: la disolución está sobresaturada. Permite esos sólidos si quieres que precipiten.", names(&list)),
            format!("{} would precipitate: the solution is oversaturated. Allow those solids if you want them to form.", names(&list)),
    ))
}

/// Lo más desfavorable de todos los estados de un cálculo: un punto, un diagrama
/// o una valoración avisan de lo mismo y con el peor valor.
pub struct Watch {
    /// Masa molar de cada especie, o cero si no se conoce.
    weights: Vec<f64>,
    ionic: f64,
    /// Fuerza iónica que resulta de las concentraciones.
    real: f64,
    mass: f64,
    saturation: Vec<f64>,
    missing: Vec<String>,
}

impl Watch {
    pub fn new(p: &Problem) -> Watch {
        let weight = |n: &str| {
            let f = base().composition(n)?;
            f.mass(&labaxis_data::weight).ok()
        };
        Watch {
            weights: (p.species.iter().map(|s| weight(&s.name).unwrap_or(0.0))).collect(),
            ionic: 0.0,
            real: 0.0,
            mass: 0.0,
            saturation: vec![f64::NEG_INFINITY; p.phases.len()],
            missing: Vec::new(),
        }
    }

    pub fn see(&mut self, p: &Problem, r: &State) {
        self.ionic = self.ionic.max(r.ionic);
        let ions = p.species.iter().zip(&r.c);
        let real = ions.map(|(s, c)| 0.5 * s.charge * s.charge * c).sum();
        self.real = self.real.max(real);
        let mass = self.weights.iter().zip(&r.c).map(|(w, c)| w * c).sum();
        self.mass = self.mass.max(mass);
        for (a, b) in self.saturation.iter_mut().zip(&r.saturation) {
            *a = a.max(*b);
        }
        if p.constants.iter().any(|c| c.uncorrected) {
            for n in uncorrected(p, r) {
                if !self.missing.contains(&n) {
                    self.missing.push(n);
                }
            }
        }
    }

    /// El oxígeno y el hidrógeno no cuentan como gases que se desprenden: un
    /// diagrama de Pourbaix ya dibuja los límites del agua.
    pub fn ignore_water(&mut self, p: &Problem) {
        for (s, f) in self.saturation.iter_mut().zip(&p.phases) {
            if f.name == "O2(g)" || f.name == "H2(g)" {
                *s = f64::NEG_INFINITY;
            }
        }
    }

    pub fn messages(&self, p: &Problem) -> Vec<Msg> {
        let b = base();
        let mut w = Vec::new();
        if let Some(l) = p.activity.limit() {
            if self.ionic > l {
                let i = num::sig(self.ionic, 3);
                w.push(Msg::new(
                    "ionic_range",
                    format!("La fuerza iónica llega a {i} mol/kg, fuera del intervalo recomendado para este modelo de actividad ({l} mol/kg)."),
                    format!("The ionic strength reaches {i} mol/kg, beyond the recommended range of this activity model ({l} mol/kg)."),
                ));
            }
        }
        if let Some(i) = p.ionic.filter(|i| self.real > 1.1 * i + 1e-3) {
            let (i, real) = (num::sig(i, 3), num::sig(self.real, 3));
            w.push(Msg::new(
                "imposed_ionic",
                format!("Has fijado una fuerza iónica de {i} mol/kg, pero la de esta disolución llega a {real} mol/kg. Déjala calculada o corrige el valor."),
                format!("You fixed an ionic strength of {i} mol/kg, but that of this solution reaches {real} mol/kg. Let it be calculated or correct the value."),
            ));
        }
        if !self.missing.is_empty() {
            let list = names(&self.missing);
            w.push(Msg::new(
                "no_enthalpy",
                format!("Sin entalpía registrada para {list}: se usa la constante de 25 °C."),
                format!("No recorded enthalpy for {list}: the 25 °C constant is used."),
            ));
        }
        if self.mass > 50.0 {
            let g = num::sig(self.mass, 2);
            w.push(Msg::new(
                "density",
                format!("Hay unos {g} g de soluto por kg de agua: aquí la molalidad ya no equivale a la molaridad y haría falta la densidad para convertirlas."),
                format!("There are about {g} g of solute per kg of water: molality no longer equals molarity and the density is needed to convert them."),
            ));
        }
        w.extend(oversaturated(p, &self.saturation));
        w.extend(escaping(p, &self.saturation));
        if !p.loose.is_empty() {
            let list = names(&p.loose);
            w.push(Msg::new(
                "new_component",
                format!("{list} no está en la base y no tiene concentración: tus reacciones con ese componente no actúan. Añádelo a las sustancias o revisa cómo está escrito."),
                format!("{list} is not in the database and has no concentration: your reactions with that component have no effect. Add it to the substances or check its spelling."),
            ));
        }
        if !p.idle.is_empty() {
            let list = names(&p.idle);
            w.push(Msg::new(
                "idle_couple",
                format!("La reacción de {list} lleva electrones y no actúa sin equilibrio redox. Fija el pe o calcúlalo para que cuente."),
                format!("The reaction of {list} involves electrons and has no effect without redox equilibrium. Fix pe or let it be calculated."),
            ));
        }
        if p.balance {
            w.extend(lone_ions(p.ions));
            let imposed: Vec<String> = (p.components.iter().enumerate())
                .filter(|(j, _)| *j != p.hydrogen && Some(*j) != p.electron)
                .filter(|(j, c)| p.fixed[*j].is_some() && p.totals[*j] != 0.0 && c.charge != 0.0)
                .map(|(_, c)| b.display(&c.name))
                .collect();
            if !imposed.is_empty() {
                let list = names(&imposed);
                w.push(Msg::new(
                    "imposed_total",
                    format!("La actividad de {list} está fijada, así que la cantidad que has escrito no cuenta y el pH compensa la diferencia de carga. Fija también el pH si no es lo que buscas."),
                    format!("The activity of {list} is fixed, so the amount you wrote does not count and the pH makes up the charge difference. Fix the pH too if that is not what you want."),
                ));
            }
        }
        w
    }
}

/// Aviso de que el pH calculado no es el único posible.
pub fn several_ph(found: &[f64]) -> Option<Msg> {
    if found.is_empty() {
        return None;
    }
    let list: Vec<String> = found.iter().map(|x| num::fixed(*x, 1)).collect();
    let list = list.join(", ");
    Some(Msg::new(
        "several_ph",
        format!("Con el pe fijado, la carga se anula a varios pH ({list}) y solo se muestra uno. Fija el pH, o calcula el pe en vez de fijarlo."),
        format!("With pe fixed, the charge balances at several pH values ({list}) and only one is shown. Fix the pH, or let pe be calculated instead."),
    ))
}

/// Aviso de iones escritos sin su contraión, con la carga neta que dejan.
pub fn lone_ions(charge: f64) -> Option<Msg> {
    if charge.abs() < 1e-9 {
        return None;
    }
    let q = num::sig(charge.abs(), 3);
    let (ion, es, en) = if charge > 0.0 {
        ("Cl-", "una base", "a base")
    } else {
        ("Na+", "un ácido", "an acid")
    };
    let ion = base().display(ion);
    Some(Msg::new(
        "lone_ions",
        format!("Hay iones sin contraión: su carga se compensa con H⁺ u OH⁻, como si se añadiera {es}. Escribe la sal completa o añade {q} mol/kg de {ion}."),
        format!("There are ions without a counter-ion: their charge is balanced with H⁺ or OH⁻, as if {en} were added. Write the whole salt or add {q} mol/kg of {ion}."),
    ))
}

/// Aviso de los gases disueltos que escaparían a la atmósfera.
fn escaping(p: &Problem, saturation: &[f64]) -> Option<Msg> {
    let open = |k: usize| p.gases.iter().any(|g| g.phase == k && g.closed.is_none());
    let phases = p.phases.iter().zip(saturation).enumerate();
    let list: Vec<String> = phases
        .filter(|(k, (f, s))| f.gas && **s > 0.005 && !open(*k))
        .map(|(_, (f, s))| format!("{} ({} bar)", f.name, num::sig(10f64.powf(*s), 2)))
        .collect();
    if list.is_empty() {
        return None;
    }
    let list = names(&list);
    Some(Msg::new(
        "gas_pressure",
        format!("La presión de equilibrio supera 1 bar en {list}: en un recipiente abierto se desprendería gas."),
        format!("The equilibrium pressure exceeds 1 bar for {list}: in an open vessel gas would be released."),
    ))
}

/// Especies importantes cuya constante no se ha podido llevar a la temperatura.
pub fn uncorrected(p: &Problem, r: &State) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let totals: Vec<f64> = (0..p.components.len())
        .map(|j| dissolved(p, r, j).abs())
        .collect();
    let mut add = |refs: &[usize]| {
        for i in refs {
            let c = &p.constants[*i];
            if c.uncorrected {
                let n = if matches!(c.kind, Kind::Solid | Kind::Gas) {
                    c.name.clone()
                } else {
                    base().display(&c.name)
                };
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
    };
    for (s, c) in p.species.iter().zip(&r.c) {
        let weighty = s.nu.iter().any(|(j, v)| {
            *j != p.hydrogen && Some(*j) != p.electron && (v * c).abs() > 1e-3 * totals[*j]
        });
        if weighty {
            add(&s.refs);
        }
    }
    for (k, _) in &r.solids {
        add(&p.phases[*k].refs);
    }
    for g in &p.gases {
        add(&p.phases[g.phase].refs);
    }
    // Un sólido cerca de la saturación podría precipitar con su constante real.
    for (f, si) in p.phases.iter().zip(&r.saturation) {
        if !f.gas && *si > -1.0 {
            add(&f.refs);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(c: &Checked<Equilibrium>) -> Vec<&str> {
        c.warnings.iter().map(|m| m.code.as_str()).collect()
    }

    /// `CH3COOH` y `CH3COO-` son H(Acetate) y Acetate-: la constante propia
    /// sustituye a la de la base en vez de sumarse a ella o no hacer nada.
    #[test]
    fn custom_reactions_accept_ordinary_formulas() {
        let own = |name: &str, reaction: &str, log_k: f64| crate::system::Custom {
            name: name.into(),
            reaction: reaction.into(),
            log_k,
            source: "prueba".into(),
            ..Default::default()
        };
        let mut s = System::with(&[("CH3COOH", 0.1)]);
        s.activity = Activity::Ideal;
        s.custom = vec![own("CH3COOH", "CH3COO- + H+ = CH3COOH", 3.0)];
        let r = solve(&s);
        assert_eq!(r.status, Status::Verified, "{:?}", r.warnings);
        // Con log K = 3: x² = 10⁻³·(0,1 − x).
        let x = (-1e-3 + (1e-6_f64 + 4e-4).sqrt()) / 2.0;
        assert!((r.value.unwrap().ph + x.log10()).abs() < 1e-4);

        // Un componente de verdad nuevo avisa hasta que tiene concentración.
        s.custom = vec![own("CuLig+", "Cu+2 + Lig- = CuLig+", 6.0)];
        assert_eq!(codes(&solve(&s)), ["new_component"]);
        s.inputs.push(crate::system::Input {
            name: "Lig-".into(),
            total: 1e-3,
        });
        s.ph = Ph::Fixed(5.0);
        assert!(!codes(&solve(&s)).contains(&"new_component"));
    }

    #[test]
    fn status_and_warnings() {
        let mut s = System::with(&[("CH3COOH", 0.1)]);
        let r = solve(&s);
        assert_eq!(r.status, Status::Verified, "{:?}", r.warnings);
        let e = r.value.unwrap();
        assert!(e
            .constants
            .iter()
            .any(|c| c.name == "H(Acetate)" && !c.source.is_empty()));
        s.ph = Ph::Fixed(5.0);
        let r = solve(&s);
        assert_eq!(codes(&r), ["charge"]);
        // Añadir lo que propone el aviso lo resuelve.
        let q = -r.value.as_ref().unwrap().charge;
        s.inputs.push(crate::system::Input {
            name: "Na+".into(),
            total: q,
        });
        let r = solve(&s);
        // Queda un resto porque el sodio cambia también la fuerza iónica.
        assert!(r.value.unwrap().charge.abs() < 0.1 * q);
        let r = solve(&System::with(&[("AgNO3", 0.01), ("NaCl", 0.01)]));
        assert_eq!(codes(&r), ["oversaturated"]);
        let r = solve(&System::with(&[("NaCl", 1.0)]));
        assert!(codes(&r).contains(&"ionic_range") && codes(&r).contains(&"density"));
        let mut s = System::with(&[("ZnCl2", 1e-3), ("Na2H2C10H12N2O8", 1e-3)]);
        s.celsius = 40.0;
        assert_eq!(solve(&s).status, Status::Verified);
        let r = solve(&System {
            celsius: 40.0,
            ..System::with(&[("CdCl2", 1e-3), ("NTA", 1e-3)])
        });
        assert_eq!(r.status, Status::NoSolution);
        assert!(r.value.is_none() && codes(&r) == ["unknown"]);
    }
}
