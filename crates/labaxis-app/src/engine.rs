//! Cálculos en segundo plano del módulo a la vista.
//!
//! Un resultado solo se muestra si sale exactamente de los datos que tiene el
//! documento en ese momento.

use labaxis_core::{
    jobs::{Job, Outcome, Results},
    Document, Msg,
};
use labaxis_mcp::Hub;
use labaxis_solve::report::Checked;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

/// Tiempo que sigue a la vista lo anterior mientras se recalcula, para que no
/// parpadee.
const GRACE: Duration = Duration::from_millis(250);

struct Running {
    jobs: Vec<Job>,
    cancel: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

#[derive(Default)]
pub struct Engine {
    revision: Option<u64>,
    jobs: Vec<Job>,
    results: Results,
    /// Cambia cuando cambian los resultados.
    pub generation: u64,
    fresh: bool,
    running: Option<Running>,
    /// Momento en que los resultados dejaron de valer.
    stale: Option<Instant>,
}

impl Engine {
    /// Pone al día los resultados y lanza lo que falte.
    pub fn update(&mut self, hub: &Arc<Hub>, doc: &Arc<Document>, revision: u64) {
        if self.revision != Some(revision) {
            self.revision = Some(revision);
            let jobs = Job::of(doc, doc.module);
            if jobs != self.jobs {
                self.jobs = jobs;
                self.fresh = false;
                self.stale.get_or_insert_with(Instant::now);
            }
        }
        if self.fresh {
            return;
        }
        let found: Vec<_> = self.jobs.iter().map(|j| hub.cached(j)).collect();
        if found.iter().all(Option::is_some) {
            let all = self.jobs.iter().zip(found);
            self.results = all.filter_map(|(j, o)| Some((j.slot(), o?))).collect();
            self.generation += 1;
            self.fresh = true;
            self.stale = None;
            self.stop();
            return;
        }
        if let Some(r) = self.running.as_ref().filter(|r| r.jobs == self.jobs) {
            if r.thread.is_finished() {
                // Un cliente MCP ha calculado otra cosa de la misma clase antes de
                // que se recogiera el resultado. En el siguiente fotograma se
                // vuelve a mirar y, si falta, a calcular.
                self.running = None;
                (hub.repaint)();
            }
            return;
        }
        self.stop();
        let cancel = Arc::new(AtomicBool::new(false));
        let missing: Vec<Job> = self
            .jobs
            .iter()
            .zip(&found)
            .filter(|(_, o)| o.is_none())
            .map(|(j, _)| j.clone())
            .collect();
        let (hub, stop) = (hub.clone(), cancel.clone());
        let work = move || {
            for j in missing {
                let end = || stop.load(Ordering::Relaxed);
                let run = std::panic::AssertUnwindSafe(|| j.run(&end));
                // Un fallo interno se cuenta como falta de solución.
                let o = std::panic::catch_unwind(run)
                    .unwrap_or_else(|_| Outcome::Calc(Checked::failed(internal())));
                if end() {
                    return;
                }
                hub.store(j, Arc::new(o));
                (hub.repaint)();
            }
        };
        // Las pilas por defecto de Windows son pequeñas para el solucionador.
        let t = std::thread::Builder::new().stack_size(8 << 20);
        let t = t.name("labaxis-calc".into()).spawn(work);
        self.running = t.ok().map(|thread| Running {
            jobs: self.jobs.clone(),
            cancel,
            thread,
        });
    }

    fn stop(&mut self) {
        if let Some(r) = self.running.take() {
            r.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn busy(&self) -> bool {
        !self.fresh
    }

    /// Resultados que se pueden mostrar; `None` mientras se calculan.
    pub fn shown(&self) -> Option<&Results> {
        let recent = self.stale.is_some_and(|t| t.elapsed() < GRACE);
        (self.fresh || recent && !self.results.is_empty()).then_some(&self.results)
    }

    /// Resultados del documento actual, nunca los anteriores.
    pub fn exact(&self) -> Option<&Results> {
        self.fresh.then_some(&self.results)
    }

    /// Cuánto falta para retirar lo anterior.
    pub fn wait(&self) -> Option<Duration> {
        self.stale.map(|t| GRACE.saturating_sub(t.elapsed()))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn internal() -> Msg {
    Msg::new(
        "internal",
        "Error interno durante el cálculo. Guarda el proyecto y comunícalo en GitHub con esos datos.",
        "Internal error during the calculation. Save the project and report it on GitHub with that data.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use labaxis_core::{examples, Command, Lang, Session};

    fn settle(e: &mut Engine, hub: &Arc<Hub>, s: &Session) {
        let end = Instant::now() + Duration::from_secs(60);
        while e.busy() {
            assert!(Instant::now() < end);
            e.update(hub, s.doc(), s.revision());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_lost_result_is_calculated_again() {
        let hub = Arc::new(Hub::new(Arc::new(|| {})));
        let d = examples::find("acetic_acid").unwrap().build(Lang::Es);
        let s = Session::new(d.clone());
        let mut e = Engine::default();
        e.update(&hub, s.doc(), s.revision());
        while !e.running.as_ref().unwrap().thread.is_finished() {
            std::thread::sleep(Duration::from_millis(1));
        }
        // Un cliente MCP ocupa el sitio antes del siguiente fotograma.
        let mut other = d;
        other.system.celsius = 40.0;
        hub.solve(&other, other.module, &|| false);
        settle(&mut e, &hub, &s);
        assert!(e.exact().is_some());
    }

    #[test]
    fn only_the_current_document_is_shown() {
        let hub = Arc::new(Hub::new(Arc::new(|| {})));
        let d = examples::find("acetic_acid").unwrap().build(Lang::Es);
        let mut s = Session::new(d);
        let mut e = Engine::default();
        settle(&mut e, &hub, &s);
        let ph = |e: &Engine| match &**e.exact().unwrap().values().next().unwrap() {
            Outcome::Equilibrium(c) => c.value.as_ref().unwrap().ph,
            _ => panic!(),
        };
        let first = ph(&e);
        // Varios cambios seguidos: solo vale el último.
        for t in [0.2, 0.3, 1e-4] {
            let mut y = s.doc().system.clone();
            y.inputs[0].total = t;
            s.execute(Command::System(y), Msg::new("", "", ""));
            e.update(&hub, s.doc(), s.revision());
            assert!(e.busy() && e.exact().is_none());
        }
        settle(&mut e, &hub, &s);
        assert!(ph(&e) > first + 0.5);
        // Un cambio de vista no obliga a recalcular.
        let g = e.generation;
        let v = labaxis_core::document::PlotView {
            legend: false,
            ..Default::default()
        };
        s.execute(Command::View(s.doc().module, v), Msg::new("", "", ""));
        e.update(&hub, s.doc(), s.revision());
        assert!(!e.busy() && e.generation == g);
    }
}
