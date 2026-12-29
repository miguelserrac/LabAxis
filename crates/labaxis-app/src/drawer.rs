//! Panel inferior: tabla, avisos, constantes usadas y registro MCP.

use crate::{
    app::{App, Cmd},
    cards::column,
    icons::{self, Icon},
    theme::{self, Tokens},
    widgets::{self, combo, elide, Btn, Kind},
};
use egui::{
    pos2, vec2, Align, FontId, Label, Layout, Rect, RichText, ScrollArea, Sense, Stroke, Ui,
};
use labaxis_core::{
    jobs,
    table::{self, pretty_cell, Cell, Table},
    Lang,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Table,
    Messages,
    Constants,
    Log,
}

/// Tablas del último resultado.
#[derive(Default)]
pub struct TableCache {
    key: Option<(u64, Lang)>,
    tables: Vec<Table>,
    constants: Table,
    /// Tabla elegida, por su identificador.
    chosen: String,
    /// Ancho de cada columna de la tabla a la vista.
    widths: Vec<f32>,
    measured: Option<(u64, Lang, String)>,
}

impl TableCache {
    pub fn list(&self) -> &[Table] {
        &self.tables
    }
}

const ROW: f32 = 22.0;

impl App {
    /// Pone al día las tablas; solo con resultados del documento actual.
    pub fn refresh_tables(&mut self) {
        let l = self.lang();
        let key = (self.engine.generation, l);
        let Some(r) = self.engine.exact() else { return };
        if self.table.key != Some(key) {
            self.table.tables = table::tables(&self.doc, r, l);
            self.table.constants = table::constants(&jobs::constants(r), l);
            self.table.key = Some(key);
        }
    }

    pub fn drawer(&mut self, ui: &mut Ui) {
        self.refresh_tables();
        let l = self.lang();
        let r = ui.max_rect();
        // Sin esto el panel se encoge para siempre en cuanto tiene poco que mostrar.
        ui.expand_to_include_rect(r);
        let (w, n) = self.engine.shown().map(jobs::messages).unwrap_or_default();
        // Las tablas guardadas son del último resultado, no de lo que se calcula.
        let ready = self.engine.shown().is_some();
        let wait = l.t("Calculando…", "Calculating…");
        let count = |s: &str, n: usize| {
            if n > 0 {
                format!("{s} ({n})")
            } else {
                s.to_owned()
            }
        };
        ui.horizontal(|ui| {
            ui.set_height(30.0);
            ui.add_space(6.0);
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let log = self.hub.log.lock().len();
                let items = [
                    (Tab::Table, l.t("Tabla", "Table").to_owned()),
                    (
                        Tab::Messages,
                        count(l.t("Avisos", "Messages"), w.len() + n.len()),
                    ),
                    (
                        Tab::Constants,
                        count(
                            l.t("Constantes usadas", "Constants used"),
                            self.table.constants.rows.len() * usize::from(ready),
                        ),
                    ),
                    (Tab::Log, count(l.t("Registro MCP", "MCP log"), log)),
                ];
                let width = 440.0_f32.min(ui.available_width() - 40.0);
                ui.allocate_ui(vec2(width, 30.0), |ui| {
                    ui.horizontal(|ui| widgets::tabs(ui, &mut self.tab, &items));
                });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.0);
                let hint = l.t("Ocultar el panel (Ctrl+J)", "Hide the panel (Ctrl+J)");
                if Btn::icon(Icon::Down).hint(hint).show(ui).clicked() {
                    self.exec(Cmd::Drawer);
                }
                let some = !self.table.tables.is_empty() && self.engine.exact().is_some();
                if self.tab == Tab::Table && some {
                    let items: Vec<_> = self
                        .table
                        .tables
                        .iter()
                        .map(|t| (t.id.to_owned(), t.name.clone()))
                        .collect();
                    if !items.iter().any(|i| i.0 == self.table.chosen) {
                        self.table.chosen.clone_from(&items[0].0);
                    }
                    let hint = l.t("Copiar la tabla como CSV", "Copy the table as CSV");
                    if Btn::icon(Icon::Copy).hint(hint).show(ui).clicked() {
                        if let Some(t) =
                            self.table.tables.iter().find(|t| t.id == self.table.chosen)
                        {
                            ui.ctx().copy_text(t.csv());
                            self.notify(l.t("Tabla copiada como CSV.", "Table copied as CSV."));
                        }
                    }
                    if items.len() > 1 {
                        let w = (ui.available_width() - 6.0).clamp(80.0, 190.0);
                        combo(ui, "table", &mut self.table.chosen, &items, w);
                    }
                }
            });
        });
        let y = ui.cursor().top() - ui.spacing().item_spacing.y / 2.0;
        ui.painter()
            .hline(r.x_range(), y, Stroke::new(1.0, Tokens::of(ui).border));
        match self.tab {
            Tab::Table => {
                let k = self
                    .table
                    .tables
                    .iter()
                    .position(|t| t.id == self.table.chosen);
                match k.or((!self.table.tables.is_empty()).then_some(0)) {
                    _ if !ready => widgets::empty(ui, wait),
                    Some(i) => {
                        let t = std::mem::take(&mut self.table.tables[i]);
                        self.grid(ui, &t);
                        self.table.tables[i] = t;
                    }
                    None => {
                        widgets::empty(ui, l.t("No hay datos que mostrar.", "No data to show."))
                    }
                }
            }
            Tab::Messages if !ready => widgets::empty(ui, wait),
            Tab::Constants if !ready => widgets::empty(ui, wait),
            Tab::Constants => {
                let t = std::mem::take(&mut self.table.constants);
                if t.rows.is_empty() {
                    let none = l.t(
                        "Este cálculo no usa constantes de equilibrio.",
                        "This calculation uses no equilibrium constants.",
                    );
                    widgets::empty(ui, none);
                } else {
                    self.grid(ui, &t);
                }
                self.table.constants = t;
            }
            Tab::Messages => self.messages(ui, &w, &n),
            Tab::Log => self.log(ui),
        }
    }

    fn messages(&mut self, ui: &mut Ui, w: &[labaxis_core::Msg], n: &[labaxis_core::Msg]) {
        let l = self.lang();
        let t = Tokens::of(ui);
        if w.is_empty() && n.is_empty() {
            let none = l.t("Sin avisos.", "No messages.");
            return widgets::empty(ui, none);
        }
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(12, 4))
                .show(ui, |ui| {
                    let icon = [(w, Icon::Warning, t.warn_text()), (n, Icon::Text, t.text2)];
                    for (list, icon, c) in icon {
                        for m in list {
                            message(ui, icon, c, m.text(l));
                        }
                    }
                });
        });
    }

    fn log(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let t = Tokens::of(ui);
        let log = self.hub.log.lock();
        if log.is_empty() {
            let none = l.t(
                "Aquí se anota lo que hacen los clientes MCP conectados.",
                "Everything connected MCP clients do is listed here.",
            );
            return widgets::empty(ui, none);
        }
        let n = log.len();
        let area = ScrollArea::vertical()
            .auto_shrink(false)
            .stick_to_bottom(true);
        area.show_rows(ui, 18.0, n, |ui, range| {
            for e in log.range(range) {
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(&e.time)
                            .font(theme::mono(11.0))
                            .color(t.muted),
                    );
                    let c = if e.ok { t.text } else { t.alert_text() };
                    ui.label(RichText::new(&e.tool).font(theme::mono(11.0)).color(c));
                    let d = format!("{} · {} ms", e.detail, e.ms);
                    ui.add(Label::new(RichText::new(d).size(11.5).color(t.text2)).truncate());
                });
            }
        });
    }

    /// Tabla con cabecera fija; solo dibuja las filas a la vista.
    fn grid(&mut self, ui: &mut Ui, x: &Table) {
        let t = Tokens::of(ui);
        let l = self.lang();
        let head = theme::strong(11.5);
        let (num, text) = (theme::mono(11.5), FontId::proportional(12.0));
        let key = (self.engine.generation, l, x.id.to_owned());
        if self.table.measured.as_ref() != Some(&key) {
            let measure =
                |s: String, f: &FontId| ui.painter().layout_no_wrap(s, f.clone(), t.text).size().x;
            let step = (x.rows.len() / 60).max(1);
            self.table.widths = (0..x.columns.len())
                .map(|i| {
                    let mut w = measure(column(&x.columns[i]), &head);
                    for r in x.rows.iter().step_by(step) {
                        let c = &r[i];
                        let f = if matches!(c, Cell::Num(_)) {
                            &num
                        } else {
                            &text
                        };
                        w = w.max(measure(pretty_cell(i, &x.columns[i], c), f));
                    }
                    w.min(320.0) + 24.0
                })
                .collect();
            self.table.measured = Some(key);
        }
        let widths = self.table.widths.clone();
        let total: f32 = widths.iter().sum();
        let named = x
            .rows
            .first()
            .is_some_and(|r| matches!(r.first(), Some(Cell::Text(_))));
        let mut pick = None;
        ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
            let full = total.max(ui.available_width());
            ui.set_width(full);
            ui.spacing_mut().item_spacing.y = 0.0;
            let (r, _) = ui.allocate_exact_size(vec2(full, ROW), Sense::hover());
            let mut left = r.left() + 12.0;
            for (c, w) in x.columns.iter().zip(&widths) {
                let g = elide(ui, &column(c), head.clone(), t.text2, w - 8.0);
                ui.painter()
                    .galley(pos2(left, r.center().y - g.size().y / 2.0), g, t.text2);
                left += w;
            }
            ui.painter()
                .hline(r.x_range(), r.bottom(), Stroke::new(1.0, t.border));
            let area = ScrollArea::vertical().id_salt(x.id).auto_shrink(false);
            area.show_rows(ui, ROW, x.rows.len(), |ui, range| {
                for row in &x.rows[range] {
                    let (r, resp) = ui.allocate_exact_size(vec2(full, ROW), Sense::click());
                    let name = match row.first() {
                        Some(Cell::Text(s)) if named => Some(s),
                        _ => None,
                    };
                    let on = name.is_some() && name == self.selected.as_ref();
                    if on || resp.hovered() {
                        let c = if on { t.selection } else { t.hover };
                        ui.painter().rect_filled(r, 0, c);
                    }
                    let mut left = r.left() + 12.0;
                    for (i, (c, w)) in row.iter().zip(&widths).enumerate() {
                        let f = if matches!(c, Cell::Num(_)) {
                            &num
                        } else {
                            &text
                        };
                        let ink = if *c == Cell::Empty { t.muted } else { t.text };
                        let g = elide(
                            ui,
                            &pretty_cell(i, &x.columns[i], c),
                            f.clone(),
                            ink,
                            w - 10.0,
                        );
                        ui.painter()
                            .galley(pos2(left, r.center().y - g.size().y / 2.0), g, ink);
                        left += w;
                    }
                    if resp.clicked() {
                        pick = name.cloned();
                    }
                }
            });
        });
        if pick.is_some() {
            self.selected = pick;
        }
    }
}

/// Texto con icono que ocupa lo que necesite.
pub fn message(ui: &mut Ui, icon: Icon, c: egui::Color32, text: &str) {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(15.0, 18.0), Sense::hover());
        icons::paint(
            ui.painter(),
            Rect::from_center_size(r.center(), vec2(13.0, 13.0)),
            icon,
            c,
        );
        ui.add(
            Label::new(RichText::new(text).size(12.5))
                .wrap()
                .selectable(true),
        );
    });
}

/// Botón que abre una pestaña del panel.
pub fn link(ui: &mut Ui, text: &str) -> bool {
    Btn::new(text)
        .kind(Kind::Ghost)
        .height(22.0)
        .show(ui)
        .clicked()
}
