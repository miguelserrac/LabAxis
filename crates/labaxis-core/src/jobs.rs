//! Cálculos de cada módulo. Cada uno lleva sus propios datos de entrada: su
//! resultado vale mientras el documento pida exactamente el mismo cálculo.

use crate::{
    calc::{self, CalcResult},
    document::{CalcSection, DiagramKind, Document, Module, ThermoKind},
};
use labaxis_chem::Msg;
use labaxis_solve::{
    build::Constant,
    diagram::{self, Cancel, Curves, Diagram},
    fitting::{self, Experiment, FitReport, KineticParam, TitrationData},
    kinetics::{self, Course, Kinetics},
    pourbaix::{self, Map, Pourbaix},
    report::{self, Checked, Equilibrium, Status},
    system::System,
    thermo::{self, Temperatures, VantHoff},
    titration::{self, Curve, Titration},
};
use std::{collections::BTreeMap, sync::Arc};

/// Lugar que ocupa cada resultado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    Equilibrium,
    Curves,
    Pourbaix,
    Titration,
    TitrationFit,
    Course,
    KineticFit,
    Reaction,
    Temperatures,
    ThermoFit,
    Calc,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Equilibrium(System),
    Curves(System, Diagram),
    Pourbaix(System, Pourbaix),
    Titration(System, Titration),
    TitrationFit(System, Titration, TitrationData),
    Course(Kinetics),
    KineticFit(Kinetics, Vec<Experiment>, Vec<KineticParam>),
    Reaction(String),
    Temperatures(VantHoff),
    ThermoFit(Vec<[f64; 2]>, bool),
    Calc(CalcSection),
}

#[derive(Clone, Debug)]
pub enum Outcome {
    Equilibrium(Checked<Equilibrium>),
    Curves(Checked<Curves>),
    Pourbaix(Checked<Map>),
    Titration(Checked<Curve>),
    Fit(Checked<FitReport>),
    Course(Checked<Course>),
    Reaction(Checked<thermo::Reaction>),
    Temperatures(Checked<Temperatures>),
    Calc(Checked<CalcResult>),
}

macro_rules! each {
    ($o:expr, $c:ident => $e:expr) => {
        match $o {
            Outcome::Equilibrium($c) => $e,
            Outcome::Curves($c) => $e,
            Outcome::Pourbaix($c) => $e,
            Outcome::Titration($c) => $e,
            Outcome::Fit($c) => $e,
            Outcome::Course($c) => $e,
            Outcome::Reaction($c) => $e,
            Outcome::Temperatures($c) => $e,
            Outcome::Calc($c) => $e,
        }
    };
}

impl Outcome {
    pub fn status(&self) -> Status {
        each!(self, c => c.status)
    }

    pub fn warnings(&self) -> &[Msg] {
        each!(self, c => &c.warnings)
    }

    pub fn notes(&self) -> &[Msg] {
        each!(self, c => &c.notes)
    }

    /// Constantes de equilibrio que han intervenido.
    pub fn constants(&self) -> &[Constant] {
        match self {
            Outcome::Equilibrium(c) => c.value.as_ref().map(|v| &v.constants[..]),
            Outcome::Curves(c) => c.value.as_ref().map(|v| &v.constants[..]),
            Outcome::Pourbaix(c) => c.value.as_ref().map(|v| &v.constants[..]),
            Outcome::Titration(c) => c.value.as_ref().map(|v| &v.constants[..]),
            Outcome::Reaction(c) => c.value.as_ref().map(|v| &v.constants[..]),
            _ => None,
        }
        .unwrap_or_default()
    }

    pub fn is_cancelled(&self) -> bool {
        self.warnings().iter().any(|w| w.code == "cancelled")
    }
}

/// Resultados de un módulo.
pub type Results = BTreeMap<Slot, Arc<Outcome>>;

impl Job {
    /// Lo que necesita el módulo `m` tal como está el documento.
    pub fn of(d: &Document, m: Module) -> Vec<Job> {
        let s = || d.system.clone();
        match m {
            Module::Equilibrium => vec![Job::Equilibrium(s())],
            Module::Diagrams => vec![match d.diagrams.kind {
                DiagramKind::Curves => Job::Curves(s(), d.diagrams.curves.clone()),
                DiagramKind::Pourbaix => Job::Pourbaix(s(), d.diagrams.pourbaix.clone()),
            }],
            Module::Titration => {
                let t = &d.titration;
                let mut v = vec![Job::Titration(s(), t.setup.clone())];
                if !t.data.v.is_empty() && !t.data.params.is_empty() {
                    v.push(Job::TitrationFit(s(), t.setup.clone(), t.data.clone()));
                }
                v
            }
            Module::Kinetics => {
                let k = &d.kinetics;
                let mut v = vec![Job::Course(k.setup.clone())];
                if !k.data.is_empty() && !k.params.is_empty() {
                    let (data, params) = (k.data.clone(), k.params.clone());
                    v.push(Job::KineticFit(k.setup.clone(), data, params));
                }
                v
            }
            Module::Thermo => {
                let t = &d.thermo;
                vec![match t.kind {
                    ThermoKind::Reaction => Job::Reaction(t.equation.clone()),
                    ThermoKind::Curve => Job::Temperatures(t.curve.clone()),
                    ThermoKind::Fit => Job::ThermoFit(t.data.clone(), t.with_dcp),
                }]
            }
            Module::Calc => vec![Job::Calc(d.calc.clone())],
        }
    }

    pub fn slot(&self) -> Slot {
        match self {
            Job::Equilibrium(..) => Slot::Equilibrium,
            Job::Curves(..) => Slot::Curves,
            Job::Pourbaix(..) => Slot::Pourbaix,
            Job::Titration(..) => Slot::Titration,
            Job::TitrationFit(..) => Slot::TitrationFit,
            Job::Course(..) => Slot::Course,
            Job::KineticFit(..) => Slot::KineticFit,
            Job::Reaction(..) => Slot::Reaction,
            Job::Temperatures(..) => Slot::Temperatures,
            Job::ThermoFit(..) => Slot::ThermoFit,
            Job::Calc(..) => Slot::Calc,
        }
    }

    pub fn run(&self, cancel: Cancel) -> Outcome {
        match self {
            Job::Equilibrium(s) => Outcome::Equilibrium(report::solve(s)),
            Job::Curves(s, d) => Outcome::Curves(diagram::compute(s, d, cancel)),
            Job::Pourbaix(s, d) => Outcome::Pourbaix(pourbaix::compute(s, d, cancel)),
            Job::Titration(s, t) => Outcome::Titration(titration::simulate(s, t, cancel)),
            Job::TitrationFit(s, t, d) => Outcome::Fit(fitting::fit_titration(s, t, d, cancel)),
            Job::Course(k) => Outcome::Course(kinetics::simulate(k, cancel)),
            Job::KineticFit(k, d, p) => Outcome::Fit(fitting::fit_kinetics(k, d, p, cancel)),
            Job::Reaction(e) => Outcome::Reaction(thermo::reaction(e)),
            Job::Temperatures(v) => Outcome::Temperatures(thermo::curve(v)),
            Job::ThermoFit(d, dcp) => {
                let (t, k): (Vec<f64>, Vec<f64>) = d.iter().map(|p| (p[0], p[1])).unzip();
                Outcome::Fit(thermo::fit_temperatures(&t, &k, *dcp))
            }
            Job::Calc(c) => Outcome::Calc(calc::run(c)),
        }
    }
}

/// Calcula de una vez todo lo que muestra un módulo.
pub fn run_all(d: &Document, m: Module, cancel: Cancel) -> Results {
    Job::of(d, m)
        .into_iter()
        .map(|j| (j.slot(), Arc::new(j.run(cancel))))
        .collect()
}

/// Peor estado de un conjunto de resultados.
pub fn status(r: &Results) -> Option<Status> {
    let rank = |s: &Status| match s {
        Status::Verified => 0,
        Status::Warnings => 1,
        Status::NoSolution => 2,
    };
    r.values().map(|o| o.status()).max_by_key(rank)
}

/// Constantes usadas en un conjunto de resultados, sin repetir.
pub fn constants(r: &Results) -> Vec<Constant> {
    let mut v: Vec<Constant> = Vec::new();
    for c in r.values().flat_map(|o| o.constants()) {
        if !v.iter().any(|x| x.name == c.name && x.kind == c.kind) {
            v.push(c.clone());
        }
    }
    v
}

/// Avisos y notas de un conjunto de resultados, sin repetir.
pub fn messages(r: &Results) -> (Vec<Msg>, Vec<Msg>) {
    let (mut w, mut n): (Vec<Msg>, Vec<Msg>) = Default::default();
    for o in r.values() {
        for m in o.warnings() {
            if !w.contains(m) {
                w.push(m.clone());
            }
        }
        for m in o.notes() {
            if !n.contains(m) {
                n.push(m.clone());
            }
        }
    }
    (w, n)
}
