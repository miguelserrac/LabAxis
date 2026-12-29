//! Centro de la ventana: la gráfica con sus gestos y la lectura del cursor.

use crate::{
    app::{App, Cmd},
    cards,
    drawer::Tab,
    icons::{self, Icon},
    paint,
    theme::{self, Tokens},
    widgets::{elide, Btn},
};
use egui::{
    pos2, vec2, Align2, CentralPanel, CursorIcon, FontId, Frame, Key, Margin, Pos2, Rect, RichText,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, UiBuilder,
};
use labaxis_core::{
    document::PlotView,
    jobs,
    plot::{figure, Figure, Trace},
    scene::{self, Scene, Style},
    table::status_name,
    Document, Lang,
};
use labaxis_solve::report::Status;
use std::sync::Arc;

/// De qué salen la figura y la escena que hay dibujadas.
#[derive(Clone)]
struct Source {
    generation: u64,
    doc: Arc<Document>,
    lang: Lang,
}

#[derive(Default)]
pub struct Stage {
    key: Option<Source>,
    figure: Option<Figure>,
    scene: Scene,
    look: Option<(PlotView, [f32; 2], bool)>,
    zones: Option<TextureHandle>,
    /// Esquina en la que empezó el recuadro de ampliación.
    corner: Option<Pos2>,
}

impl Stage {
    pub fn has_plot(&self) -> bool {
        self.figure.is_some()
    }
}

/// Hueco para las barras flotantes.
const TOP: f32 = 42.0;

impl App {
    pub fn stage(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let t = Tokens::of(ui);
        let full = ui.available_rect_before_wrap();
        if let Some(r) = self.engine.exact() {
            let k = self.stage.key.as_ref();
            let same = k.is_some_and(|k| {
                k.generation == self.engine.generation
                    && k.lang == l
                    && Arc::ptr_eq(&k.doc, &self.doc)
            });
            if !same {
                let f = figure(&self.doc, self.doc.module, r, l);
                if f != self.stage.figure {
                    self.stage.figure = f;
                    self.stage.look = None;
                }
                self.stage.key = Some(Source {
                    generation: self.engine.generation,
                    doc: self.doc.clone(),
                    lang: l,
                });
            }
        }
        // Lo anterior solo sirve de puente si es del mismo módulo.
        let ready = self
            .stage
            .key
            .as_ref()
            .is_some_and(|k| k.doc.module == self.doc.module && self.engine.shown().is_some());
        if !ready {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(60));
            busy(ui, full, &t, l.t("Calculando…", "Calculating…"));
            return;
        }
        let status = self.engine.shown().and_then(jobs::status);
        if status == Some(Status::NoSolution) && self.stage.figure.is_none() {
            self.failure(ui, full);
        } else if self.stage.figure.is_some() {
            self.plot(ui, full);
        } else if let Some(r) = self.engine.shown().cloned() {
            let area = full.with_min_y(full.top() + TOP).shrink2(vec2(20.0, 4.0));
            ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    cards::show(ui, &self.doc, self.doc.module, &r, l);
                });
            });
        }
        self.bars(ui, full, status);
    }

    /// Por qué no hay resultado y cómo arreglarlo.
    fn failure(&mut self, ui: &mut Ui, full: Rect) {
        let l = self.lang();
        let t = Tokens::of(ui);
        let text: Vec<String> = self
            .engine
            .shown()
            .map(|r| jobs::messages(r).0)
            .unwrap_or_default()
            .iter()
            .map(|m| m.text(l).to_owned())
            .collect();
        let w = (full.width() - 48.0).min(520.0);
        let area = Rect::from_center_size(full.center(), vec2(w, full.height() * 0.5));
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            Frame::new()
                .fill(t.panel)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(8)
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    ui.set_width(w - 40.0);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        icons::paint(ui.painter(), r, Icon::Warning, t.alert_text());
                        let title = l.t("No hay solución que mostrar", "No solution to show");
                        ui.label(RichText::new(title).font(theme::strong(15.0)));
                    });
                    ui.add_space(4.0);
                    for x in text {
                        ui.label(RichText::new(x).size(13.0));
                    }
                    let why = l.t(
                        "LabAxis no enseña números que no hayan superado las comprobaciones.",
                        "LabAxis does not show numbers that failed the checks.",
                    );
                    ui.label(RichText::new(why).size(11.5).color(t.text2));
                });
        });
    }

    fn plot(&mut self, ui: &mut Ui, full: Rect) {
        let l = self.lang();
        let t = Tokens::of(ui);
        let area = full.with_min_y(full.top() + TOP).shrink2(vec2(6.0, 0.0));
        let area = area.with_max_y(full.bottom() - 6.0);
        let size = [area.width().max(80.0), area.height().max(80.0)];
        let view = self.doc.view(self.doc.module);
        let look = (view.clone(), size, t.dark);
        let fresh = self.engine.exact().is_some();
        let Some(fig) = self.stage.figure.as_ref() else {
            return;
        };
        if self.stage.look.as_ref() != Some(&look) && (fresh || self.stage.look.is_none()) {
            let style = Style {
                dark: t.dark,
                transparent: true,
                lang: l,
                titles: false,
            };
            let old = self.stage.look.take();
            self.stage.scene = scene::build(fig, &view, size, style, &paint::measure(ui.ctx()));
            // Mover el encuadre no cambia el mapa de zonas.
            if old.is_none_or(|o| o.2 != t.dark) {
                self.stage.zones = paint::texture(ui.ctx(), &self.stage.scene);
            }
            self.stage.look = Some(look);
        }
        let s = &self.stage.scene;
        let p = ui.painter_at(full);
        paint::paint(&p, s, area.min, self.stage.zones.as_ref());
        let resp = ui.interact(area, ui.scope_id().with("plot"), Sense::click_and_drag());
        let by = area.min.to_vec2();
        let local = |q: Pos2| [q.x - by.x, q.y - by.y];
        let mut next: Option<PlotView> = None;
        let mut pick = None;

        // Serie elegida, realzada.
        if let Some(key) = &self.selected {
            for (plot, f) in fig.plots.iter().zip(&s.frames) {
                for x in plot.series.iter().filter(|x| x.key == *key) {
                    if x.trace == Trace::Points || view.hidden.contains(key) {
                        continue;
                    }
                    let clip = p.with_clip_rect(paint::rect(f.rect, by));
                    let c = Style {
                        dark: t.dark,
                        transparent: true,
                        lang: l,
                        titles: false,
                    }
                    .series(x.color);
                    let mut run = Vec::new();
                    let flush = |run: &mut Vec<Pos2>| {
                        if run.len() > 1 {
                            let pts = std::mem::take(run);
                            let c = paint::color(c).gamma_multiply(0.28);
                            clip.add(Shape::line(pts, Stroke::new(8.0, c)));
                        }
                        run.clear();
                    };
                    for (a, b) in x.x.iter().zip(&x.y) {
                        if b.is_finite() {
                            run.push(pos2(f.px(*a), f.py(*b)) + by);
                        } else {
                            flush(&mut run);
                        }
                    }
                    flush(&mut run);
                }
            }
        }

        let at = resp.hover_pos().or(resp.interact_pointer_pos());
        let over = at.and_then(|q| s.frames.iter().position(|f| f.contains(local(q))));
        let entry = at.and_then(|q| {
            let q = local(q);
            let hit = |r: &[f32; 4]| {
                q[0] >= r[0] && q[0] <= r[0] + r[2] && q[1] >= r[1] && q[1] <= r[1] + r[3]
            };
            let mut all = s.frames.iter().flat_map(|f| &f.legend);
            all.find(|(r, _)| hit(r)).cloned()
        });
        if let Some((r, key)) = &entry {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            let r = paint::rect(*r, by).expand(1.0);
            p.rect_stroke(r, 4, Stroke::new(1.0, t.muted), StrokeKind::Outside);
            if resp.clicked() {
                let mut v = view.clone();
                if v.hidden.contains(key) {
                    v.hidden.retain(|h| h != key);
                } else {
                    v.hidden.push(key.clone());
                }
                next = Some(v);
            }
        }
        let shift = ui.input(|i| i.modifiers.shift);
        if let (Some(i), Some(q), None) = (over, at, &entry) {
            let f = &s.frames[i];
            let xy = f.at(local(q));
            let wheel = ui.input(|i| i.smooth_scroll_delta().y + i.zoom_delta().ln() * 200.0);
            if wheel.abs() > 0.1 && resp.hovered() {
                next = Some(zoomed(&view, f, i, xy, f64::from(-wheel / 220.0).exp()));
            } else if resp.double_clicked() {
                let v = PlotView {
                    x: None,
                    y: None,
                    ..view.clone()
                };
                next = Some(v);
            } else if resp.clicked() {
                pick = Some(near(&fig.plots[i], f, local(q), xy, &view));
            }
            if resp.drag_started() {
                self.stage.corner = shift.then_some(q);
            }
            if self.stage.corner.is_none() && !resp.dragged() {
                self.read(ui, &p, i, q, xy, by, &view);
            }
        }
        if let Some(a) = self.stage.corner {
            if let Some(q) = resp.interact_pointer_pos() {
                let r = Rect::from_two_pos(a, q);
                p.rect(
                    r,
                    0,
                    t.accent.gamma_multiply(0.12),
                    Stroke::new(1.0, t.accent),
                    StrokeKind::Inside,
                );
                if resp.drag_stopped() {
                    self.stage.corner = None;
                    let k = self
                        .stage
                        .scene
                        .frames
                        .iter()
                        .position(|f| f.contains(local(a)));
                    if let Some(i) = k.filter(|_| r.width() > 6.0 && r.height() > 6.0) {
                        let f = &self.stage.scene.frames[i];
                        let (p0, p1) = (f.at(local(r.left_bottom())), f.at(local(r.right_top())));
                        let mut v = view.clone();
                        v.x = Some([p0[0], p1[0]]);
                        if i == 0 {
                            v.y = Some([p0[1], p1[1]]);
                        }
                        next = Some(v);
                    }
                }
            } else {
                self.stage.corner = None;
            }
        } else if resp.dragged() && entry.is_none() {
            let d = resp.drag_delta();
            let from = resp.interact_pointer_pos().map(|q| local(q - d));
            let i = from.and_then(|q| self.stage.scene.frames.iter().position(|f| f.contains(q)));
            if let (Some(i), true) = (i, d.length_sq() > 0.0) {
                let f = &self.stage.scene.frames[i];
                let dx = f64::from(d.x / f.rect[2]) * (f.x[1] - f.x[0]);
                let dy = f64::from(d.y / f.rect[3]) * (f.y[1] - f.y[0]);
                let mut v = view.clone();
                v.x = Some(f.x.map(|x| x - dx));
                if i == 0 {
                    v.y = Some(f.y.map(|y| y + dy));
                }
                next = Some(v);
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
        }
        if let Some(v) = next {
            self.set_view(v);
        }
        if let Some(k) = pick {
            self.selected = k;
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.selected = None;
        }
    }

    /// Valores bajo el cursor.
    fn read(
        &self,
        ui: &Ui,
        p: &egui::Painter,
        i: usize,
        q: Pos2,
        xy: [f64; 2],
        by: egui::Vec2,
        view: &PlotView,
    ) {
        let t = Tokens::of(ui);
        let l = self.lang();
        let Some(fig) = &self.stage.figure else {
            return;
        };
        let (plot, f) = (&fig.plots[i], &self.stage.scene.frames[i]);
        let style = Style {
            dark: t.dark,
            transparent: true,
            lang: l,
            titles: false,
        };
        let num = |v: f64, a: &labaxis_core::plot::Axis, r: [f64; 2]| {
            let s = scene::reading(v, a, r[1] - r[0]);
            format!("{} = {s}", a.short)
        };
        let area = paint::rect(f.rect, by);
        let line = Stroke::new(1.0, t.muted);
        let mut rows: Vec<(Option<egui::Color32>, String)> = Vec::new();
        if let Some(z) = &plot.zones {
            p.vline(q.x, area.y_range(), line);
            p.hline(area.x_range(), q.y, line);
            rows.push((None, num(xy[0], &plot.x, f.x)));
            rows.push((None, num(xy[1], &plot.y, f.y)));
            if let Some(zone) = plot.zone_at(xy[0], xy[1]) {
                rows.push((
                    Some(paint::color(style.zone(zone.solid))),
                    zone.label.clone(),
                ));
            }
            let _ = z;
        } else if !plot.rows.is_empty() {
            // Una fila por especie: se lee la más cercana.
            let k = xy[1].round().max(0.0) as usize;
            let Some((_, name)) = plot.rows.get(k) else {
                return;
            };
            rows.push((None, name.clone()));
            for s in &plot.series {
                for (x, y) in s.x.iter().zip(&s.y) {
                    if (y - k as f64).abs() < 0.01 {
                        let c = pos2(f.px(*x), f.py(*y)) + by;
                        p.circle_stroke(c, 8.0, Stroke::new(1.5, t.text2));
                        let v = scene::reading(*x, &plot.x, f.x[1] - f.x[0]);
                        rows.push((
                            Some(paint::color(style.series(s.color))),
                            format!("{} = {v}", plot.x.short),
                        ));
                    }
                }
            }
        } else {
            // La lectura vale para todas las gráficas apiladas.
            for g in &self.stage.scene.frames {
                p.vline(q.x, paint::rect(g.rect, by).y_range(), line);
            }
            rows.push((None, num(xy[0], &plot.x, f.x)));
            let mut v = plot.read(xy[0]);
            v.retain(|(k, y)| y.is_finite() && !view.hidden.contains(&plot.series[*k].key));
            v.sort_by(|a, b| b.1.total_cmp(&a.1));
            // Con muchas series interesan las que están cerca del cursor.
            if v.len() > 9 {
                v.sort_by(|a, b| (a.1 - xy[1]).abs().total_cmp(&(b.1 - xy[1]).abs()));
                v.truncate(9);
                v.sort_by(|a, b| b.1.total_cmp(&a.1));
            }
            for (k, y) in v {
                let s = &plot.series[k];
                let c = paint::color(style.series(s.color));
                let at = pos2(q.x, f.py(y) + by.y);
                if area.contains(at) {
                    p.circle(at, 4.0, c, Stroke::new(2.0, t.canvas));
                }
                let y = scene::reading(y, &plot.y, f.y[1] - f.y[0]);
                let name = if s.label.is_empty() {
                    &plot.y.short
                } else {
                    &s.label
                };
                rows.push((Some(c), format!("{name}  {y}")));
            }
        }
        let font = FontId::proportional(12.0);
        let g: Vec<_> = rows
            .iter()
            .map(|(_, s)| p.layout_no_wrap(s.clone(), font.clone(), t.text))
            .collect();
        let w = g.iter().map(|g| g.size().x).fold(0.0, f32::max) + 34.0;
        let h = g.len() as f32 * 17.0 + 10.0;
        let mut at = q + vec2(14.0, 14.0);
        if at.x + w > area.right() {
            at.x = q.x - 14.0 - w;
        }
        at.y = at.y.min(area.bottom() - h).max(area.top());
        let r = Rect::from_min_size(at, vec2(w, h));
        p.rect(
            r,
            5,
            t.panel,
            Stroke::new(1.0, t.border),
            StrokeKind::Inside,
        );
        for (k, (g, (c, _))) in g.into_iter().zip(&rows).enumerate() {
            let y = r.top() + 13.5 + k as f32 * 17.0;
            if let Some(c) = c {
                p.circle_filled(pos2(r.left() + 12.0, y), 4.0, *c);
            }
            let x = if c.is_some() { 22.0 } else { 9.0 };
            p.galley(pos2(r.left() + x, y - g.size().y / 2.0), g, t.text);
        }
    }

    /// Estado a la izquierda y herramientas de la gráfica a la derecha.
    fn bars(&mut self, ui: &mut Ui, full: Rect, status: Option<Status>) {
        let l = self.lang();
        let t = Tokens::of(ui);
        if let Some(s) = status {
            let text = if self.engine.busy() {
                l.t("Calculando…", "Calculating…")
            } else {
                status_name(s, l)
            };
            let c = status_color(s, &t);
            let g = ui
                .painter()
                .layout_no_wrap(text.into(), theme::strong(12.0), c);
            let r = Rect::from_min_size(full.min + vec2(10.0, 8.0), vec2(g.size().x + 32.0, 26.0));
            let resp = ui.interact(r, ui.scope_id().with("status"), Sense::click());
            let edge = if resp.hovered() { t.muted } else { t.border };
            let p = ui.painter();
            p.rect(r, 13, t.panel, Stroke::new(1.0, edge), StrokeKind::Inside);
            let i = Rect::from_center_size(pos2(r.left() + 14.0, r.center().y), vec2(13.0, 13.0));
            icons::paint(p, i, status_icon(s), c);
            p.galley(pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g, c);
            if resp
                .on_hover_text(labaxis_core::report::status_help(s, l))
                .clicked()
            {
                self.exec(Cmd::Show(Tab::Messages));
            }
            // Título de la gráfica, si cabe.
            let title = self.stage.figure.as_ref().and_then(|f| f.plots.first());
            if let Some(f) = title.filter(|f| !f.title.is_empty()) {
                let room = full.right() - 190.0 - r.right() - 12.0;
                if room > 60.0 {
                    let font = FontId::proportional(12.5);
                    let g = elide(ui, &f.title, font, t.text2, room);
                    let at = pos2(r.right() + 12.0, r.center().y - g.size().y / 2.0);
                    ui.painter().galley(at, g, t.text2);
                }
            }
        }
        if self.stage.figure.is_none() {
            return;
        }
        let legend = self.doc.view(self.doc.module).legend;
        let items = [
            (Icon::ZoomIn, l.t("Acercar (+)", "Zoom in (+)"), Cmd::ZoomIn),
            (
                Icon::ZoomOut,
                l.t("Alejar (−)", "Zoom out (−)"),
                Cmd::ZoomOut,
            ),
            (
                Icon::Fit,
                l.t("Encuadrar todo (F)", "Fit all (F)"),
                Cmd::Fit,
            ),
            (Icon::Label, l.t("Leyenda (L)", "Legend (L)"), Cmd::Legend),
            (
                Icon::Camera,
                l.t("Exportar (Ctrl+E)", "Export (Ctrl+E)"),
                Cmd::Export,
            ),
        ];
        let w = items.len() as f32 * 28.0 + 4.0;
        let r = Rect::from_min_size(full.right_top() + vec2(-w - 10.0, 6.0), vec2(w, 30.0));
        let p = ui.painter();
        p.rect(
            r,
            6,
            t.panel,
            Stroke::new(1.0, t.border),
            StrokeKind::Inside,
        );
        let inner = UiBuilder::new().max_rect(r.shrink(3.0));
        ui.scope_builder(inner, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (i, hint, c) in items {
                    let on = c == Cmd::Legend && legend;
                    if Btn::icon(i)
                        .height(24.0)
                        .hint(hint)
                        .active(on)
                        .show(ui)
                        .clicked()
                    {
                        self.exec(c);
                    }
                }
            });
        });
    }

    /// Amplía o reduce alrededor del centro.
    pub fn zoom(&mut self, k: f64) {
        let Some(f) = self.stage.scene.frames.first() else {
            return;
        };
        let c = [(f.x[0] + f.x[1]) / 2.0, (f.y[0] + f.y[1]) / 2.0];
        let v = zoomed(&self.doc.view(self.doc.module), f, 0, c, k);
        self.set_view(v);
    }

    pub fn center(&mut self, ui: &mut Ui) {
        let t = Tokens::of(ui);
        CentralPanel::no_frame()
            .frame(Frame::new().fill(t.canvas))
            .show(ui, |ui| self.stage(ui));
    }
}

fn zoomed(v: &PlotView, f: &scene::Frame, i: usize, at: [f64; 2], k: f64) -> PlotView {
    let near = |r: [f64; 2], c: f64| {
        let n = r.map(|x| c + (x - c) * k);
        // Ni tan cerca que falten cifras ni tan lejos que no se vea nada.
        let (w, m) = (n[1] - n[0], c.abs().max(1e-9));
        if w > m * 1e-9 && w < 1e12 {
            n
        } else {
            r
        }
    };
    let mut v = v.clone();
    v.x = Some(near(f.x, at[0]));
    if i == 0 {
        v.y = Some(near(f.y, at[1]));
    }
    v
}

/// Serie o zona que hay bajo el cursor.
fn near(
    p: &labaxis_core::plot::Plot,
    f: &scene::Frame,
    q: [f32; 2],
    xy: [f64; 2],
    v: &PlotView,
) -> Option<String> {
    if p.zones.is_some() {
        return p.zone_at(xy[0], xy[1]).map(|z| z.key.clone());
    }
    if !p.rows.is_empty() {
        return p
            .rows
            .get(xy[1].round().max(0.0) as usize)
            .map(|r| r.0.clone());
    }
    let list = p.read(xy[0]);
    let list = list
        .iter()
        .filter(|(k, _)| !v.hidden.contains(&p.series[*k].key));
    let d = |y: f64| (f.py(y) - q[1]).abs();
    let (k, y) = list.min_by(|a, b| d(a.1).total_cmp(&d(b.1)))?;
    (d(*y) < 12.0).then(|| p.series[*k].key.clone())
}

fn busy(ui: &mut Ui, r: Rect, t: &Tokens, text: &str) {
    let c = r.center();
    let a = ui.input(|i| i.time) as f32 * 4.0;
    let pts: Vec<Pos2> = (0..=20)
        .map(|i| {
            let a = a + i as f32 * 0.22;
            c + vec2(a.cos(), a.sin()) * 12.0
        })
        .collect();
    let p = ui.painter();
    p.add(Shape::line(pts, Stroke::new(2.0, t.accent)));
    let at = c + vec2(0.0, 30.0);
    p.text(
        at,
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(12.5),
        t.text2,
    );
}

pub fn status_color(s: Status, t: &Tokens) -> egui::Color32 {
    match s {
        Status::Verified => t.good_text(),
        Status::Warnings => t.warn_text(),
        Status::NoSolution => t.alert_text(),
    }
}

pub fn status_icon(s: Status) -> Icon {
    match s {
        Status::Verified => Icon::Check,
        Status::Warnings => Icon::Warning,
        Status::NoSolution => Icon::Close,
    }
}
