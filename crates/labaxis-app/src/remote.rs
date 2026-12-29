//! Lo que el servidor MCP pide a la aplicación: imágenes e informes.

use crate::{app::App, export, theme::Accent};
use labaxis_core::{jobs::Results, Document, Lang, Module};
use labaxis_mcp::{Host, McpServer, ServerState, Shot};
use parking_lot::Mutex;
use std::sync::Arc;

/// Aspecto de la ventana que ven los hilos del servidor.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub lang: Lang,
    pub dark: bool,
    pub accent: Accent,
}

pub struct Remote(pub Arc<Mutex<Look>>);

impl Remote {
    fn picture(&self, s: &Shot) -> export::Picture {
        let l = *self.0.lock();
        export::Picture {
            size: s.size.map(|x| x as f32),
            scale: s.scale,
            dark: s.dark.unwrap_or(l.dark),
            transparent: s.transparent,
            lang: s.lang.unwrap_or(l.lang),
            accent: l.accent,
        }
    }
}

impl Host for Remote {
    fn png(
        &self,
        d: &Document,
        m: Module,
        r: &Results,
        s: &Shot,
    ) -> Result<(Vec<u8>, [u32; 2]), String> {
        let i = export::image(d, m, r, &self.picture(s))?;
        Ok((i.png()?, [i.width, i.height]))
    }

    fn svg(&self, d: &Document, m: Module, r: &Results, s: &Shot) -> Result<String, String> {
        export::svg(d, m, r, &self.picture(s))
            .ok_or_else(|| "This module has no plot; use export_data or export_report.".into())
    }

    fn report(&self, d: &Document, m: Module, r: &Results, lang: Option<Lang>) -> String {
        export::report(d, m, r, lang.unwrap_or(self.lang()))
    }

    fn lang(&self) -> Lang {
        self.0.lock().lang
    }
}

impl App {
    /// Detiene el servidor y lo pone en marcha con la configuración actual.
    pub fn restart_server(&mut self) {
        // El anterior debe soltar el puerto antes de abrir el nuevo.
        self.server = None;
        let mut state = ServerState::Off;
        if self.mcp.enabled {
            let host = Arc::new(Remote(self.look.clone()));
            state = match McpServer::start(&self.mcp, self.hub.clone(), host) {
                Ok(s) => {
                    let a = s.addr();
                    self.server = Some(s);
                    ServerState::Running(a)
                }
                Err(e) => e,
            };
        }
        *self.hub.server.lock() = state;
    }
}
