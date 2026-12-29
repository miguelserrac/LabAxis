//! Estado de la aplicación, órdenes y bucle de fotogramas.

use crate::{
    dialogs::Dialog,
    drawer::{Tab, TableCache},
    engine::Engine,
    forms::Forms,
    palette::PaletteState,
    pick,
    recovery::Safety,
    remote::Look,
    settings::Settings,
    stage::Stage,
    theme::{Accent, Tokens},
};
use egui::{Context, Key, KeyboardShortcut, Modifiers, ViewportCommand};
use labaxis_core::{
    document::PlotView, examples, import, project, Command, Document, Lang, Module, Msg, Session,
};
use labaxis_mcp::{Hub, McpConfig, McpServer, Request};
use parking_lot::Mutex;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// Acción de un botón, un atajo o la paleta.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    New,
    Open,
    OpenPath(PathBuf),
    Save,
    SaveAs,
    Example(&'static str),
    Undo,
    Redo,
    Module(Module),
    Palette,
    Export,
    Print,
    Import,
    Settings,
    Shortcuts,
    Mcp,
    About,
    /// Título y notas del proyecto.
    Project,
    Theme,
    Lang(Lang),
    Left,
    Right,
    Quit,
    Drawer,
    Show(Tab),
    Fit,
    ZoomIn,
    ZoomOut,
    Legend,
    /// Añade una sustancia a la disolución.
    Add(String),
}

impl Cmd {
    /// No toca el documento ni lo que se ve de él: puede ir antes de lo que esté
    /// a medio escribir.
    fn is_apart(&self) -> bool {
        matches!(
            self,
            Cmd::Palette
                | Cmd::Settings
                | Cmd::Shortcuts
                | Cmd::Mcp
                | Cmd::About
                | Cmd::Theme
                | Cmd::Lang(_)
                | Cmd::Right
                | Cmd::Drawer
                | Cmd::Show(_)
                | Cmd::Fit
                | Cmd::ZoomIn
                | Cmd::ZoomOut
                | Cmd::Legend
        )
    }
}

/// Lo que se hará cuando se resuelvan los cambios sin guardar.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    New,
    Open,
    OpenPath(PathBuf),
    Example(&'static str),
    Quit,
}

pub struct Notice {
    pub text: String,
    pub at: Instant,
    pub error: bool,
    /// Paso del historial que deshace; solo mientras sea el último.
    pub undo: Option<u64>,
}

/// Duración visible de un aviso.
pub const NOTICE: Duration = Duration::from_secs(7);

#[derive(Clone, Default)]
pub struct Start {
    pub open: Option<PathBuf>,
    /// Documento que se muestra en lugar del ejemplo inicial.
    pub document: Option<Document>,
    /// Pone en marcha el servidor y guarda ajustes y copias.
    pub live: bool,
    pub backend: String,
    pub heir: crate::revive::Slot,
}

pub struct App {
    pub ctx: Context,
    pub hub: Arc<Hub>,
    /// Documento al empezar el fotograma.
    pub doc: Arc<Document>,
    revision: u64,
    pub settings: Settings,
    saved_settings: Settings,
    pub mcp: McpConfig,
    pub server: Option<McpServer>,
    pub look: Arc<Mutex<Look>>,
    pub engine: Engine,
    pub stage: Stage,
    pub forms: Forms,
    pub tab: Tab,
    pub table: TableCache,
    /// Especie, sólido o serie elegida.
    pub selected: Option<String>,
    pub dialog: Option<Dialog>,
    pub palette: PaletteState,
    pub notices: Vec<Notice>,
    /// Órdenes aplazadas al final del fotograma.
    pub queue: Vec<Cmd>,
    pub safety: Option<Safety>,
    pub heir: crate::revive::Slot,
    pub health: Arc<crate::revive::Health>,
    pub frame_ms: f32,
    pub memory: (Instant, usize),
    pub backend: String,
    pub icon: egui::TextureHandle,
    window_title: String,
    pub quitting: bool,
    pub leaving: bool,
    pub live: bool,
    /// Ya se ha comprobado que la ventana cabe en la pantalla.
    placed: bool,
    /// En el siguiente fotograma se confirma lo escrito y después van las órdenes.
    confirming: bool,
}

impl App {
    pub fn new(ctx: &Context, settings: Settings, start: Start) -> App {
        crate::theme::install(ctx, settings.accent);
        let png = crate::load_png(include_bytes!("../../../assets/icon.png")).unwrap_or_default();
        let image = if png.rgba.is_empty() {
            egui::ColorImage::filled([1, 1], egui::Color32::TRANSPARENT)
        } else {
            let size = [png.width as usize, png.height as usize];
            egui::ColorImage::from_rgba_unmultiplied(size, &png.rgba)
        };
        let icon = ctx.load_texture("icon", image, egui::TextureOptions::LINEAR);
        let repaint = ctx.clone();
        let hub = Arc::new(Hub::new(Arc::new(move || repaint.request_repaint())));
        let first = start.document.or_else(|| {
            let e = examples::find(examples::FIRST)?;
            Some(e.build(settings.lang))
        });
        *hub.session.lock() = Session::new(first.unwrap_or_default());
        let look = Look {
            lang: settings.lang,
            dark: settings.dark,
            accent: settings.accent,
        };
        let mut app = App {
            ctx: ctx.clone(),
            hub,
            doc: Arc::default(),
            revision: 0,
            saved_settings: settings.clone(),
            settings,
            mcp: McpConfig::load(),
            server: None,
            look: Arc::new(Mutex::new(look)),
            engine: Engine::default(),
            stage: Stage::default(),
            forms: Forms::default(),
            tab: Tab::default(),
            table: TableCache::default(),
            selected: None,
            dialog: None,
            palette: PaletteState::default(),
            notices: Vec::new(),
            queue: Vec::new(),
            safety: None,
            heir: start.heir.clone(),
            health: Arc::default(),
            frame_ms: 16.7,
            memory: (Instant::now(), 0),
            backend: start.backend,
            icon,
            window_title: String::new(),
            quitting: false,
            leaving: false,
            live: start.live,
            placed: !start.live,
            confirming: false,
        };
        app.apply_theme();
        ctx.set_zoom_factor(app.settings.scale);
        let heir = app.heir.lock().take();
        let again = heir.is_some();
        if let Some(h) = heir {
            // La ventana anterior perdió la tarjeta gráfica: se sigue donde estaba.
            *app.hub.session.lock() = h.session;
            *app.hub.log.lock() = h.log;
            app.safety = h.safety;
            let t = app.t(
                "La ventana se ha vuelto a crear tras un fallo gráfico. No se ha perdido nada.",
                "The window was created again after a graphics failure. Nothing was lost.",
            );
            app.notify(t);
        } else if app.live {
            app.safety = Safety::start();
            let lost = app.safety.as_mut().and_then(Safety::take_lost);
            if let Some(p) = lost {
                app.dialog = Some(Dialog::Recover(p));
            }
        }
        if app.live {
            app.restart_server();
            if app.mcp.damaged {
                let t = app.t(
                    "La configuración de MCP está dañada y el servidor no se ha activado. Revísala en Conexión MCP.",
                    "The MCP configuration is damaged and the server was not started. Check it in MCP connection.",
                );
                app.error(t.to_owned());
            }
        }
        app.refresh();
        // Tras un fallo gráfico sigue lo que había, no lo que se abrió al arrancar.
        if let Some(p) = start.open.filter(|_| !again) {
            app.open_path(&p);
        }
        app
    }

    pub fn apply_theme(&self) {
        self.ctx.set_theme(if self.settings.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
    }

    pub fn set_accent(&mut self, a: Accent) {
        self.settings.accent = a;
        crate::theme::set_accent(&self.ctx, a);
    }

    pub fn lang(&self) -> Lang {
        self.settings.lang
    }

    pub fn t<'a>(&self, es: &'a str, en: &'a str) -> &'a str {
        self.settings.lang.t(es, en)
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        self.push_notice(text.into(), false, None);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.push_notice(text.into(), true, None);
    }

    fn push_notice(&mut self, text: String, error: bool, undo: Option<u64>) {
        // Un cambio que se puede deshacer sustituye al aviso del anterior.
        self.notices
            .retain(|n| n.text != text && !(undo.is_some() && n.undo.is_some()));
        self.notices.push(Notice {
            text,
            at: Instant::now(),
            error,
            undo,
        });
        if self.notices.len() > 3 {
            self.notices.remove(0);
        }
    }

    /// Cambio hecho en un control. Los seguidos del mismo `key` se unen.
    pub fn edit(&mut self, c: Command, es: &str, en: &str, key: &str) {
        self.send(c, Msg::new("edit", es, en), key);
    }

    /// Cambio que forma siempre un paso propio.
    pub fn apply(&mut self, c: Command, m: Msg) {
        self.send(c, m, "");
    }

    fn send(&mut self, c: Command, m: Msg, key: &str) {
        let hub = self.hub.clone();
        let mut s = hub.session.lock();
        // Los controles parten de una copia: si un cliente MCP ha cambiado el
        // documento desde entonces, su cambio manda.
        if s.revision() == self.revision {
            s.edit(c, m, key);
            self.doc = s.doc().clone();
            self.revision = s.revision();
        }
        self.ctx.request_repaint();
    }

    pub fn set_view(&mut self, v: PlotView) {
        self.edit(Command::View(self.doc.module, v), "", "", "");
    }

    /// Texto del cambio pendiente y de su atajo.
    pub fn exec(&mut self, c: Cmd) {
        self.queue.push(c);
        self.ctx.request_repaint();
    }

    fn run(&mut self, c: Cmd) {
        match c {
            Cmd::New => self.leave(Pending::New),
            Cmd::Open => self.leave(Pending::Open),
            Cmd::OpenPath(p) => self.leave(Pending::OpenPath(p)),
            Cmd::Example(id) => self.leave(Pending::Example(id)),
            Cmd::Save => {
                self.save(false);
            }
            Cmd::SaveAs => {
                self.save(true);
            }
            Cmd::Undo | Cmd::Redo => {
                let undo = c == Cmd::Undo;
                let mut s = self.hub.session.lock();
                let m = if undo { s.undo() } else { s.redo() };
                drop(s);
                let l = self.lang();
                let text = match (m, undo) {
                    (Some(m), true) => format!("{}: {}", l.t("Deshecho", "Undone"), m.text(l)),
                    (Some(m), false) => format!("{}: {}", l.t("Rehecho", "Redone"), m.text(l)),
                    (None, true) => l.t("No hay nada que deshacer.", "Nothing to undo.").into(),
                    (None, false) => l.t("No hay nada que rehacer.", "Nothing to redo.").into(),
                };
                self.notify(text);
            }
            Cmd::Module(m) => {
                self.edit(Command::Module(m), "", "", "");
                self.selected = None;
            }
            Cmd::Palette => self.palette.toggle(),
            Cmd::Export => {
                if self.dialog.is_none() {
                    self.dialog = Some(Dialog::Export(Default::default()));
                }
            }
            Cmd::Print => self.print(),
            Cmd::Import => self.import(None),
            Cmd::Settings => self.dialog = Some(Dialog::Settings),
            Cmd::Shortcuts => self.dialog = Some(Dialog::Shortcuts),
            Cmd::Mcp => self.dialog = Some(Dialog::mcp(&self.mcp)),
            Cmd::Project => self.dialog = Some(Dialog::project(&self.doc)),
            Cmd::About => self.dialog = Some(Dialog::About(false)),
            Cmd::Theme => {
                self.settings.dark ^= true;
                self.apply_theme();
            }
            Cmd::Lang(l) => self.set_lang(l),
            Cmd::Quit => self.leave(Pending::Quit),
            Cmd::Left => self.settings.left ^= true,
            Cmd::Right => {
                let room = self.ctx.content_rect().width();
                if self.settings.right && !self.right_open(room) && room > 760.0 {
                    // Estaba apartado por falta de sitio: se le cede el de las entradas.
                    self.settings.left = false;
                } else {
                    self.settings.right ^= true;
                }
            }
            Cmd::Drawer => self.settings.drawer ^= true,
            Cmd::Show(t) => {
                self.tab = t;
                self.settings.drawer = true;
            }
            Cmd::Fit => {
                let v = PlotView {
                    x: None,
                    y: None,
                    ..self.doc.view(self.doc.module)
                };
                self.set_view(v);
            }
            Cmd::ZoomIn => self.zoom(0.8),
            Cmd::ZoomOut => self.zoom(1.25),
            Cmd::Legend => {
                let mut v = self.doc.view(self.doc.module);
                v.legend ^= true;
                self.set_view(v);
            }
            Cmd::Add(name) => self.add_input(&name),
        }
    }

    /// Cambia el idioma, también el del título y las notas de un ejemplo que
    /// sigan como venían.
    pub fn set_lang(&mut self, l: Lang) {
        let old = std::mem::replace(&mut self.settings.lang, l);
        let mut s = self.hub.session.lock();
        if old == l || s.path.is_some() {
            return;
        }
        let d = s.doc().clone();
        let same = |e: &&examples::Example| {
            let x = e.build(old);
            x.title == d.title && x.notes == d.notes
        };
        if let Some(e) = examples::all().iter().find(same) {
            let x = e.build(l);
            s.rename(x.title, x.notes);
        }
    }

    /// Hay algo a medio escribir que aún no está en el documento.
    pub fn typing(&self) -> bool {
        self.forms.pending() || self.typing_number()
    }

    fn typing_number(&self) -> bool {
        let now = self.ctx.cumulative_frame_nr();
        let last: Option<u64> = self.ctx.data(|d| d.get_temp(crate::forms::typing()));
        last.is_some_and(|x| x + 1 >= now)
    }

    /// Hace que los campos que se dibujen a continuación confirmen lo escrito.
    pub fn confirm(&mut self) {
        self.forms.flush = true;
        self.ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }

    /// Sigue con `p` si no hay nada que guardar; si lo hay, pregunta antes.
    pub fn leave(&mut self, p: Pending) {
        if self.hub.session.lock().is_dirty() {
            self.dialog = Some(Dialog::Unsaved(p));
        } else {
            self.proceed(p);
        }
    }

    pub fn proceed(&mut self, p: Pending) {
        match p {
            Pending::New => self.replace(Session::new(Document::default())),
            Pending::Example(id) => {
                if let Some(e) = examples::find(id) {
                    self.replace(Session::new(e.build(self.lang())));
                }
            }
            Pending::Open => {
                let before = self.hub.session.lock().revision();
                let file = pick::open("LabAxis", &[project::EXTENSION]);
                let Some(f) = file else { return };
                if self.hub.session.lock().revision() == before {
                    self.open_path(&f);
                } else {
                    // Un cliente MCP ha cambiado el proyecto con el diálogo abierto.
                    self.leave(Pending::OpenPath(f));
                }
            }
            Pending::OpenPath(p) => self.open_path(&p),
            Pending::Quit => {
                self.quitting = true;
                self.ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn replace(&mut self, s: Session) {
        let mut open = self.hub.session.lock();
        *open = s;
        drop(open);
        self.refresh();
        self.forms.reset();
        self.selected = None;
        self.ctx.request_repaint();
    }

    pub fn open_path(&mut self, p: &Path) {
        match project::load(p) {
            Ok(d) => {
                self.replace(Session::open(d, p.to_owned()));
                self.settings.remember(p);
            }
            Err(e) => {
                self.settings.recent.retain(|r| r != p);
                let l = self.lang();
                self.error(format!("{}: {}", p.display(), e.text(l)));
            }
        }
    }

    /// Devuelve `false` si no se ha guardado.
    pub fn save(&mut self, ask: bool) -> bool {
        if !ask && self.hub.session.lock().changed_on_disk() {
            self.dialog = Some(Dialog::Overwrite);
            return false;
        }
        self.write_project(ask)
    }

    /// Escribe el proyecto en su archivo o en el que se elija.
    pub fn write_project(&mut self, ask: bool) -> bool {
        let (id, mut doc, path, name) = {
            let s = self.hub.session.lock();
            (s.id(), s.doc().clone(), s.path.clone(), s.name())
        };
        let path = path.filter(|_| !ask).or_else(|| {
            let stem = file_name(name.as_deref().unwrap_or_default());
            pick::save("LabAxis", &stem, project::EXTENSION)
        });
        let Some(p) = path else { return false };
        {
            // Lo que un cliente MCP haya cambiado mientras se elegía el archivo
            // también se guarda, si sigue siendo el mismo proyecto.
            let s = self.hub.session.lock();
            if s.id() == id {
                doc = s.doc().clone();
            }
        }
        if let Err(e) = project::save(&p, &doc) {
            let l = self.lang();
            self.error(e.text(l).to_owned());
            return false;
        }
        {
            let mut s = self.hub.session.lock();
            if s.id() == id {
                s.saved_to(doc, p.clone());
            }
        }
        self.settings.remember(&p);
        let t = format!("{} {}", self.t("Guardado en", "Saved to"), p.display());
        self.notify(t);
        true
    }

    /// Recupera la copia de una ventana que se cerró de golpe.
    pub fn recover(&mut self, p: &Path) {
        match project::load(p) {
            Ok(d) => {
                let mut s = Session::new(d);
                s.mark_unsaved();
                self.replace(s);
                if let Some(x) = &mut self.safety {
                    x.adopt(&self.hub.session.lock(), p);
                }
            }
            Err(e) => {
                let l = self.lang();
                self.error(e.text(l).to_owned());
            }
        }
    }

    /// Lee datos medidos y los pone en el módulo que se está viendo.
    pub fn import(&mut self, file: Option<PathBuf>) {
        let l = self.lang();
        let m = self.doc.module;
        if !matches!(m, Module::Titration | Module::Kinetics | Module::Thermo) {
            let t = l.t(
                "Los datos medidos se importan en Valoración, Cinética o Termoquímica. Abre antes uno de esos módulos.",
                "Measured data is imported in Titration, Kinetics or Thermochemistry. Open one of those modules first.",
            );
            return self.error(t);
        }
        let file = file.or_else(|| pick::open("CSV", &["csv", "tsv", "txt"]));
        let Some(p) = file else { return };
        let r = project::read_text(&p, 16 << 20).and_then(|t| self.apply_data(&t));
        match r {
            Ok(n) => {
                let t = format!("{}: {n}", l.t("Datos importados", "Imported data"));
                let step = self.hub.session.lock().last_step();
                self.push_notice(t, false, step);
                self.forms.fit_tab();
            }
            Err(e) => self.error(e.text(l).to_owned()),
        }
    }

    /// Sustituye los datos del módulo por los de un CSV; devuelve cuántos son.
    pub fn apply_data(&mut self, text: &str) -> Result<usize, Msg> {
        let l = Msg::new("import", "Importar datos", "Import data");
        let hub = self.hub.clone();
        // Se parte de lo que hay ahora: un cliente MCP puede haber cambiado algo
        // mientras se elegía el archivo.
        let mut s = hub.session.lock();
        let mut d = (**s.doc()).clone();
        let n;
        let c = match self.doc.module {
            Module::Titration => {
                let (v, y) = import::titration(text)?;
                n = v.len();
                (d.titration.data.v, d.titration.data.y) = (v, y);
                Command::Titration(d.titration.clone())
            }
            Module::Kinetics => {
                d.kinetics.data = import::kinetics(text)?;
                n = d.kinetics.data.iter().map(|e| e.t.len()).sum();
                Command::Kinetics(d.kinetics.clone())
            }
            _ => {
                d.thermo.data = import::pairs(text)?;
                d.thermo.kind = labaxis_core::document::ThermoKind::Fit;
                n = d.thermo.data.len();
                Command::Thermo(d.thermo.clone())
            }
        };
        d.validate()?;
        s.execute(c, l);
        Ok(n)
    }

    pub fn add_input(&mut self, name: &str) {
        let mut s = self.doc.system.clone();
        let base = labaxis_data::base();
        if base.phase(name).is_some() {
            // Un sólido o un gas se añade a su propia lista.
            return self.add_phase(name);
        }
        if !s.inputs.iter().any(|i| i.name == name) {
            s.inputs.push(labaxis_solve::system::Input {
                name: name.into(),
                total: 0.01,
            });
            self.edit(Command::System(s), "Añadir sustancia", "Add substance", "");
        }
    }

    fn add_phase(&mut self, name: &str) {
        use labaxis_solve::system::{Gas, Solids};
        let mut s = self.doc.system.clone();
        let gas = labaxis_data::base()
            .phase(name)
            .is_some_and(|r| r.kind == labaxis_data::Kind::Gas);
        if gas {
            if !s.gases.iter().any(|g| g.name == name) {
                s.gases.push(Gas {
                    name: name.into(),
                    pressure: 1.0,
                    volume: None,
                });
            }
        } else {
            match &mut s.solids {
                Solids::All => {}
                Solids::List(v) => {
                    if !v.iter().any(|x| x == name) {
                        v.push(name.into());
                    }
                }
                x => *x = Solids::List(vec![name.into()]),
            }
        }
        self.edit(Command::System(s), "Añadir fase", "Add phase", "");
    }

    fn shortcuts(&mut self) {
        let ctrl = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
        let both = |k| KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, k);
        let plain = |k| KeyboardShortcut::new(Modifiers::NONE, k);
        // Los de mayúsculas van antes: `Ctrl+S` también encaja en `Ctrl+Mayús+S`.
        let mut list = vec![
            (both(Key::S), Cmd::SaveAs),
            (ctrl(Key::S), Cmd::Save),
            (ctrl(Key::K), Cmd::Palette),
        ];
        if self.dialog.is_none() && !self.palette.open {
            list.extend([
                (ctrl(Key::N), Cmd::New),
                (ctrl(Key::O), Cmd::Open),
                (ctrl(Key::E), Cmd::Export),
                (ctrl(Key::I), Cmd::Import),
                (ctrl(Key::P), Cmd::Print),
                (ctrl(Key::B), Cmd::Left),
                (ctrl(Key::J), Cmd::Drawer),
                (plain(Key::F1), Cmd::Shortcuts),
            ]);
            let keys = [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
            ];
            let modules = keys.into_iter().zip(Module::ALL);
            list.extend(modules.map(|(k, m)| (ctrl(k), Cmd::Module(m))));
            // Lo que está a medio escribir tiene su propio deshacer.
            if !self.typing() {
                list.extend([
                    (both(Key::Z), Cmd::Redo),
                    (ctrl(Key::Y), Cmd::Redo),
                    (ctrl(Key::Z), Cmd::Undo),
                ]);
            }
            // Las letras sueltas no deben robarse a quien está escribiendo.
            if !self.ctx.egui_wants_keyboard_input() {
                list.extend([
                    (plain(Key::F), Cmd::Fit),
                    (plain(Key::Plus), Cmd::ZoomIn),
                    (plain(Key::Minus), Cmd::ZoomOut),
                    (plain(Key::L), Cmd::Legend),
                ]);
            }
        }
        for (k, c) in list {
            if self.ctx.input_mut(|i| i.consume_shortcut(&k)) {
                self.exec(c);
            }
        }
    }

    /// Trabajo previo al dibujo de cada fotograma.
    fn tick(&mut self) {
        let ctx = self.ctx.clone();
        if self.confirming {
            self.confirm();
        }
        let dt = ctx.input(|i| i.unstable_dt);
        if dt < 0.25 {
            self.frame_ms += (dt * 1000.0 - self.frame_ms) * 0.08;
        }
        if ctx.input(|i| i.pointer.any_released()) {
            self.hub.session.lock().seal();
        }
        let requests = std::mem::take(&mut *self.hub.requests.lock());
        for r in requests {
            match r {
                Request::Notice { text, step } => {
                    self.push_notice(format!("MCP · {text}"), false, step);
                }
            }
        }
        *self.look.lock() = Look {
            lang: self.settings.lang,
            dark: self.settings.dark,
            accent: self.settings.accent,
        };
        self.placed = self.placed || self.place_window();
        self.shortcuts();
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            self.drop_file(f.path().to_owned());
        }
        self.notices.retain(|n| n.at.elapsed() < NOTICE);
        if !self.notices.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
        if self.memory.0.elapsed() > Duration::from_secs(1) || self.memory.1 == 0 {
            let used = memory_stats::memory_stats().map_or(0, |m| m.physical_mem);
            // En reposo no se redibuja: se vuelve a mirar hasta que se estabiliza,
            // para no dejar a la vista una cifra antigua.
            if used.abs_diff(self.memory.1) > 2 << 20 {
                ctx.request_repaint_after(Duration::from_millis(1500));
            }
            self.memory = (Instant::now(), used);
        }
        self.refresh();
        if !self.live {
            return;
        }
        if self.settings != self.saved_settings {
            if let Err(e) = self.settings.save() {
                let t = self.t(
                    "No se han podido guardar los ajustes",
                    "Could not save settings",
                );
                let t = format!("{t}: {}", e.text(self.lang()));
                self.error(t);
            }
            self.saved_settings = self.settings.clone();
        }
        let (dirty, wait) = {
            let s = self.hub.session.lock();
            let on = self.settings.autosave;
            let dirty = s.is_dirty();
            let wait = self.safety.as_mut().and_then(|x| {
                if !on && !dirty {
                    // Queda la copia de un trabajo recuperado que ya está a salvo.
                    x.finish();
                }
                on.then(|| x.tick(&s)).flatten()
            });
            (dirty, wait)
        };
        if let Some(w) = wait {
            ctx.request_repaint_after(w);
        }
        let title = format!("{} — LabAxis", self.name());
        // Enviar una orden pide otro fotograma: solo cuando cambia.
        if title != self.window_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
        let close = ctx.input(|i| i.viewport().close_requested()) && !self.quitting;
        if close && (dirty || self.typing()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            // La pregunta por los cambios sustituye a cualquier otro diálogo.
            self.exec(Cmd::Quit);
        }
    }

    /// Nombre del proyecto, con `*` si tiene cambios.
    pub fn name(&self) -> String {
        let s = self.hub.session.lock();
        let n = s.name();
        let n = n.as_deref().unwrap_or(self.t("Sin título", "Untitled"));
        format!("{n}{}", if s.is_dirty() { " *" } else { "" })
    }

    /// Toma el documento vigente y pide lo que falte por calcular.
    pub fn refresh(&mut self) {
        let revision = {
            let s = self.hub.session.lock();
            self.doc = s.doc().clone();
            s.revision()
        };
        self.revision = revision;
        self.engine.update(&self.hub, &self.doc, revision);
        if let Some(w) = self.engine.wait() {
            self.ctx
                .request_repaint_after(w.max(Duration::from_millis(20)));
        }
    }

    /// Abre un proyecto o importa los datos de un archivo que se suelta.
    fn drop_file(&mut self, p: PathBuf) {
        let kind = p.extension().map(|e| e.to_string_lossy().to_lowercase());
        match kind.as_deref() {
            Some(project::EXTENSION) => self.exec(Cmd::OpenPath(p)),
            Some("csv" | "tsv" | "txt") => self.import(Some(p)),
            _ => {
                let t = self.t(
                    "Suelta un proyecto .labaxis o un CSV con datos medidos.",
                    "Drop a .labaxis project or a CSV file with measured data.",
                );
                self.error(t.to_owned());
            }
        }
    }

    /// Maximiza la ventana si no cabe entera con su marco y la barra de tareas.
    /// Devuelve `false` mientras el sistema no informe del tamaño de la pantalla.
    fn place_window(&self) -> bool {
        let (screen, inner) =
            (self.ctx).input(|i| (i.viewport().monitor_size, i.viewport().inner_rect));
        let (Some(screen), Some(inner)) = (screen, inner) else {
            return false;
        };
        if inner.width() > screen.x || inner.height() + 80.0 > screen.y {
            self.ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
        true
    }

    /// Un fotograma completo.
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        self.tick();
        self.layout(ui);
        self.forms.flush = false;
        self.show_dialogs();
        self.show_palette();
        self.show_notices();
        let ready = std::mem::take(&mut self.confirming);
        if !ready && self.typing() && self.queue.iter().any(|c| !c.is_apart()) {
            // Lo que se está escribiendo entra en el documento antes que la orden.
            self.confirming = true;
            self.ctx.request_repaint();
            return;
        }
        for c in std::mem::take(&mut self.queue) {
            self.run(c);
        }
    }
}

/// Nombre de archivo válido en Windows a partir del nombre del proyecto.
pub fn file_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let s = s.trim().trim_end_matches('.');
    if s.is_empty() {
        "labaxis".into()
    } else {
        s.into()
    }
}

impl App {
    /// Ventana real, con su tarjeta gráfica vigilada.
    pub fn open(cc: &eframe::CreationContext<'_>, settings: Settings, mut start: Start) -> App {
        let gpu = cc.wgpu_render_state.as_ref();
        if let Some(s) = gpu {
            start.backend = format!("{:?}", s.adapter.get_info().backend);
        }
        let mut app = App::new(&cc.egui_ctx, settings, start);
        if let Some(s) = gpu {
            app.health = crate::revive::Health::watch(&s.device, &cc.egui_ctx);
        }
        app
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        if !self.check_device() {
            self.frame(ui);
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        Tokens::current(&self.ctx, self.settings.dark)
            .canvas
            .to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        self.server = None;
        if let Some(s) = &mut self.safety {
            s.finish();
        }
    }
}
