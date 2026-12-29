//! Controles propios con el aspecto de la aplicación.

use crate::{
    icons::{self, Icon},
    theme::{self, Tokens, ALERT, RADIUS},
};
use egui::{
    pos2, vec2, Color32, CornerRadius, FontId, Frame, Margin, Rect, Response, RichText, Role,
    Sense, Stroke, StrokeKind, TextStyle, Ui, Vec2, WidgetInfo,
};

/// Peso visual de un botón.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Normal,
    /// De contorno: el rojo se reserva para avisar, no para rellenar.
    Danger,
    /// Sin fondo hasta pasar el cursor.
    Ghost,
}

/// Botón con icono y texto opcionales.
pub struct Btn<'a> {
    icon: Option<Icon>,
    text: &'a str,
    kind: Kind,
    /// Ocupa todo el ancho disponible.
    full: bool,
    active: bool,
    height: f32,
    hint: &'a str,
}

impl<'a> Btn<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            icon: None,
            text,
            kind: Kind::Normal,
            full: false,
            active: false,
            height: 26.0,
            hint: "",
        }
    }
    pub fn icon(icon: Icon) -> Self {
        Self::new("").with(icon).kind(Kind::Ghost)
    }
    pub fn with(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn kind(mut self, k: Kind) -> Self {
        self.kind = k;
        self
    }
    pub fn full(mut self) -> Self {
        self.full = true;
        self
    }
    pub fn active(mut self, a: bool) -> Self {
        self.active = a;
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    /// Descripción emergente; también nombra el botón si solo tiene icono.
    pub fn hint(mut self, h: &'a str) -> Self {
        self.hint = h;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = Tokens::of(ui);
        let font = TextStyle::Button.resolve(ui.style());
        let galley = ui
            .painter()
            .layout_no_wrap(self.text.to_owned(), font, Color32::PLACEHOLDER);
        let icon = if self.icon.is_some() { 15.0 } else { 0.0 };
        let gap = if icon > 0.0 && !self.text.is_empty() {
            6.0
        } else {
            0.0
        };
        let pad = if self.text.is_empty() { 5.5 } else { 10.0 };
        let content = icon + gap + galley.size().x;
        let mut size = vec2(content + pad * 2.0, self.height);
        if self.full {
            size.x = ui.available_width();
        }
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        let name = if self.text.is_empty() {
            self.hint
        } else {
            self.text
        };
        r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
        if ui.is_rect_visible(rect) {
            let hot = r.hovered() || r.has_focus();
            let (fill, stroke, fg) = match self.kind {
                Kind::Primary => (
                    if hot { t.solid_hover } else { t.solid },
                    Color32::TRANSPARENT,
                    t.on_solid,
                ),
                Kind::Danger => (
                    if hot {
                        ALERT.gamma_multiply(0.16)
                    } else {
                        Color32::TRANSPARENT
                    },
                    ALERT,
                    t.alert_text(),
                ),
                Kind::Normal => (
                    if hot { t.hover } else { t.card },
                    if hot { t.muted } else { t.border },
                    t.text,
                ),
                Kind::Ghost => (
                    if hot { t.hover } else { Color32::TRANSPARENT },
                    Color32::TRANSPARENT,
                    if hot { t.text } else { t.text2 },
                ),
            };
            let (fill, fg, stroke) = if self.active {
                (t.selection, t.accent_text, t.accent)
            } else {
                (fill, fg, stroke)
            };
            let p = ui.painter();
            p.rect(
                rect,
                RADIUS,
                fill,
                Stroke::new(1.0, stroke),
                StrokeKind::Inside,
            );
            let x = rect.center().x - content / 2.0;
            // Se recorta el texto si el botón es más estrecho que su contenido.
            let p = p.with_clip_rect(rect.shrink2(vec2(4.0, 0.0)).intersect(ui.clip_rect()));
            let x = x.max(rect.left() + 6.0_f32.min(pad));
            if let Some(i) = self.icon {
                let c = Rect::from_center_size(
                    pos2(x + icon / 2.0, rect.center().y),
                    Vec2::splat(icon),
                );
                icons::paint(&p, c, i, fg);
            }
            let pos = pos2(x + icon + gap, rect.center().y - galley.size().y / 2.0);
            p.galley(pos, galley, fg);
        }
        if self.hint.is_empty() {
            r
        } else {
            r.on_hover_text(self.hint)
        }
    }
}

/// Fila de menú con icono y atajo. `danger` la distingue como destructiva.
pub fn menu_item(ui: &mut Ui, icon: Icon, text: &str, key: &str, danger: bool) -> bool {
    let t = Tokens::of(ui);
    let font = FontId::proportional(12.5);
    let g = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let k = ui
        .painter()
        .layout_no_wrap(key.to_owned(), theme::mono(10.0), t.muted);
    let need = g.size().x + k.size().x + if key.is_empty() { 40.0 } else { 56.0 };
    let (r, resp) =
        ui.allocate_exact_size(vec2(ui.available_width().max(need), 26.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let hot = resp.hovered() || resp.has_focus();
    let c = if danger { t.alert_text() } else { t.text };
    if hot {
        ui.painter().rect_filled(r, RADIUS, t.hover);
    }
    let i = Rect::from_center_size(pos2(r.left() + 15.0, r.center().y), Vec2::splat(14.0));
    icons::paint(ui.painter(), i, icon, if danger { c } else { t.text2 });
    let y = r.center().y;
    ui.painter()
        .galley(pos2(r.left() + 30.0, y - g.size().y / 2.0), g, c);
    let at = pos2(r.right() - 9.0 - k.size().x, y - k.size().y / 2.0);
    ui.painter().galley(at, k, t.muted);
    resp.clicked()
}

/// Título de sección en versalitas.
pub fn section(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    heading(ui, text);
}

/// Mayúsculas que respetan los símbolos y las unidades: `pH`, `(mol/L)`.
fn capitals(text: &str) -> String {
    let mut inside = false;
    let word = |w: &str| {
        inside |= w.starts_with('(');
        let symbol = w.chars().skip(1).any(char::is_uppercase);
        let out = if inside || symbol {
            w.into()
        } else {
            w.to_uppercase()
        };
        inside &= !w.ends_with(')');
        out
    };
    text.split(' ').map(word).collect::<Vec<_>>().join(" ")
}

/// Título de sección sin margen superior.
pub fn heading(ui: &mut Ui, text: &str) {
    let t = Tokens::of(ui);
    ui.label(
        RichText::new(capitals(text))
            .font(theme::strong(10.5))
            .color(t.text2)
            .extra_letter_spacing(0.6),
    );
}

/// Tarjeta con borde de 1 px.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = Tokens::of(ui);
    Frame::new()
        .fill(t.card)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(RADIUS)
        .inner_margin(Margin::symmetric(10, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Fila «clave … valor» con el valor en monoespaciada.
pub fn kv(ui: &mut Ui, key: &str, value: &str) {
    kv_color(ui, key, value, Tokens::of(ui).text);
}

pub fn kv_color(ui: &mut Ui, key: &str, value: &str, color: Color32) {
    let t = Tokens::of(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let p = ui.painter();
    let body = TextStyle::Body.resolve(ui.style());
    let k = elide(ui, key, body.clone(), t.text2, f32::INFINITY);
    // La clave cede hasta un 38 % del ancho; el valor usa lo que ella no ocupa.
    let max = rect.width() - k.size().x.min(rect.width() * 0.38) - 8.0;
    let v = elide(ui, value, theme::mono(11.5), color, max);
    let w = v.size().x;
    p.galley(
        pos2(rect.right() - w, rect.center().y - v.size().y / 2.0),
        v,
        color,
    );
    let k = elide(ui, key, body, t.text2, rect.width() - w - 8.0);
    p.galley(
        pos2(rect.left(), rect.center().y - k.size().y / 2.0),
        k,
        t.text2,
    );
    // El texto completo sigue disponible si se ha recortado.
    r.on_hover_text(format!("{key}: {value}"));
}

/// Texto en una línea, recortado con puntos suspensivos.
pub fn elide(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(8.0));
    ui.painter().layout_job(job)
}

/// Selector segmentado.
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) -> bool {
    let t = Tokens::of(ui);
    let mut changed = false;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    ui.painter().rect(
        rect,
        RADIUS,
        t.card,
        Stroke::new(1.0, t.border),
        StrokeKind::Inside,
    );
    let w = rect.width() / items.len() as f32;
    for (i, (v, label)) in items.iter().enumerate() {
        let cell = Rect::from_min_size(rect.min + vec2(w * i as f32, 0.0), vec2(w, rect.height()));
        let r = ui.interact(
            cell,
            ui.scope_id().with(("seg", rect.min.x as i32, *label)),
            Sense::click(),
        );
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, *v == *value, *label));
        let on = *v == *value;
        if on {
            ui.painter().rect(
                cell.shrink(2.0),
                CornerRadius::same(4),
                t.selection,
                Stroke::NONE,
                StrokeKind::Inside,
            );
        }
        let color = if on {
            t.accent_text
        } else if r.hovered() {
            t.text
        } else {
            t.text2
        };
        let g = elide(ui, label, FontId::proportional(12.0), color, w - 6.0);
        ui.painter()
            .galley(cell.center() - g.size() / 2.0, g, color);
        if r.on_hover_text(*label).clicked() && !on {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// Pestañas subrayadas.
pub fn tabs<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, items: &[(T, String)]) {
    let t = Tokens::of(ui);
    let font = |on: bool, size: f32| {
        if on {
            theme::strong(size)
        } else {
            FontId::proportional(size)
        }
    };
    // Si no caben, se estrechan antes que salirse del panel.
    let width = |size: f32| -> f32 {
        let one = |(v, label): &(T, String)| {
            let f = font(v == value, size);
            let g = ui.painter().layout_no_wrap(label.clone(), f, t.text);
            g.size().x
        };
        items.iter().map(one).sum()
    };
    let (room, n) = (ui.available_width(), items.len().max(1) as f32);
    let size = if width(12.0) + 9.0 * n > room {
        11.0
    } else {
        12.0
    };
    let pad = ((room - width(size)) / n).clamp(6.0, 14.0);
    for (v, label) in items {
        let on = *v == *value;
        let font = font(on, size);
        let g = ui
            .painter()
            .layout_no_wrap(label.clone(), font, Color32::PLACEHOLDER);
        let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + pad, 30.0), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
        let c = if on || r.hovered() { t.text } else { t.text2 };
        ui.painter().galley(rect.center() - g.size() / 2.0, g, c);
        if on {
            let y = rect.bottom() - 1.0;
            ui.painter().hline(
                rect.x_range().shrink(pad / 2.0),
                y,
                Stroke::new(2.0, t.accent),
            );
        }
        if r.clicked() {
            *value = *v;
        }
    }
}

/// Botón desplegable con el estilo de los campos.
pub fn combo<T: Clone + PartialEq>(
    ui: &mut Ui,
    id: &str,
    value: &mut T,
    items: &[(T, String)],
    width: f32,
) -> bool {
    let current = items
        .iter()
        .find(|(v, _)| v == value)
        .map_or("—", |(_, l)| l.as_str());
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .icon(|ui, r, _, _| {
            let r = Rect::from_center_size(r.center(), vec2(12.0, 12.0));
            icons::paint(ui.painter(), r, Icon::Down, Tokens::of(ui).text2);
        })
        .truncate()
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (v, l) in items {
                if ui.selectable_label(v == value, l).clicked() && v != value {
                    *value = v.clone();
                    changed = true;
                }
            }
        });
    changed
}

/// Fila de formulario: etiqueta a la izquierda y control a la derecha.
pub fn field<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = Tokens::of(ui);
    ui.horizontal(|ui| {
        let w = ui.available_width();
        let label_w = (w * 0.42).min(118.0);
        let (rect, r) = ui.allocate_exact_size(vec2(label_w, 24.0), Sense::hover());
        let g = elide(ui, label, FontId::proportional(12.5), t.text2, label_w);
        ui.painter().galley(
            pos2(rect.left(), rect.center().y - g.size().y / 2.0),
            g,
            t.text2,
        );
        r.on_hover_text(label);
        add(ui)
    })
    .inner
}

/// Casilla con el acento cuando está marcada.
pub fn check(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let t = Tokens::of(ui);
    let g = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(12.5), t.text);
    let width = if label.is_empty() {
        16.0
    } else {
        22.0 + g.size().x
    };
    let (rect, mut r) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click());
    if r.clicked() {
        *on ^= true;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *on, label));
    let b = Rect::from_center_size(pos2(rect.left() + 8.0, rect.center().y), Vec2::splat(15.0));
    let line = if r.has_focus() || r.hovered() {
        t.text2
    } else {
        t.muted
    };
    let p = ui.painter();
    if *on {
        p.rect_filled(b, 4, if r.hovered() { t.solid_hover } else { t.solid });
        icons::paint(p, b, Icon::Check, t.on_solid);
        if r.has_focus() {
            p.rect_stroke(b, 4, Stroke::new(1.0, t.text), StrokeKind::Outside);
        }
    } else {
        p.rect(b, 4, t.card, Stroke::new(1.0, line), StrokeKind::Inside);
    }
    p.galley(
        pos2(rect.left() + 22.0, rect.center().y - g.size().y / 2.0),
        g,
        t.text,
    );
    r
}

/// Punto de color.
pub fn swatch(ui: &mut Ui, c: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 4.5, c);
}

/// Mensaje centrado para paneles sin contenido.
pub fn empty(ui: &mut Ui, text: &str) {
    let t = Tokens::of(ui);
    ui.add_space(10.0);
    ui.vertical_centered(|ui| ui.label(RichText::new(text).color(t.muted)));
    ui.add_space(6.0);
}

#[cfg(test)]
mod tests {
    use super::capitals;

    #[test]
    fn symbols_keep_their_case() {
        assert_eq!(capitals("Valorante (mol/L)"), "VALORANTE (mol/L)");
        assert_eq!(capitals("pH"), "pH");
        assert_eq!(capitals("Ajuste de ΔH° y ΔS°"), "AJUSTE DE ΔH° Y ΔS°");
    }
}
