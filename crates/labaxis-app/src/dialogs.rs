//! Diálogos modales.

use crate::{
    app::{App, Pending},
    export::{Draft, What},
    icons::Icon,
    settings::GpuChoice,
    theme::{self, Tokens, ACCENTS},
    widgets::{self, card, check, combo, field, section, segmented, Btn, Kind},
};
use egui::{
    vec2, Align, Color32, DragValue, Id, Label, Layout, Modal, RichText, ScrollArea, Sense, Stroke,
    TextEdit, Ui,
};
use labaxis_core::{
    document::{MAX_NOTES, MAX_TITLE},
    Command, Document, Lang, Msg,
};
use labaxis_mcp::{McpConfig, ServerState};
use std::path::PathBuf;

pub enum Dialog {
    Unsaved(Pending),
    Recover(PathBuf),
    Export(Draft),
    Settings,
    Shortcuts,
    /// Con las licencias a la vista.
    About(bool),
    Mcp(McpDraft),
    Project {
        title: String,
        notes: String,
        /// Título y notas al abrirlo.
        was: [String; 2],
    },
    /// El archivo del proyecto ha cambiado en el disco.
    Overwrite,
}

/// Configuración del servidor a medio editar.
pub struct McpDraft {
    config: McpConfig,
    folders: String,
    copied: Option<u8>,
}

impl Dialog {
    pub fn mcp(c: &McpConfig) -> Dialog {
        let list = c.folders.iter().map(|f| f.display().to_string());
        Dialog::Mcp(McpDraft {
            config: c.clone(),
            folders: list.collect::<Vec<_>>().join("\n"),
            copied: None,
        })
    }

    pub fn project(d: &Document) -> Dialog {
        Dialog::Project {
            title: d.title.clone(),
            notes: d.notes.clone(),
            was: [d.title.clone(), d.notes.clone()],
        }
    }
}

/// Resultado de mostrar un diálogo.
enum Next {
    Keep(Dialog),
    Close,
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::strong(16.0)));
    ui.add_space(4.0);
}

fn body(ui: &mut Ui, text: &str) {
    let c = Tokens::of(ui).text2;
    ui.add(Label::new(RichText::new(text).color(c)).wrap());
}

/// Botones inferiores, con el principal a la derecha.
fn footer(ui: &mut Ui, cancel: &str, ok: &str, enabled: bool) -> (bool, bool) {
    ui.add_space(8.0);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 30.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            let mut done = false;
            if !ok.is_empty() {
                let r = ui.add_enabled_ui(enabled, |ui| {
                    let b = Btn::new(ok).kind(Kind::Primary).height(28.0);
                    b.show(ui).clicked()
                });
                done = r.inner;
            }
            (Btn::new(cancel).height(28.0).show(ui).clicked(), done)
        },
    )
    .inner
}

impl App {
    pub fn show_dialogs(&mut self) {
        let Some(d) = self.dialog.take() else { return };
        let ctx = self.ctx.clone();
        let width: f32 = match &d {
            Dialog::Mcp(_) => 540.0,
            Dialog::About(true) => 640.0,
            Dialog::Settings | Dialog::About(_) | Dialog::Recover(_) => 460.0,
            Dialog::Export(_) | Dialog::Project { .. } | Dialog::Shortcuts => 440.0,
            Dialog::Unsaved(_) => 400.0,
            Dialog::Overwrite => 440.0,
        };
        let screen = ctx.content_rect();
        let r = Modal::new(Id::unique("dialog"))
            .frame(egui::Frame::popup(&ctx.global_style()).inner_margin(20))
            .show(&ctx, |ui| {
                ui.set_width(width.min(screen.width() - 60.0));
                // El diálogo crece hasta casi toda la ventana antes de desplazarse.
                let tall = screen.height() - 90.0;
                let area = ScrollArea::vertical()
                    .max_height(tall)
                    .min_scrolled_height(tall);
                area.show(ui, |ui| match d {
                    Dialog::Unsaved(p) => self.unsaved_dialog(ui, p),
                    Dialog::Recover(p) => self.recover_dialog(ui, p),
                    Dialog::Export(x) => self.export_dialog(ui, x),
                    Dialog::Settings => self.settings_dialog(ui),
                    Dialog::Shortcuts => self.shortcuts_dialog(ui),
                    Dialog::About(all) => self.about_dialog(ui, all),
                    Dialog::Mcp(m) => self.mcp_dialog(ui, m),
                    Dialog::Project { title, notes, was } => {
                        self.project_dialog(ui, title, notes, was)
                    }
                    Dialog::Overwrite => self.overwrite_dialog(ui),
                })
                .inner
            });
        let dismissed = r.should_close();
        if let Next::Keep(d) = r.inner {
            // Lo elegido pudo abrir otro diálogo.
            if !dismissed && self.dialog.is_none() {
                self.dialog = Some(d);
            }
        }
    }

    fn unsaved_dialog(&mut self, ui: &mut Ui, p: Pending) -> Next {
        let l = self.lang();
        title(
            ui,
            l.t("Hay cambios sin guardar", "There are unsaved changes"),
        );
        body(
            ui,
            l.t(
                "Si continúas sin guardar, se perderán.",
                "If you continue without saving, they will be lost.",
            ),
        );
        ui.add_space(8.0);
        let mut next = None;
        let mut cancel = false;
        let row = vec2(ui.available_width(), 30.0);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            let save = Btn::new(l.t("Guardar", "Save")).kind(Kind::Primary);
            if save.height(28.0).show(ui).clicked() {
                next = Some(true);
            }
            let drop = Btn::new(l.t("No guardar", "Don't save")).kind(Kind::Danger);
            if drop.height(28.0).show(ui).clicked() {
                next = Some(false);
            }
            let b = Btn::new(l.t("Cancelar", "Cancel")).kind(Kind::Ghost);
            cancel = b.height(28.0).show(ui).clicked();
        });
        if cancel {
            return Next::Close;
        }
        match next {
            Some(save) => {
                if !save || self.save(false) {
                    self.proceed(p);
                }
                Next::Close
            }
            None => Next::Keep(Dialog::Unsaved(p)),
        }
    }

    fn overwrite_dialog(&mut self, ui: &mut Ui) -> Next {
        let l = self.lang();
        title(
            ui,
            l.t(
                "El archivo ha cambiado en el disco",
                "The file has changed on disk",
            ),
        );
        body(
            ui,
            l.t(
                "Otra ventana u otro programa ha escrito en él desde que lo abriste. Si lo sustituyes, se pierde lo que se guardó allí.",
                "Another window or program has written to it since you opened it. If you replace it, what was saved there is lost.",
            ),
        );
        ui.add_space(8.0);
        let mut next = Next::Keep(Dialog::Overwrite);
        let row = vec2(ui.available_width(), 30.0);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            let other = Btn::new(l.t("Guardar como…", "Save as…")).kind(Kind::Primary);
            if other.height(28.0).show(ui).clicked() {
                self.write_project(true);
                next = Next::Close;
            }
            let replace = Btn::new(l.t("Sustituir", "Replace")).kind(Kind::Danger);
            if replace.height(28.0).show(ui).clicked() {
                self.write_project(false);
                next = Next::Close;
            }
            let b = Btn::new(l.t("Cancelar", "Cancel")).kind(Kind::Ghost);
            if b.height(28.0).show(ui).clicked() {
                next = Next::Close;
            }
        });
        next
    }

    fn recover_dialog(&mut self, ui: &mut Ui, p: PathBuf) -> Next {
        let l = self.lang();
        title(
            ui,
            l.t("Recuperar el trabajo anterior", "Recover previous work"),
        );
        body(
            ui,
            l.t(
                "LabAxis se cerró sin guardar un proyecto con cambios. Se conserva una copia de hace unos segundos.",
                "LabAxis closed without saving a project with changes. A copy from a few seconds before is available.",
            ),
        );
        let later = l.t("Descartar", "Discard");
        match footer(ui, later, l.t("Recuperar", "Recover"), true) {
            (_, true) => self.recover(&p),
            (true, _) => crate::recovery::discard(&p),
            _ => return Next::Keep(Dialog::Recover(p)),
        }
        Next::Close
    }

    fn export_dialog(&mut self, ui: &mut Ui, mut x: Draft) -> Next {
        let l = self.lang();
        self.refresh_tables();
        title(ui, l.t("Exportar", "Export"));
        let plot = self.stage.has_plot();
        if !plot && x.what == What::Svg {
            x.what = What::Png;
        }
        let mut items = vec![(What::Png, "PNG")];
        if plot {
            items.push((What::Svg, "SVG"));
        }
        let report = l.t("Informe", "Report");
        items.extend([
            (What::Csv, "CSV"),
            (What::Json, "JSON"),
            (What::Report, report),
        ]);
        segmented(ui, &mut x.what, &items);
        ui.add_space(4.0);
        body(
            ui,
            match x.what {
                What::Png => l.t("Imagen de la gráfica tal como está encuadrada.", "Image of the plot as it is framed."),
                What::Svg => l.t("Gráfica en vectores, para documentos y edición.", "Vector plot, for documents and editing."),
                What::Csv => l.t("Una tabla en formato largo, lista para StatAxis u otro programa: UTF-8, comas y punto decimal.", "One table in long format, ready for StatAxis or another program: UTF-8, commas and decimal point."),
                What::Json => l.t("Entradas, estado, avisos, todas las tablas y las constantes con su fuente.", "Inputs, status, messages, all tables and the constants with their source."),
                What::Report => l.t("Página HTML con la gráfica, los resultados, los avisos y las constantes con su fuente. Se puede imprimir.", "HTML page with the plot, results, messages and constants with their source. It can be printed."),
            },
        );
        match x.what {
            What::Png => {
                field(ui, l.t("Anchura", "Width"), |ui| {
                    let sizes = [960, 1920, 2880, 3840];
                    let items: Vec<_> = sizes
                        .iter()
                        .map(|w| (*w, format!("{w} × {} px", w * 5 / 8)))
                        .collect();
                    combo(ui, "width", &mut x.width, &items, 170.0);
                });
                check(ui, &mut x.dark, l.t("Fondo oscuro", "Dark background"));
                check(
                    ui,
                    &mut x.transparent,
                    l.t("Fondo transparente", "Transparent background"),
                );
            }
            What::Svg => {
                check(ui, &mut x.dark, l.t("Fondo oscuro", "Dark background"));
                check(
                    ui,
                    &mut x.transparent,
                    l.t("Fondo transparente", "Transparent background"),
                );
            }
            What::Csv => {
                let items: Vec<_> = self
                    .table
                    .list()
                    .iter()
                    .map(|t| t.name.clone())
                    .enumerate()
                    .collect();
                x.table = x.table.min(items.len().saturating_sub(1));
                field(ui, l.t("Tabla", "Table"), |ui| {
                    combo(ui, "table", &mut x.table, &items, 230.0);
                });
            }
            _ => {}
        }
        let ready = self.engine.exact().is_some();
        let ok = l.t("Elegir destino…", "Choose location…");
        match footer(ui, l.t("Cancelar", "Cancel"), ok, ready) {
            (true, _) => Next::Close,
            (_, true) if self.export(&x) => Next::Close,
            _ => Next::Keep(Dialog::Export(x)),
        }
    }

    fn settings_dialog(&mut self, ui: &mut Ui) -> Next {
        let l = self.lang();
        title(ui, l.t("Ajustes", "Settings"));
        section(ui, l.t("Apariencia", "Appearance"));
        field(ui, l.t("Idioma", "Language"), |ui| {
            let items = [(Lang::Es, "Español"), (Lang::En, "English")];
            let mut lang = l;
            if segmented(ui, &mut lang, &items) {
                self.set_lang(lang);
            }
        });
        let mut dark = self.settings.dark;
        field(ui, l.t("Tema", "Theme"), |ui| {
            let items = [
                (false, l.t("Claro", "Light")),
                (true, l.t("Oscuro", "Dark")),
            ];
            segmented(ui, &mut dark, &items);
        });
        if dark != self.settings.dark {
            self.settings.dark = dark;
            self.apply_theme();
        }
        field(ui, l.t("Acento", "Accent"), |ui| self.accents(ui));
        let mut scale = (self.settings.scale * 100.0).round() as i32;
        field(ui, l.t("Tamaño", "Size"), |ui| {
            let items: Vec<_> = [80, 90, 100, 110, 125, 150]
                .map(|s| (s, format!("{s} %")))
                .to_vec();
            if combo(ui, "scale", &mut scale, &items, 100.0) {
                self.settings.scale = scale as f32 / 100.0;
                ui.ctx().set_zoom_factor(self.settings.scale);
            }
        });
        section(ui, l.t("Funcionamiento", "Operation"));
        let label = l.t(
            "Guardar una copia de recuperación cada pocos segundos",
            "Keep a recovery copy every few seconds",
        );
        check(ui, &mut self.settings.autosave, label);
        field(ui, l.t("Tarjeta gráfica", "Graphics card"), |ui| {
            let items = [
                (GpuChoice::Low, l.t("Bajo consumo", "Low power")),
                (GpuChoice::High, l.t("Rendimiento", "Performance")),
            ];
            segmented(ui, &mut self.settings.gpu, &items);
        });
        body(
            ui,
            l.t(
                "El cambio de tarjeta se aplica al reiniciar.",
                "The graphics card change applies after a restart.",
            ),
        );
        ui.add_space(4.0);
        let label = l.t(
            "Acerca de LabAxis y licencias",
            "About LabAxis and licences",
        );
        if Btn::new(label).show(ui).clicked() {
            return Next::Keep(Dialog::About(false));
        }
        match footer(ui, l.t("Cerrar", "Close"), "", true) {
            (true, _) => Next::Close,
            _ => Next::Keep(Dialog::Settings),
        }
    }

    fn accents(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let t = Tokens::of(ui);
        ui.spacing_mut().item_spacing.x = 5.0;
        for (es, en, a) in ACCENTS {
            let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
            let c = a.map_or(t.text, |[r, g, b]| Color32::from_rgb(r, g, b));
            ui.painter().circle_filled(r.center(), 8.0, c);
            if self.settings.accent == a {
                ui.painter()
                    .circle_stroke(r.center(), 11.0, Stroke::new(1.5, t.text));
            }
            if resp.on_hover_text(l.t(es, en)).clicked() {
                self.set_accent(a);
            }
        }
    }

    fn shortcuts_dialog(&mut self, ui: &mut Ui) -> Next {
        let l = self.lang();
        title(ui, l.t("Atajos y gestos", "Shortcuts and gestures"));
        for (k, text) in shortcuts(l) {
            widgets::kv(ui, text, k);
        }
        match footer(ui, l.t("Cerrar", "Close"), "", true) {
            (true, _) => Next::Close,
            _ => Next::Keep(Dialog::Shortcuts),
        }
    }

    fn project_dialog(
        &mut self,
        ui: &mut Ui,
        mut name: String,
        mut notes: String,
        was: [String; 2],
    ) -> Next {
        let l = self.lang();
        title(ui, l.t("Proyecto", "Project"));
        body(ui, l.t("Título", "Title"));
        ui.add(
            TextEdit::singleline(&mut name)
                .char_limit(MAX_TITLE)
                .desired_width(f32::INFINITY),
        );
        body(
            ui,
            l.t(
                "Notas (aparecen en el informe)",
                "Notes (they appear in the report)",
            ),
        );
        ui.add(
            TextEdit::multiline(&mut notes)
                .desired_rows(6)
                .char_limit(MAX_NOTES)
                .desired_width(f32::INFINITY),
        );
        match footer(ui, l.t("Cancelar", "Cancel"), l.t("Aceptar", "OK"), true) {
            (true, _) => Next::Close,
            (_, true) => {
                // Lo que no se ha tocado puede haberlo cambiado un cliente MCP.
                let mut list = Vec::new();
                if name != was[0] {
                    list.push(Command::Title(name));
                }
                if notes != was[1] {
                    list.push(Command::Notes(notes));
                }
                let m = Msg::new("title", "Título y notas", "Title and notes");
                self.apply(Command::Batch(list), m);
                Next::Close
            }
            _ => Next::Keep(Dialog::Project {
                title: name,
                notes,
                was,
            }),
        }
    }

    fn mcp_dialog(&mut self, ui: &mut Ui, mut m: McpDraft) -> Next {
        let l = self.lang();
        let t = Tokens::of(ui);
        title(ui, l.t("Conexión MCP", "MCP connection"));
        body(
            ui,
            l.t(
                "Los clientes MCP compatibles pueden consultar y controlar esta ventana. El servidor solo acepta conexiones de este equipo.",
                "Compatible MCP clients can query and control this window. The server only accepts connections from this computer.",
            ),
        );
        ui.add_space(4.0);
        card(ui, |ui| {
            let (c, text) = match &*self.hub.server.lock() {
                ServerState::Running(a) => {
                    (t.good_text(), format!("{} · {a}", l.t("Activo", "Running")))
                }
                ServerState::Off => (t.text2, l.t("Desactivado", "Disabled").to_owned()),
                ServerState::PortTaken(p) => (t.warn_text(), crate::panels::port_taken(*p, l)),
                ServerState::Failed(e) => (
                    t.alert_text(),
                    format!("{} · {e}", l.t("No se pudo iniciar", "Could not start")),
                ),
            };
            ui.horizontal(|ui| {
                widgets::swatch(ui, c);
                ui.add(Label::new(RichText::new(text).size(12.0)).wrap());
            });
            check(
                ui,
                &mut m.config.enabled,
                l.t("Servidor activado", "Server enabled"),
            );
            field(ui, l.t("Puerto", "Port"), |ui| {
                ui.add(DragValue::new(&mut m.config.port).range(1024..=65535));
            });
            field(ui, l.t("Token (opcional)", "Token (optional)"), |ui| {
                let w = ui.available_width() - 92.0;
                let e = TextEdit::singleline(&mut m.config.token);
                ui.add(e.font(theme::mono(11.5)).desired_width(w));
                if Btn::new(l.t("Generar", "Generate")).show(ui).clicked() {
                    m.config.token = random_token();
                }
            });
            body(
                ui,
                l.t(
                    "Carpetas en las que pueden leer y guardar, una por línea. Vacío: cualquiera.",
                    "Folders where they can read and save, one per line. Empty: any.",
                ),
            );
            let e = TextEdit::multiline(&mut m.folders).desired_rows(2);
            ui.add(e.font(theme::mono(11.5)).desired_width(f32::INFINITY));
        });
        let folders = m.folders.lines().map(str::trim).filter(|f| !f.is_empty());
        let next = McpConfig {
            token: m.config.token.trim().to_owned(),
            folders: folders.map(PathBuf::from).collect(),
            damaged: false,
            ..m.config.clone()
        };
        let changed = next != self.mcp;
        section(
            ui,
            l.t("Configuración para el cliente", "Client configuration"),
        );
        let snippets = [
            ("Streamable HTTP", next.http_snippet()),
            (
                "stdio (labaxis-mcp.exe)",
                next.stdio_snippet(&bridge_path()),
            ),
        ];
        for (i, (name, text)) in snippets.into_iter().enumerate() {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name).font(theme::strong(12.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let done = m.copied == Some(i as u8);
                        let (icon, label) = if done {
                            (Icon::Check, l.t("Copiado", "Copied"))
                        } else {
                            (Icon::Copy, l.t("Copiar", "Copy"))
                        };
                        let b = Btn::new(label).with(icon).active(done).height(24.0);
                        if b.show(ui).clicked() {
                            ui.ctx().copy_text(text.clone());
                            m.copied = Some(i as u8);
                        }
                    });
                });
                ScrollArea::horizontal().id_salt(i).show(ui, |ui| {
                    let text = RichText::new(&text).font(theme::mono(10.5)).color(t.text2);
                    ui.add(Label::new(text).extend());
                });
            });
        }
        match footer(ui, l.t("Cerrar", "Close"), l.t("Aplicar", "Apply"), changed) {
            (true, _) => return Next::Close,
            (_, true) => {
                self.mcp = next;
                if let Err(e) = self.mcp.save() {
                    let t = l.t(
                        "No se pudo guardar la configuración",
                        "Could not save the configuration",
                    );
                    self.error(format!("{t}: {}", e.text(l)));
                }
                self.restart_server();
            }
            _ => {}
        }
        Next::Keep(Dialog::Mcp(m))
    }

    fn about_dialog(&mut self, ui: &mut Ui, mut all: bool) -> Next {
        let l = self.lang();
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(&self.icon).fit_to_exact_size(vec2(48.0, 48.0)));
            ui.vertical(|ui| {
                ui.label(RichText::new("LabAxis").font(theme::strong(18.0)));
                body(
                    ui,
                    &format!(
                        "{} {}",
                        l.t("Versión", "Version"),
                        env!("CARGO_PKG_VERSION")
                    ),
                );
            });
        });
        ui.add_space(6.0);
        body(
            ui,
            l.t(
                "Laboratorio de disoluciones y reacciones. Creado por Miguel Serra Cortés (@miguelserrac). Código con licencia MIT.",
                "A laboratory of solutions and reactions. Created by Miguel Serra Cortés (@miguelserrac). Code under the MIT licence.",
            ),
        );
        ui.hyperlink("https://github.com/miguelserrac/LabAxis");
        section(ui, l.t("Datos", "Data"));
        let list = [
            (
                labaxis_data::BASE_NAME,
                l.t(
                    "Constantes de equilibrio, distribuidas con PHREEQC por el USGS.",
                    "Equilibrium constants, distributed with PHREEQC by the USGS.",
                ),
                "minteq",
            ),
            (
                "CIAAW",
                l.t("Pesos atómicos abreviados.", "Abridged atomic weights."),
                "ciaaw",
            ),
            (
                "NIST · NBS",
                l.t(
                    "Tablas de propiedades termodinámicas, con erratas.",
                    "Tables of thermodynamic properties, with errata.",
                ),
                "nbs",
            ),
            (
                l.t("Indicadores", "Indicators"),
                l.t(
                    "Intervalos de viraje orientativos, de Wikipedia (CC BY-SA 4.0).",
                    "Approximate transition ranges, from Wikipedia (CC BY-SA 4.0).",
                ),
                "indicadores",
            ),
        ];
        for (name, about, key) in list {
            ui.label(RichText::new(name).font(theme::strong(12.0)));
            body(ui, about);
            let hash = labaxis_data::hash_of(key);
            if hash.is_empty() {
                continue;
            }
            let c = Tokens::of(ui).muted;
            let text = RichText::new(format!("SHA-256 {hash}")).font(theme::mono(9.5));
            ui.add(Label::new(text.color(c)).truncate().selectable(true));
        }
        ui.add_space(4.0);
        let label = l.t("Licencias de terceros", "Third-party licences");
        let icon = if all { Icon::Up } else { Icon::Down };
        if Btn::new(label).with(icon).show(ui).clicked() {
            all ^= true;
        }
        if all {
            let lines = licences();
            let area = ScrollArea::both().id_salt("licences").max_height(280.0);
            area.auto_shrink([false, true])
                .show_rows(ui, 14.0, lines.len(), |ui, r| {
                    for s in &lines[r] {
                        let text = RichText::new(*s).font(theme::mono(10.5));
                        ui.add(Label::new(text).extend());
                    }
                });
        }
        match footer(ui, l.t("Cerrar", "Close"), "", true) {
            (true, _) => Next::Close,
            _ => Next::Keep(Dialog::About(all)),
        }
    }
}

/// Avisos de los datos y de las bibliotecas, por líneas.
pub fn licences() -> &'static [&'static str] {
    static L: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        let text = include_str!("../../../assets/licenses.txt");
        text.lines().collect()
    })
}

pub fn shortcuts(l: Lang) -> [(&'static str, &'static str); 24] {
    [
        (
            "Ctrl+K",
            l.t(
                "Buscar sustancias, ejemplos y acciones",
                "Search substances, examples and actions",
            ),
        ),
        ("Ctrl+N", l.t("Proyecto nuevo", "New project")),
        ("Ctrl+O", l.t("Abrir", "Open")),
        ("Ctrl+S", l.t("Guardar", "Save")),
        (
            l.t("Ctrl+Mayús+S", "Ctrl+Shift+S"),
            l.t("Guardar como", "Save as"),
        ),
        ("Ctrl+Z", l.t("Deshacer", "Undo")),
        ("Ctrl+Y", l.t("Rehacer", "Redo")),
        ("Ctrl+1 … 6", l.t("Cambiar de módulo", "Switch module")),
        (
            "Ctrl+I",
            l.t("Importar datos medidos", "Import measured data"),
        ),
        ("Ctrl+E", l.t("Exportar", "Export")),
        ("Ctrl+P", l.t("Hoja para imprimir", "Printable sheet")),
        (
            "Ctrl+B",
            l.t(
                "Mostrar u ocultar los datos de entrada",
                "Toggle the inputs",
            ),
        ),
        (
            "Ctrl+J",
            l.t("Mostrar u ocultar la tabla", "Toggle the table"),
        ),
        ("F1", l.t("Esta lista", "This list")),
        ("F", l.t("Encuadrar la gráfica", "Fit the plot")),
        ("+ / −", l.t("Acercar o alejar", "Zoom in or out")),
        ("L", l.t("Leyenda", "Legend")),
        (
            l.t("Rueda", "Wheel"),
            l.t("Ampliar en el cursor", "Zoom at the cursor"),
        ),
        (
            l.t("Arrastrar", "Drag"),
            l.t("Mover la gráfica", "Move the plot"),
        ),
        (
            l.t("Mayús+arrastrar", "Shift+drag"),
            l.t("Ampliar un recuadro", "Zoom into a box"),
        ),
        (
            l.t("Doble clic", "Double click"),
            l.t("Ver todo", "See everything"),
        ),
        (
            l.t("Clic en una curva", "Click a curve"),
            l.t(
                "Ver de dónde sale su constante",
                "See where its constant comes from",
            ),
        ),
        (
            l.t("Clic en la leyenda", "Click the legend"),
            l.t("Ocultar o mostrar esa serie", "Hide or show that series"),
        ),
        (
            "Esc",
            l.t(
                "Cerrar o soltar la selección",
                "Close or clear the selection",
            ),
        ),
    ]
}

/// El puente se instala junto al ejecutable.
fn bridge_path() -> PathBuf {
    let name = if cfg!(windows) {
        "labaxis-mcp.exe"
    } else {
        "labaxis-mcp"
    };
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Token de 192 bits con la entropía del sistema que ya usa la biblioteca estándar.
fn random_token() -> String {
    use std::hash::{BuildHasher, RandomState};
    (0..3u8)
        .map(|i| format!("{:016x}", RandomState::new().hash_one(i)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_long_and_distinct() {
        let (a, b) = (random_token(), random_token());
        assert_eq!(a.len(), 48);
        assert_ne!(a, b);
    }
}
