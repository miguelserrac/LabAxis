//! Configuración persistente del servidor, compartida con el puente stdio.

use labaxis_core::{project::write_atomic, Msg};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 47861;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpConfig {
    pub enabled: bool,
    pub port: u16,
    /// Token Bearer; vacío equivale a no exigir autenticación.
    pub token: String,
    /// Carpetas en las que pueden leer y escribir los clientes; vacío admite
    /// cualquier ruta local.
    pub folders: Vec<PathBuf>,
    /// El archivo guardado no se entiende.
    #[serde(skip)]
    pub damaged: bool,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            port: DEFAULT_PORT,
            token: String::new(),
            folders: Vec::new(),
            damaged: false,
        }
    }
}

/// Carpeta de configuración del usuario para LabAxis.
pub fn config_dir() -> PathBuf {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    var("LABAXIS_CONFIG_DIR").unwrap_or_else(|| {
        var("APPDATA")
            .or_else(|| var("XDG_CONFIG_HOME"))
            .or_else(|| var("HOME").map(|h| h.join(".config")))
            .unwrap_or_else(std::env::temp_dir)
            .join("LabAxis")
    })
}

impl McpConfig {
    fn path() -> PathBuf {
        config_dir().join("mcp.json")
    }

    /// Lee la configuración guardada; si no hay, usa los valores por defecto.
    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    fn load_from(p: &Path) -> Self {
        // Sin saber qué token y qué carpetas se habían puesto, no se abre.
        let closed = || Self {
            enabled: false,
            damaged: true,
            ..Self::default()
        };
        match std::fs::read(p) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|_| closed()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(_) => closed(),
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

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }

    /// Fragmento de configuración para clientes con transporte HTTP.
    pub fn http_snippet(&self) -> String {
        let mut server = serde_json::json!({ "type": "http", "url": self.url() });
        if !self.token.is_empty() {
            server["headers"] =
                serde_json::json!({ "Authorization": format!("Bearer {}", self.token) });
        }
        pretty(server)
    }

    /// Fragmento de configuración para clientes con transporte stdio.
    pub fn stdio_snippet(&self, bridge: &std::path::Path) -> String {
        pretty(serde_json::json!({ "command": bridge.to_string_lossy(), "args": [] }))
    }
}

fn pretty(server: serde_json::Value) -> String {
    let v = serde_json::json!({ "mcpServers": { "labaxis": server } });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_closes_the_server() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("mcp.json");
        assert_eq!(McpConfig::load_from(&p), McpConfig::default());
        let c = McpConfig {
            token: "x".into(),
            ..Default::default()
        };
        let text = serde_json::to_string(&c).unwrap();
        std::fs::write(&p, &text).unwrap();
        assert_eq!(McpConfig::load_from(&p), c);
        for bad in [&text[..text.len() - 3], &text.replace("47861", "478610")] {
            std::fs::write(&p, bad).unwrap();
            let c = McpConfig::load_from(&p);
            assert!(!c.enabled && c.damaged, "{bad}");
        }
    }
}
