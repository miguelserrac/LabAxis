//! Cancelación y límite de tiempo de un cálculo.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default)]
pub struct Control {
    flag: Arc<AtomicBool>,
    end: Option<Instant>,
}

impl Control {
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    /// La misma cancelación con un límite de tiempo. No alarga el que ya tenga.
    pub fn limited(&self, d: Duration) -> Control {
        let end = Instant::now() + d;
        Control {
            flag: self.flag.clone(),
            end: Some(self.end.map_or(end, |e| e.min(end))),
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed) || self.is_late()
    }

    pub fn is_late(&self) -> bool {
        self.end.is_some_and(|e| Instant::now() >= e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_by_order_or_by_time() {
        let c = Control::default();
        let late = c.limited(Duration::ZERO);
        assert!(late.is_cancelled() && late.is_late() && !c.is_cancelled());
        assert!(late.limited(Duration::from_secs(60)).is_late());
        let l = c.limited(Duration::from_secs(60));
        assert!(!l.is_cancelled());
        c.cancel();
        assert!(l.is_cancelled() && !l.is_late());
    }
}
