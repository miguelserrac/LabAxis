//! Disposición de la ventana: barras, resultados y avisos.

use crate::{
    app::{App, Cmd, NOTICE},
    cards::column,
    drawer::{link, message, Tab},
    forms::Part,
    help::{mark, Topic},
    icons::{self, Icon},
    stage::{status_color, status_icon},
    theme::{self, Tokens},
    widgets::{card, elide, heading, kv, tabs, Btn, Kind},
};
use egui::{
    pos2, vec2, Align, Align2, Area, CornerRadius, FontId, Frame, Id, Label, Layout, Margin, Order,
    Panel, Popup, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
};
use labaxis_core::{
    examples,
    jobs::{self, Outcome},
    report,
    table::{self, pretty_cell, status_name, Cell},
    Lang, Module,
};
use labaxis_data::base;
use labaxis_mcp::ServerState;
use labaxis_solve::{build::record, report::Status};

impl App {
    pub fn layout(&mut self, ui: &mut Ui) {
        let t = Tokens::of(ui);
        let bar = |x: i8, y: i8| {
            Frame::new()
                .fill(t.panel)
                .inner_margin(Margin::symmetric(x, y))
        };
        Panel::top("top")
            .exact_size(44.0)
            .frame(bar(12, 0))
            .show(ui, |ui| self.top_bar(ui));
        Panel::bottom("status")
            .exact_size(24.0)
            .frame(bar(12, 0))
            .show(ui, |ui| self.status_bar(ui));
        // En una ventana estrecha la gráfica manda sobre los paneles.
        let room = ui.available_width();
        let mut open = self.settings.left;
        Panel::left("left")
            .default_size(300.0)
            .size_range(250.0..=420.0_f32.min(room * 0.4).max(250.0))
            .frame(bar(0, 0))
            .show_collapsible(ui, &mut open, |ui| self.left_panel(ui));
        let mut open = self.right_open(room);
        Panel::right("right")
            .default_size(300.0)
            .size_range(240.0..=440.0_f32.min(room * 0.4).max(240.0))
            .frame(bar(0, 0))
            .show_collapsible(ui, &mut open, |ui| self.right_panel(ui));
        let mut open = self.settings.drawer;
        let tall = ui.available_height();
        Panel::bottom("drawer")
            .default_size(200.0)
            .size_range(110.0..=(tall * 0.6).max(110.0))
            .frame(bar(0, 0))
            .show_collapsible(ui, &mut open, |ui| self.drawer(ui));
        self.center(ui);
    }

    /// Con los dos paneles abiertos en poco espacio, el de resultados se aparta.
    pub fn right_open(&self, room: f32) -> bool {
        self.settings.right && room > if self.settings.left { 1060.0 } else { 760.0 }
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let t = Tokens::of(ui);
        let full = ui.max_rect();
        let wide = full.width() > 1340.0;
        // En la ventana mínima no caben el rótulo ni el nombre del proyecto.
        let tight = full.width() < 1020.0;
        let btn = |ui: &mut Ui, icon, text: &str, hint: &str| {
            Btn::new(text)
                .with(icon)
                .kind(Kind::Ghost)
                .hint(hint)
                .show(ui)
        };
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.add(egui::Image::new(&self.icon).fit_to_exact_size(vec2(22.0, 22.0)));
            ui.add_space(3.0);
            if !tight {
                ui.label(RichText::new("LabAxis").font(theme::strong(14.0)));
                ui.add_space(6.0);
            }
            let name = self.name();
            let room = match (wide, tight) {
                (true, _) => 180.0,
                (_, true) => 52.0,
                _ => 110.0,
            };
            let g = elide(ui, &name, FontId::proportional(12.5), t.text2, room);
            let (r, resp) = ui.allocate_exact_size(g.size() + vec2(8.0, 6.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, theme::RADIUS, t.hover);
            }
            ui.painter().galley(r.min + vec2(4.0, 3.0), g, t.text2);
            let hint = l.t("Título y notas del proyecto", "Project title and notes");
            if resp.on_hover_text(format!("{name}\n{hint}")).clicked() {
                self.exec(Cmd::Project);
            }
            let hint = l.t("Proyecto nuevo (Ctrl+N)", "New project (Ctrl+N)");
            if btn(ui, Icon::New, "", hint).clicked() {
                self.exec(Cmd::New);
            }
            let open = btn(ui, Icon::Open, "", l.t("Abrir (Ctrl+O)", "Open (Ctrl+O)"));
            if self.settings.recent.is_empty() {
                if open.clicked() {
                    self.exec(Cmd::Open);
                }
            } else {
                self.recent_menu(&open);
            }
            let hint = l.t("Guardar (Ctrl+S)", "Save (Ctrl+S)");
            if btn(ui, Icon::Save, "", hint).clicked() {
                self.exec(Cmd::Save);
            }
            let text = if wide {
                l.t("Ejemplos", "Examples")
            } else {
                ""
            };
            let hint = l.t("Ejemplos listos para usar", "Ready-made examples");
            let r = btn(ui, Icon::Demo, text, hint);
            self.examples_menu(&r);
            ui.add_space(4.0);
            let mut m = self.doc.module;
            let w = if wide { 520.0 } else { 440.0 };
            let size = vec2(w, 30.0);
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let items = Module::ALL.map(|m| (m, m.name(l).to_owned()));
                tabs(ui, &mut m, &items);
            });
            if m != self.doc.module {
                self.exec(Cmd::Module(m));
            }
            let left = ui.cursor().left();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if btn(ui, Icon::Settings, "", l.t("Ajustes", "Settings")).clicked() {
                    self.exec(Cmd::Settings);
                }
                let (icon, hint) = if self.settings.dark {
                    (Icon::Sun, l.t("Tema claro", "Light theme"))
                } else {
                    (Icon::Moon, l.t("Tema oscuro", "Dark theme"))
                };
                if btn(ui, icon, "", hint).clicked() {
                    self.exec(Cmd::Theme);
                }
                let (code, other) = match l {
                    Lang::Es => ("ES", Lang::En),
                    Lang::En => ("EN", Lang::Es),
                };
                let hint = l.t("Switch to English", "Cambiar a español");
                let b = Btn::new(code).kind(Kind::Ghost).hint(hint);
                if b.show(ui).clicked() {
                    self.exec(Cmd::Lang(other));
                }
                self.mcp_pill(ui);
                let text = if wide { l.t("Exportar", "Export") } else { "" };
                let hint = l.t("Exportar (Ctrl+E)", "Export (Ctrl+E)");
                if btn(ui, Icon::Export, text, hint).clicked() {
                    self.exec(Cmd::Export);
                }
                let right = ui.cursor().right();
                self.search_box(ui, left, right, full);
            });
        });
        let y = full.bottom() - 0.5;
        ui.painter()
            .hline(full.x_range(), y, Stroke::new(1.0, t.border));
    }

    fn recent_menu(&mut self, at: &egui::Response) {
        let l = self.lang();
        Popup::menu(at).show(|ui| {
            ui.set_min_width(260.0);
            let open = l.t("Abrir…", "Open…");
            if crate::widgets::menu_item(ui, Icon::Open, open, "Ctrl+O", false) {
                self.exec(Cmd::Open);
            }
            ui.separator();
            for p in self.settings.recent.clone() {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
                let name = name.unwrap_or_default();
                if crate::widgets::menu_item(ui, Icon::Clock, &name, "", false) {
                    self.exec(Cmd::OpenPath(p));
                }
            }
        });
    }

    fn examples_menu(&mut self, at: &egui::Response) {
        let l = self.lang();
        Popup::menu(at).show(|ui| {
            let t = Tokens::of(ui);
            ui.set_width(360.0);
            let h = (ui.ctx().content_rect().height() - 90.0).clamp(200.0, 620.0);
            ScrollArea::vertical().max_height(h).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for m in Module::ALL {
                    ui.add_space(5.0);
                    ui.horizontal(|ui| {
                        ui.add_space(9.0);
                        heading(ui, m.name(l));
                    });
                    for e in examples::all().iter().filter(|e| e.module == m) {
                        let size = vec2(ui.available_width(), 40.0);
                        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, theme::RADIUS, t.hover);
                        }
                        let w = r.width() - 18.0;
                        let g = elide(ui, e.name(l), theme::strong(12.5), t.text, w);
                        ui.painter().galley(r.min + vec2(9.0, 4.0), g, t.text);
                        let about = l.t(e.about[0], e.about[1]);
                        let g = elide(ui, about, FontId::proportional(11.0), t.text2, w);
                        ui.painter().galley(r.min + vec2(9.0, 21.0), g, t.text2);
                        if resp.on_hover_text(about).clicked() {
                            self.exec(Cmd::Example(e.id));
                            ui.close();
                        }
                    }
                }
            });
        });
    }

    fn search_box(&mut self, ui: &mut Ui, left: f32, right: f32, full: Rect) {
        let room = right - left - 16.0;
        let t = Tokens::of(ui);
        let hint = self.t("Buscar", "Search");
        if room < 60.0 {
            return;
        }
        let w = room.min(230.0);
        let r = Rect::from_center_size(pos2(right - 8.0 - w / 2.0, full.center().y), vec2(w, 26.0));
        let resp = ui.interact(r, ui.scope_id().with("search"), Sense::click());
        let line = if resp.hovered() { t.muted } else { t.border };
        let p = ui.painter();
        p.rect(
            r,
            theme::RADIUS,
            t.card,
            Stroke::new(1.0, line),
            StrokeKind::Inside,
        );
        let i = Rect::from_center_size(pos2(r.left() + 15.0, r.center().y), vec2(14.0, 14.0));
        icons::paint(p, i, Icon::Search, t.text2);
        if w > 90.0 {
            let g = elide(ui, hint, FontId::proportional(12.0), t.muted, w - 80.0);
            p.galley(
                pos2(r.left() + 28.0, r.center().y - g.size().y / 2.0),
                g,
                t.muted,
            );
        }
        if w > 130.0 {
            let at = pos2(r.right() - 9.0, r.center().y);
            p.text(
                at,
                Align2::RIGHT_CENTER,
                "Ctrl+K",
                theme::mono(10.0),
                t.muted,
            );
        }
        let tip = self.t(
            "Buscar sustancias, ejemplos y acciones (Ctrl+K)",
            "Search substances, examples and actions (Ctrl+K)",
        );
        if resp.on_hover_text(tip).clicked() {
            self.exec(Cmd::Palette);
        }
    }

    fn mcp_pill(&mut self, ui: &mut Ui) {
        let t = Tokens::of(ui);
        let l = self.lang();
        let state = self.hub.server.lock().clone();
        let mut port = self.mcp.port;
        let (dot, text) = match state {
            ServerState::Running(a) => {
                port = a.port();
                (
                    t.good_text(),
                    l.t("Servidor MCP activo", "MCP server running").to_owned(),
                )
            }
            ServerState::Off => (
                t.muted,
                l.t("Servidor MCP desactivado", "MCP server disabled")
                    .to_owned(),
            ),
            ServerState::PortTaken(p) => (t.warn_text(), port_taken(p, l)),
            ServerState::Failed(e) => (t.alert_text(), e),
        };
        let g = ui
            .painter()
            .layout_no_wrap(format!("MCP :{port}"), theme::mono(11.0), t.text);
        let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 30.0, 24.0), Sense::click());
        let line = if resp.hovered() { t.muted } else { t.border };
        let p = ui.painter();
        p.rect(
            r,
            CornerRadius::same(12),
            t.card,
            Stroke::new(1.0, line),
            StrokeKind::Inside,
        );
        p.circle_filled(pos2(r.left() + 12.0, r.center().y), 3.5, dot);
        p.galley(
            pos2(r.left() + 20.0, r.center().y - g.size().y / 2.0),
            g,
            t.text,
        );
        if resp.on_hover_text(text).clicked() {
            self.exec(Cmd::Mcp);
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let t = Tokens::of(ui);
        let l = self.lang();
        let r = ui.max_rect();
        ui.painter().hline(
            r.x_range().expand(12.0),
            r.top(),
            Stroke::new(1.0, t.border),
        );
        let text = |ui: &mut Ui, k: &str, v: String| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(RichText::new(k).size(11.0).color(t.muted));
            ui.label(RichText::new(v).font(theme::mono(11.0)).color(t.text2));
            ui.add_space(9.0);
        };
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let s = &self.doc.system;
            let solution = matches!(
                self.doc.module,
                Module::Equilibrium | Module::Diagrams | Module::Titration
            );
            if solution {
                text(
                    ui,
                    l.t("Sustancias", "Substances"),
                    s.inputs.len().to_string(),
                );
                text(
                    ui,
                    "T",
                    format!("{} °C", labaxis_chem::num::exact(s.celsius)),
                );
                let e = self.engine.shown().and_then(|r| {
                    r.values().find_map(|o| match &**o {
                        Outcome::Equilibrium(c) => c.value.as_ref().map(|v| v.species.len()),
                        _ => None,
                    })
                });
                if let Some(n) = e {
                    text(ui, l.t("Especies", "Species"), n.to_string());
                }
            }
            let used = self.engine.shown().map_or(0, |r| jobs::constants(r).len());
            if used > 0 {
                text(ui, l.t("Constantes", "Constants"), used.to_string());
            }
            if self.doc.module == Module::Kinetics {
                text(
                    ui,
                    l.t("Especies", "Species"),
                    self.doc.kinetics.setup.initial.len().to_string(),
                );
                text(
                    ui,
                    l.t("Experimentos", "Experiments"),
                    self.doc.kinetics.data.len().to_string(),
                );
            }
            if self.engine.busy() {
                let c = l.t("Calculando…", "Calculating…");
                ui.label(RichText::new(c).size(11.0).color(t.accent_text));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let items = [
                    (
                        Icon::Panel,
                        self.settings.right,
                        l.t("Resultados", "Results"),
                        Cmd::Right,
                    ),
                    (
                        Icon::Table,
                        self.settings.drawer,
                        l.t("Tabla y avisos (Ctrl+J)", "Table and messages (Ctrl+J)"),
                        Cmd::Drawer,
                    ),
                    (
                        Icon::Left,
                        self.settings.left,
                        l.t("Datos de entrada (Ctrl+B)", "Inputs (Ctrl+B)"),
                        Cmd::Left,
                    ),
                ];
                for (icon, on, hint, c) in items {
                    if Btn::icon(icon)
                        .active(on)
                        .height(19.0)
                        .hint(hint)
                        .show(ui)
                        .clicked()
                    {
                        self.exec(c);
                    }
                }
                ui.add_space(8.0);
                let mb = self.memory.1 as f64 / 1_048_576.0;
                // Con la disposición inversa el valor precede a la etiqueta.
                let mut item = |v: String, k: &str| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(RichText::new(v).font(theme::mono(11.0)).color(t.text2));
                    ui.label(RichText::new(k).size(11.0).color(t.muted));
                    ui.add_space(9.0);
                };
                // En una captura no hay fotogramas que contar.
                if self.live {
                    item(format!("{mb:.0} MB"), "RAM");
                    if !self.backend.is_empty() {
                        item(self.backend.clone(), "GPU");
                    }
                    item(format!("{:.0}", 1000.0 / self.frame_ms.max(0.1)), "FPS");
                }
            });
        });
    }

    fn right_panel(&mut self, ui: &mut Ui) {
        let area = ScrollArea::vertical().auto_shrink(false);
        area.show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.results(ui);
                    self.record(ui);
                    self.about_project(ui);
                });
        });
    }

    /// Estado, avisos y cifras principales.
    fn results(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let t = Tokens::of(ui);
        let Some(r) = self.engine.shown().cloned() else {
            return heading(ui, l.t("Calculando…", "Calculating…"));
        };
        let Some(s) = jobs::status(&r) else { return };
        ui.horizontal(|ui| {
            let c = status_color(s, &t);
            let (i, _) = ui.allocate_exact_size(vec2(17.0, 17.0), Sense::hover());
            icons::paint(ui.painter(), i, status_icon(s), c);
            ui.label(
                RichText::new(status_name(s, l))
                    .font(theme::strong(14.0))
                    .color(c),
            );
            mark(ui, Topic::Status, l);
        });
        let (w, _) = jobs::messages(&r);
        if s == Status::Verified {
            let ok = l.t(
                "Los balances de masa y de carga cuadran.",
                "Mass and charge balances close.",
            );
            let solved = r.values().any(|o| {
                matches!(
                    &**o,
                    Outcome::Equilibrium(_)
                        | Outcome::Curves(_)
                        | Outcome::Titration(_)
                        | Outcome::Pourbaix(_)
                )
            });
            if solved {
                ui.label(RichText::new(ok).size(11.5).color(t.text2));
            }
        }
        for m in w.iter().take(3) {
            message(ui, Icon::Warning, status_color(s, &t), m.text(l));
        }
        if w.len() > 3 {
            let more = format!(
                "{} ({})",
                l.t("Ver todos los avisos", "See all messages"),
                w.len()
            );
            if link(ui, &more) {
                self.exec(Cmd::Show(Tab::Messages));
            }
        }
        for (slot, o) in &r {
            let list = report::highlights(o, l);
            // En los cálculos, las cifras ya ocupan el centro.
            if list.is_empty() || matches!(&**o, Outcome::Calc(_)) {
                continue;
            }
            ui.add_space(8.0);
            let fit = matches!(
                slot,
                jobs::Slot::TitrationFit | jobs::Slot::KineticFit | jobs::Slot::ThermoFit
            );
            heading(
                ui,
                if fit {
                    l.t("Ajuste", "Fit")
                } else {
                    l.t("Resultado", "Result")
                },
            );
            card(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                for (k, v) in &list {
                    kv(ui, k, v);
                }
            });
        }
    }

    /// Ficha de lo elegido en la gráfica, la tabla o el buscador.
    fn record(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let t = Tokens::of(ui);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            heading(ui, l.t("Procedencia", "Provenance"));
            mark(ui, Topic::Constants, l);
        });
        let Some(name) = self.selected.clone() else {
            let hint = l.t(
                "Pulsa una curva, una fila de la tabla o una sustancia para ver de dónde sale su constante.",
                "Click a curve, a table row or a substance to see where its constant comes from.",
            );
            ui.label(RichText::new(hint).size(11.5).color(t.text2));
            return;
        };
        let used = self.engine.shown().map(jobs::constants).unwrap_or_default();
        let b = base();
        let c = used.into_iter().find(|c| c.name == name);
        let c = c.or_else(|| {
            let r = b.phase(&name).or_else(|| b.species(&name))?;
            Some(record(r, self.doc.system.celsius))
        });
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let shown = crate::forms::shown(&name);
                let title = Label::new(RichText::new(shown).font(theme::strong(14.0)));
                ui.add(title.wrap());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let hint = l.t("Cerrar la ficha", "Close the record");
                    if Btn::icon(Icon::Close)
                        .height(20.0)
                        .hint(hint)
                        .show(ui)
                        .clicked()
                    {
                        self.selected = None;
                    }
                });
            });
            let common = crate::forms::common_name(&name, l);
            if !common.is_empty() {
                ui.label(RichText::new(common).size(12.0).color(t.text2));
            }
            let Some(c) = c else {
                let own = b.master(&name).is_some();
                let text = if own {
                    l.t(
                        "Es una especie de referencia de la base: su log K es 0 por definición y las demás se escriben a partir de ella.",
                        "It is a reference species of the database: its log K is 0 by definition and the others are written from it.",
                    )
                } else {
                    l.t(
                        "No interviene ninguna constante de equilibrio de la base.",
                        "No equilibrium constant from the database is involved.",
                    )
                };
                ui.label(RichText::new(text).size(12.0));
                return;
            };
            let x = table::constants(std::slice::from_ref(&c), l);
            for (i, (k, v)) in x.columns.iter().zip(&x.rows[0]).enumerate().skip(1) {
                if *v == Cell::Empty {
                    continue;
                }
                ui.add_space(1.0);
                let v = pretty_cell(i, k, v);
                let k = column(k);
                if v.chars().count() < 16 && k.chars().count() < 26 {
                    kv(ui, &k, &v);
                } else {
                    ui.label(RichText::new(k).size(11.0).color(t.text2));
                    ui.add(
                        Label::new(RichText::new(v).size(12.0))
                            .wrap()
                            .selectable(true),
                    );
                }
            }
        });
        if self.doc.module == Module::Equilibrium || self.doc.module == Module::Diagrams {
            let b = l.t("Usar otra constante", "Use another constant");
            if link(ui, b) {
                self.forms.show(self.doc.module, Part::Constants);
                self.settings.left = true;
            }
        }
    }

    fn about_project(&mut self, ui: &mut Ui) {
        let notes = self.doc.notes.trim().to_owned();
        if notes.is_empty() {
            return;
        }
        let l = self.lang();
        let t = Tokens::of(ui);
        ui.add_space(10.0);
        heading(ui, l.t("Notas", "Notes"));
        ui.add(Label::new(RichText::new(notes).size(12.0).color(t.text2)).wrap());
    }

    pub fn show_notices(&mut self) {
        if self.notices.is_empty() {
            return;
        }
        let ctx = self.ctx.clone();
        let t = Tokens::current(&ctx, self.settings.dark);
        let l = self.lang();
        let screen = ctx.content_rect();
        let last = self.hub.session.lock().last_step();
        let mut undo = false;
        let mut close = None;
        Area::new(Id::unique("notices"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -36.0))
            .show(&ctx, |ui| {
                ui.set_max_width(560.0_f32.min(screen.width() - 40.0));
                for (i, n) in self.notices.iter().enumerate() {
                    let left = 1.0 - n.at.elapsed().as_secs_f32() / NOTICE.as_secs_f32();
                    let edge = if n.error { theme::ALERT } else { t.border };
                    Frame::new()
                        .fill(t.panel)
                        .stroke(Stroke::new(1.0, edge))
                        .corner_radius(6)
                        .shadow(ui.visuals().popup_shadow)
                        .inner_margin(Margin::symmetric(12, 8))
                        .multiply_with_opacity((left * 8.0).clamp(0.0, 1.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let c = if n.error { t.alert_text() } else { t.text };
                                let room = ui.available_width() - 100.0;
                                let text = Label::new(RichText::new(&n.text).color(c)).wrap();
                                ui.scope(|ui| {
                                    ui.set_max_width(room.max(120.0));
                                    ui.add(text);
                                });
                                let own = n.undo.is_some() && n.undo == last;
                                if own && link(ui, l.t("Deshacer", "Undo")) {
                                    undo = true;
                                    close = Some(i);
                                }
                                let b = Btn::icon(Icon::Close).height(20.0);
                                if b.hint(l.t("Cerrar", "Close")).show(ui).clicked() {
                                    close = Some(i);
                                }
                            });
                        });
                }
            });
        if let Some(i) = close {
            self.notices.remove(i);
        }
        if undo {
            self.exec(Cmd::Undo);
        }
    }
}

pub fn port_taken(p: u16, l: Lang) -> String {
    let es = format!("El puerto {p} lo usa otro programa, quizá otra ventana de LabAxis. Ciérrala o cambia el puerto.");
    let en = format!("Port {p} is used by another program, perhaps another LabAxis window. Close it or change the port.");
    match l {
        Lang::Es => es,
        Lang::En => en,
    }
}
