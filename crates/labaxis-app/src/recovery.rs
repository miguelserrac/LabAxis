//! Copias de recuperación del trabajo sin guardar.
//!
//! Un proyecto con cambios mantiene bloqueado su archivo `.lock` mientras está
//! abierto; una copia cuyo bloqueo se puede tomar es de una ventana que se cerró
//! de golpe.

use labaxis_core::{project, Document, Session};
use labaxis_mcp::config::config_dir;
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const EVERY: Duration = Duration::from_secs(8);

fn folder() -> PathBuf {
    config_dir().join("recovery")
}

/// Copia de un proyecto abierto.
struct Copy {
    file: PathBuf,
    /// Mantiene el bloqueo hasta que termina el proceso.
    lock: Option<File>,
    last: Instant,
    saved: Option<Arc<Document>>,
}

impl Copy {
    fn new(dir: &Path) -> Option<Copy> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let base = dir.join(format!("{}-{stamp}", std::process::id()));
        let lock = File::create(base.with_extension("lock")).ok()?;
        lock.try_lock().ok()?;
        Some(Copy {
            file: base.with_extension(project::EXTENSION),
            lock: Some(lock),
            last: Instant::now(),
            saved: None,
        })
    }

    /// Guarda la copia si toca. Devuelve cuánto falta para la siguiente.
    fn tick(&mut self, doc: &Arc<Document>) -> Option<Duration> {
        if self.saved.as_ref().is_some_and(|s| Arc::ptr_eq(s, doc)) {
            return None;
        }
        let since = self.last.elapsed();
        if since < EVERY {
            return Some(EVERY - since);
        }
        self.last = Instant::now();
        self.saved = Some(doc.clone());
        let (doc, file) = (doc.clone(), self.file.clone());
        // Sin copia de recuperación se sigue pudiendo trabajar.
        std::thread::spawn(move || {
            let _ = project::save(&file, &doc);
            if !file.with_extension("lock").exists() {
                // Mientras se escribía, la copia dejó de hacer falta.
                let _ = std::fs::remove_file(&file);
            }
        });
        None
    }

    /// El trabajo está a salvo o ya no existe: la copia sobra.
    fn finish(mut self) {
        // Puede que nunca se escribiera.
        let _ = std::fs::remove_file(&self.file);
        self.lock = None;
        let _ = std::fs::remove_file(self.file.with_extension("lock"));
    }
}

/// Copia del proyecto de esta ventana.
pub struct Safety {
    dir: PathBuf,
    copy: Option<Copy>,
    lost: Vec<PathBuf>,
}

impl Safety {
    /// Busca las copias de ventanas que ya no existen.
    pub fn start() -> Option<Safety> {
        Safety::start_in(folder())
    }

    fn start_in(dir: PathBuf) -> Option<Safety> {
        std::fs::create_dir_all(&dir).ok()?;
        let mut lost = Vec::new();
        for e in std::fs::read_dir(&dir).ok()?.flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "lock") {
                continue;
            }
            let free = File::options()
                .write(true)
                .open(&p)
                .is_ok_and(|f| f.try_lock().is_ok());
            if free {
                let doc = p.with_extension(project::EXTENSION);
                if doc.exists() {
                    lost.push(doc);
                } else {
                    // Un cierre normal que no llegó a borrar su marca.
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        Some(Safety {
            dir,
            copy: None,
            lost,
        })
    }

    /// Siguiente copia perdida, si la hay.
    pub fn take_lost(&mut self) -> Option<PathBuf> {
        self.lost.pop()
    }

    /// Guarda la copia si toca, o la retira si ya no hace falta. Devuelve cuánto
    /// falta para la siguiente.
    pub fn tick(&mut self, s: &Session) -> Option<Duration> {
        if !s.is_dirty() {
            self.finish();
            return None;
        }
        if self.copy.is_none() {
            self.copy = Copy::new(&self.dir);
        }
        self.copy.as_mut()?.tick(s.doc())
    }

    /// Escribe una copia propia de un trabajo recuperado y solo entonces borra
    /// la antigua, que hasta ese momento es la única.
    pub fn adopt(&mut self, s: &Session, old: &Path) {
        self.finish();
        let Some(mut c) = Copy::new(&self.dir) else {
            return;
        };
        if project::save(&c.file, s.doc()).is_ok() {
            c.saved = Some(s.doc().clone());
            self.copy = Some(c);
            discard(old);
        } else {
            c.finish();
        }
    }

    /// Guarda ya una copia, para ofrecerla en el próximo arranque.
    pub fn keep(&mut self, s: &Session) {
        if s.is_dirty() {
            if let Some(c) = self.copy.take().or_else(|| Copy::new(&self.dir)) {
                // Si tampoco se puede escribir no queda nada más que hacer.
                let _ = project::save(&c.file, s.doc());
            }
        }
    }

    pub fn finish(&mut self) {
        if let Some(c) = self.copy.take() {
            c.finish();
        }
    }
}

/// Olvida una copia perdida.
pub fn discard(p: &Path) {
    // Si no se puede borrar, se volverá a ofrecer al arrancar.
    let _ = std::fs::remove_file(p);
    let _ = std::fs::remove_file(p.with_extension("lock"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use labaxis_core::{Command, Msg};

    #[test]
    fn work_survives_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let at = || Safety::start_in(dir.path().to_owned()).unwrap();
        let mut s = Session::default();
        let mut live = at();
        assert_eq!(live.tick(&s), None);
        s.execute(Command::Title("x".into()), Msg::new("t", "t", "t"));
        assert!(live.tick(&s).is_some());
        live.copy.as_mut().unwrap().last -= EVERY;
        assert_eq!(live.tick(&s), None);
        let end = Instant::now() + Duration::from_secs(20);
        while project::load(&live.copy.as_ref().unwrap().file).is_err() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        // Otra ventana no la ve mientras la primera sigue abierta.
        assert_eq!(at().take_lost(), None);
        // Cierre brusco: el sistema suelta el bloqueo y la copia se queda.
        drop(live);
        let mut next = at();
        let lost = next.take_lost().unwrap();
        assert_eq!(next.take_lost(), None);
        assert_eq!(project::load(&lost).unwrap().title, "x");
        let mut again = Session::new(project::load(&lost).unwrap());
        again.mark_unsaved();
        next.adopt(&again, &lost);
        assert!(!lost.exists() && next.copy.as_ref().unwrap().file.exists());
        next.finish();
        // Guardar el proyecto retira la copia.
        next.tick(&s);
        next.keep(&s);
        assert!(at().take_lost().is_some());
        let mut last = at();
        last.tick(&s);
        s.detach();
        last.tick(&s);
        assert!(last.copy.is_none());
    }
}
