//! Estado que comparten la ventana y el servidor MCP.

use labaxis_core::{
    jobs::{Job, Outcome, Results, Slot},
    Document, Module, Session,
};
use parking_lot::Mutex;
use std::{
    collections::{HashMap, VecDeque},
    net::SocketAddr,
    sync::Arc,
};

/// La ventana y las herramientas trabajan sobre la misma sesión.
pub struct Hub {
    pub session: Mutex<Session>,
    /// Último cálculo de cada clase con los datos de los que sale.
    cache: Mutex<HashMap<Slot, (Job, Arc<Outcome>)>>,
    /// Estado del servidor, para mostrarlo en la ventana.
    pub server: Mutex<ServerState>,
    /// Últimas llamadas de los clientes, de la más antigua a la más reciente.
    pub log: Mutex<VecDeque<LogEntry>>,
    /// Lo que la ventana debe hacer en el siguiente fotograma.
    pub requests: Mutex<Vec<Request>>,
    /// Pide a la ventana que vuelva a dibujar.
    pub repaint: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ServerState {
    #[default]
    Off,
    Running(SocketAddr),
    /// Otro programa, a menudo otra ventana de LabAxis, usa el puerto.
    PortTaken(u16),
    Failed(String),
}

/// Petición de un cliente externo que solo puede atender la ventana.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Avisa de un cambio hecho por un cliente, con el paso del historial que lo
    /// deshace si lo tiene.
    Notice { text: String, step: Option<u64> },
}

/// Llamada registrada de un cliente externo.
#[derive(Clone, Debug)]
pub struct LogEntry {
    /// Hora UTC, `HH:MM:SS`.
    pub time: String,
    pub tool: String,
    pub detail: String,
    pub ok: bool,
    pub ms: u64,
}

/// Llamadas que conserva el registro.
pub const MAX_LOG: usize = 500;

impl Hub {
    pub fn new(repaint: Arc<dyn Fn() + Send + Sync>) -> Hub {
        Hub {
            session: Mutex::default(),
            cache: Mutex::default(),
            server: Mutex::default(),
            log: Mutex::default(),
            requests: Mutex::default(),
            repaint,
        }
    }

    pub fn ask(&self, r: Request) {
        let mut q = self.requests.lock();
        // Sin ventana que las atienda no se acumulan.
        if q.len() < 100 {
            q.push(r);
        }
    }

    pub fn record(&self, e: LogEntry) {
        let mut log = self.log.lock();
        if log.len() >= MAX_LOG {
            log.pop_front();
        }
        log.push_back(e);
    }

    /// Resultado de un cálculo si es exactamente el último de su clase.
    pub fn cached(&self, j: &Job) -> Option<Arc<Outcome>> {
        let c = self.cache.lock();
        let (k, o) = c.get(&j.slot())?;
        (k == j).then(|| o.clone())
    }

    /// Guarda un resultado, salvo que el cálculo se interrumpiera.
    pub fn store(&self, j: Job, o: Arc<Outcome>) {
        if !o.is_cancelled() {
            self.cache.lock().insert(j.slot(), (j, o));
        }
    }

    /// Resultados de un módulo; calcula solo lo que falta.
    pub fn solve(&self, d: &Document, m: Module, cancel: &dyn Fn() -> bool) -> Results {
        let run = |j: Job| {
            let o = self.cached(&j).unwrap_or_else(|| {
                let o = Arc::new(j.run(cancel));
                self.store(j.clone(), o.clone());
                o
            });
            (j.slot(), o)
        };
        Job::of(d, m).into_iter().map(run).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use labaxis_core::{examples, Lang};

    #[test]
    fn results_belong_to_their_inputs() {
        let h = Hub::new(Arc::new(|| {}));
        let mut d = examples::find("acetic_acid").unwrap().build(Lang::Es);
        let a = h.solve(&d, d.module, &|| false);
        let again = h.solve(&d, d.module, &|| false);
        assert!(Arc::ptr_eq(
            &a[&Slot::Equilibrium],
            &again[&Slot::Equilibrium]
        ));
        // Otro documento no puede heredar un resultado antiguo.
        d.system.celsius = 30.0;
        let j = &Job::of(&d, d.module)[0];
        assert!(h.cached(j).is_none());
        let b = h.solve(&d, d.module, &|| false);
        assert!(!Arc::ptr_eq(&a[&Slot::Equilibrium], &b[&Slot::Equilibrium]));
    }
}
