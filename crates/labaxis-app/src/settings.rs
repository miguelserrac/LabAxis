//! Preferencias del usuario, independientes del proyecto.

use crate::theme::{Accent, DEFAULT_ACCENT};
use labaxis_core::{project::write_atomic, Lang, Msg};
use labaxis_mcp::config::config_dir;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuChoice {
    #[default]
    Low,
    High,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lang: Lang,
    pub dark: bool,
    pub accent: Accent,
    pub scale: f32,
    /// Tarjeta gráfica preferida; se aplica al reiniciar.
    pub gpu: GpuChoice,
    pub left: bool,
    pub right: bool,
    pub drawer: bool,
    /// Guarda una copia de recuperación cada pocos segundos.
    pub autosave: bool,
    pub recent: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: Lang::Es,
            dark: true,
            accent: DEFAULT_ACCENT,
            scale: 1.0,
            gpu: GpuChoice::Low,
            left: true,
            right: true,
            drawer: true,
            autosave: true,
            recent: Vec::new(),
        }
    }
}

impl Settings {
    fn path() -> PathBuf {
        config_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let s: Self = std::fs::read(Self::path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            scale: if s.scale.is_finite() {
                s.scale.clamp(0.7, 2.0)
            } else {
                1.0
            },
            ..s
        }
    }

    pub fn save(&self) -> Result<(), Msg> {
        // Si no se puede crear la carpeta, falla la escritura y se dice.
        let _ = std::fs::create_dir_all(config_dir());
        write_atomic(
            &Self::path(),
            &serde_json::to_vec_pretty(self).unwrap_or_default(),
        )
    }

    pub fn remember(&mut self, p: &Path) {
        self.recent.retain(|r| r != p);
        self.recent.insert(0, p.to_owned());
        self.recent.truncate(8);
    }
}
