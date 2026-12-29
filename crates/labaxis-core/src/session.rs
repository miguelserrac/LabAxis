//! Órdenes sobre el documento, con deshacer y rehacer. La ventana y el servidor
//! MCP envían las mismas.

use crate::document::{
    CalcSection, Diagrams, Document, KineticsSection, Module, PlotView, ThermoSection,
    TitrationSection,
};
use labaxis_chem::Msg;
use labaxis_solve::system::System;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

/// Cambio del documento. Cada una sustituye una parte completa, y su inversa es
/// la misma orden con lo que había antes.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Title(String),
    Notes(String),
    Module(Module),
    System(System),
    Diagrams(Diagrams),
    Titration(TitrationSection),
    Kinetics(KineticsSection),
    Thermo(ThermoSection),
    Calc(CalcSection),
    View(Module, PlotView),
    Document(Box<Document>),
    Batch(Vec<Command>),
}

impl Command {
    /// Aplica la orden y devuelve la que la deshace.
    fn apply(self, d: &mut Document) -> Command {
        use std::mem::replace;
        match self {
            Command::Title(x) => Command::Title(replace(&mut d.title, x)),
            Command::Notes(x) => Command::Notes(replace(&mut d.notes, x)),
            Command::Module(x) => Command::Module(replace(&mut d.module, x)),
            Command::System(x) => Command::System(replace(&mut d.system, x)),
            Command::Diagrams(x) => Command::Diagrams(replace(&mut d.diagrams, x)),
            Command::Titration(x) => Command::Titration(replace(&mut d.titration, x)),
            Command::Kinetics(x) => Command::Kinetics(replace(&mut d.kinetics, x)),
            Command::Thermo(x) => Command::Thermo(replace(&mut d.thermo, x)),
            Command::Calc(x) => Command::Calc(replace(&mut d.calc, x)),
            Command::View(m, x) => {
                let old = d.view(m);
                if x == PlotView::default() {
                    d.views.remove(&m);
                } else {
                    d.views.insert(m, x);
                }
                Command::View(m, old)
            }
            Command::Document(x) => Command::Document(Box::new(replace(d, *x))),
            Command::Batch(list) => {
                let mut back: Vec<Command> = list.into_iter().map(|c| c.apply(d)).collect();
                back.reverse();
                Command::Batch(back)
            }
        }
    }

    /// Solo cambia lo que se mira: no entra en el historial.
    fn is_view(&self) -> bool {
        match self {
            Command::Module(_) | Command::View(..) => true,
            Command::Batch(l) => l.iter().all(Command::is_view),
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
struct Step {
    label: Msg,
    inverse: Command,
    /// Cambios seguidos con la misma clave forman un solo paso.
    key: String,
    at: Instant,
}

const MAX_STEPS: usize = 300;
/// Tiempo en el que dos cambios del mismo campo se unen.
const MERGE: Duration = Duration::from_millis(1200);

/// Versión que no se repite, tampoco entre proyectos distintos.
fn next() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// Documento abierto con su historial.
#[derive(Clone, Debug, Default)]
pub struct Session {
    doc: Arc<Document>,
    saved: Arc<Document>,
    pub path: Option<PathBuf>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    revision: u64,
}

impl Session {
    pub fn new(doc: Document) -> Session {
        let doc = Arc::new(doc);
        Session {
            saved: doc.clone(),
            doc,
            revision: next(),
            ..Default::default()
        }
    }

    pub fn doc(&self) -> &Arc<Document> {
        &self.doc
    }

    /// Cambia con cada modificación del documento.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Hay cambios sin guardar. La vista no cuenta.
    pub fn is_dirty(&self) -> bool {
        if Arc::ptr_eq(&self.doc, &self.saved) {
            return false;
        }
        let bare = |d: &Document| Document {
            views: Default::default(),
            module: Module::default(),
            ..d.clone()
        };
        bare(&self.doc) != bare(&self.saved)
    }

    pub fn mark_saved(&mut self, path: Option<PathBuf>) {
        self.saved = self.doc.clone();
        if path.is_some() {
            self.path = path;
        }
    }

    /// Marca el trabajo como pendiente de guardar, como al recuperarlo.
    pub fn mark_unsaved(&mut self) {
        self.saved = Arc::default();
    }

    /// Nombre visible: título o archivo.
    pub fn name(&self) -> Option<String> {
        if !self.doc.title.trim().is_empty() {
            return Some(self.doc.title.trim().to_owned());
        }
        let f = self.path.as_ref()?.file_stem()?;
        Some(f.to_string_lossy().into_owned())
    }

    /// Ejecuta una orden como un paso propio del historial.
    pub fn execute(&mut self, c: Command, label: Msg) -> bool {
        self.run(c, label, String::new())
    }

    /// Igual, pero se une al paso anterior si es del mismo campo y reciente.
    pub fn edit(&mut self, c: Command, label: Msg, key: &str) -> bool {
        self.run(c, label, key.to_owned())
    }

    /// Devuelve `false` si la orden no cambia nada.
    fn run(&mut self, c: Command, label: Msg, key: String) -> bool {
        let view = c.is_view();
        let mut d = (*self.doc).clone();
        let inverse = c.apply(&mut d);
        if d == *self.doc {
            return false;
        }
        self.doc = Arc::new(d);
        self.revision = next();
        if view {
            return true;
        }
        self.redo.clear();
        let now = Instant::now();
        if let Some(last) = self.undo.last_mut() {
            if !key.is_empty() && last.key == key && now - last.at < MERGE {
                last.at = now;
                return true;
            }
        }
        self.undo.push(Step {
            label,
            inverse,
            key,
            at: now,
        });
        if self.undo.len() > MAX_STEPS {
            self.undo.remove(0);
        }
        true
    }

    /// Cierra el paso en curso: el siguiente cambio será otro.
    pub fn seal(&mut self) {
        if let Some(s) = self.undo.last_mut() {
            s.key.clear();
        }
    }

    pub fn undo(&mut self) -> Option<Msg> {
        let s = self.undo.pop()?;
        self.step(s, true)
    }

    pub fn redo(&mut self) -> Option<Msg> {
        let s = self.redo.pop()?;
        self.step(s, false)
    }

    fn step(&mut self, s: Step, undo: bool) -> Option<Msg> {
        let mut d = (*self.doc).clone();
        let inverse = s.inverse.apply(&mut d);
        self.doc = Arc::new(d);
        self.revision = next();
        let back = Step {
            label: s.label.clone(),
            inverse,
            key: String::new(),
            at: s.at,
        };
        if undo {
            self.redo.push(back);
        } else {
            self.undo.push(back);
        }
        Some(s.label)
    }

    pub fn can_undo(&self) -> Option<&Msg> {
        self.undo.last().map(|s| &s.label)
    }

    pub fn can_redo(&self) -> Option<&Msg> {
        self.redo.last().map(|s| &s.label)
    }

    /// Pasos del historial, del más antiguo al más reciente.
    pub fn history(&self) -> impl Iterator<Item = &Msg> {
        self.undo.iter().map(|s| &s.label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> Msg {
        Msg::new(s, s, s)
    }

    #[test]
    fn every_command_can_be_undone() {
        let start = Document {
            title: "a".into(),
            ..Default::default()
        };
        let mut s = Session::new(start.clone());
        let mut k = start.kinetics.clone();
        k.setup.reactions = "A -> B ; k".into();
        let list = vec![
            Command::Title("b".into()),
            Command::Notes("n".into()),
            Command::System(System::with(&[("NaCl", 0.1)])),
            Command::Kinetics(k),
            Command::Batch(vec![
                Command::Title("c".into()),
                Command::Title("d".into()),
                Command::Module(Module::Calc),
            ]),
            Command::Document(Box::default()),
        ];
        let mut seen = vec![(**s.doc()).clone()];
        for c in list {
            assert!(s.execute(c, m("x")));
            seen.push((**s.doc()).clone());
        }
        assert!(s.is_dirty());
        let last = seen.len() - 1;
        for i in (0..last).rev() {
            assert!(s.undo().is_some());
            assert_eq!(**s.doc(), seen[i]);
        }
        assert!(s.undo().is_none() && !s.is_dirty());
        for want in &seen[1..] {
            s.redo().unwrap();
            assert_eq!(**s.doc(), *want);
        }
    }

    #[test]
    fn edits_merge_and_views_stay_out_of_history() {
        let mut s = Session::default();
        s.edit(Command::Title("a".into()), m("t"), "title");
        s.edit(Command::Title("ab".into()), m("t"), "title");
        assert_eq!(s.history().count(), 1);
        s.seal();
        s.edit(Command::Title("abc".into()), m("t"), "title");
        assert_eq!(s.history().count(), 2);
        assert!(!s.execute(Command::Title("abc".into()), m("t")));
        s.mark_saved(None);
        let v = PlotView {
            x: Some([0.0, 1.0]),
            ..Default::default()
        };
        assert!(s.execute(Command::View(Module::Calc, v), m("v")));
        assert!(s.history().count() == 2 && !s.is_dirty());
        s.undo();
        assert_eq!(s.doc().title, "ab");
        assert_eq!(s.can_redo().unwrap().code, "t");
    }
}
