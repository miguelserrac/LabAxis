//! Campos de números, textos y sustancias.

use crate::{
    app::App,
    icons::Icon,
    theme::{self, Tokens},
    widgets::{elide, Btn},
};
use egui::{
    pos2, vec2, Align, DragValue, FontId, Id, Key, Layout, Rect, Response, RichText, Sense,
    TextEdit, Ui,
};
use labaxis_chem::units::{self, Unit};
use labaxis_core::{document::MAX_TEXT, Lang};
use labaxis_data::{base, fold, reagents, Kind};
use std::{
    collections::HashMap,
    ops::RangeInclusive,
    time::{Duration, Instant},
};

/// Texto a medio escribir, que se confirma al salir del campo o al parar.
#[derive(Clone, Debug)]
pub struct Draft {
    text: String,
    /// Valor del documento cuando se empezó a escribir.
    from: String,
    /// Último cambio sin confirmar.
    at: Option<Instant>,
    /// Ya se intentó y no valía: se deja a la vista para corregirlo.
    refused: bool,
}

impl Draft {
    fn new(text: String) -> Draft {
        Draft {
            from: text.clone(),
            text,
            at: None,
            refused: false,
        }
    }

    pub fn pending(&self) -> bool {
        self.at.is_some()
    }
}

/// Fotograma en que se escribía por última vez en un campo de número.
pub fn typing() -> Id {
    Id::unique("typing")
}

/// Pausa tras la que se confirma un texto.
const PAUSE: Duration = Duration::from_millis(650);

/// Lo que ofrece un buscador de sustancias.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// Reactivos y especies que se pueden añadir a una disolución.
    Substance,
    Solid,
    Gas,
    /// Todo lo que tiene ficha.
    Any,
}

/// Números que se escriben con la notación más corta y que se arrastran en
/// proporción a su valor.
#[derive(Clone)]
pub struct Num<'a> {
    range: RangeInclusive<f64>,
    units: &'a [Unit],
    suffix: &'a str,
    /// Paso del arrastre; si falta, un 1 % del valor.
    step: Option<f64>,
    width: f32,
}

impl Default for Num<'_> {
    fn default() -> Self {
        Num {
            range: f64::NEG_INFINITY..=f64::INFINITY,
            units: &[],
            suffix: "",
            step: None,
            width: 84.0,
        }
    }
}

impl<'a> Num<'a> {
    pub fn positive() -> Self {
        Num {
            range: 0.0..=1e12,
            ..Num::default()
        }
    }

    pub fn range(mut self, r: RangeInclusive<f64>) -> Self {
        self.range = r;
        self
    }

    /// Unidades que se admiten al escribir, como `5 mM`.
    pub fn units(mut self, u: &'a [Unit]) -> Self {
        self.units = u;
        self
    }

    pub fn suffix(mut self, s: &'a str) -> Self {
        self.suffix = s;
        self
    }

    pub fn step(mut self, s: f64) -> Self {
        self.step = Some(s);
        self
    }

    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }

    pub fn show(self, ui: &mut Ui, value: &mut f64) -> Response {
        let old = *value;
        let speed = self.step.unwrap_or((old.abs() * 0.01).max(1e-12));
        let units = self.units;
        let suffix = self.suffix;
        let r = ui.add_sized(
            [self.width, 24.0],
            DragValue::new(value)
                .speed(speed)
                .range(self.range)
                // Un valor de fuera, puesto por un cliente MCP, no cambia al mirarlo.
                .clamp_existing_to_range(false)
                .update_while_editing(false)
                .custom_formatter(move |x, _| {
                    if suffix.is_empty() {
                        short(x)
                    } else {
                        format!("{} {suffix}", short(x))
                    }
                })
                .custom_parser(move |s| read(s, units, suffix)),
        );
        if r.has_focus() {
            let now = ui.ctx().cumulative_frame_nr();
            ui.ctx().data_mut(|d| d.insert_temp(typing(), now));
        }
        // Al salir sin cambiar nada no se pierden las cifras que no se muestran.
        if (*value - old).abs() <= 1e-7 * old.abs() {
            *value = old;
        } else if r.dragged() {
            // Cifras redondas al arrastrar.
            *value = labaxis_chem::num::parse(&format!("{:.2e}", *value)).unwrap_or(*value);
        }
        r
    }
}

fn short(x: f64) -> String {
    let e = labaxis_chem::num::exact(x);
    let power = format!("{x:e}");
    if x.abs() >= 1e6 && power.len() < e.len() {
        power
    } else if e.len() <= 9 {
        e
    } else {
        labaxis_chem::num::sig(x, 6)
    }
}

/// Número con unidad opcional, llevado a la unidad de base.
fn read(s: &str, set: &[Unit], suffix: &str) -> Option<f64> {
    let s = s.trim();
    let s = s
        .strip_suffix(suffix)
        .filter(|_| !suffix.is_empty())
        .unwrap_or(s)
        .trim();
    if let Some(x) = labaxis_chem::num::parse(s) {
        return Some(x);
    }
    let cut = s.rfind(|c: char| c.is_ascii_digit() || c == '.' || c == ',')? + 1;
    let u = units::find(set, &s[cut..])?;
    labaxis_chem::num::parse(&s[..cut]).map(|x| x * u.factor)
}

/// Filas desde las que un campo es una tabla de datos: a medio escribir no es
/// válida, así que solo se lee al salir.
const TABLE: usize = 8;

/// Campo de texto que confirma al salir, con Intro o al parar de escribir. Con
/// `now` confirma ya lo que tenga pendiente.
fn text(
    drafts: &mut HashMap<Id, Draft>,
    ui: &mut Ui,
    id: &str,
    value: &mut String,
    hint: &str,
    rows: usize,
    now: bool,
) -> bool {
    let id = ui.scope_id().with(id);
    let d = drafts
        .entry(id)
        .or_insert_with(|| Draft::new(value.clone()));
    let kept = (d.pending() || d.refused) && d.from == *value;
    if !kept && (d.text != *value || d.from != *value) {
        // El documento ha cambiado por debajo: su valor manda.
        *d = Draft::new(value.clone());
    }
    let edit = if rows > 1 {
        TextEdit::multiline(&mut d.text)
            .desired_rows(rows)
            .font(theme::mono(12.0))
    } else {
        TextEdit::singleline(&mut d.text).char_limit(MAX_TEXT)
    };
    let r = ui.add(
        edit.id(id)
            .hint_text(hint)
            .desired_width(ui.available_width())
            .margin(egui::Margin::symmetric(7, 4)),
    );
    if r.changed() {
        d.at = Some(Instant::now());
        d.refused = false;
    }
    let Some(at) = d.at else { return false };
    let still = rows < TABLE && at.elapsed() >= PAUSE;
    if r.lost_focus() || now || still {
        d.at = None;
        let new = *value != d.text;
        value.clone_from(&d.text);
        return new;
    }
    if rows < TABLE {
        let left = PAUSE.saturating_sub(at.elapsed());
        ui.ctx().request_repaint_after(left);
    }
    false
}

/// Coincidencias de un buscador: nombre de la base, fórmula y nombre común.
pub fn suggest(query: &str, w: Wanted, l: Lang, limit: usize) -> Vec<(String, String, String)> {
    let q = fold(query);
    let mut out: Vec<(String, String, String)> = Vec::new();
    if q.is_empty() {
        return out;
    }
    if w == Wanted::Substance {
        let score = |f: &str, n: &str| {
            let (f, n) = (fold(f), fold(n));
            match () {
                () if f == q || n == q => Some(0),
                () if f.starts_with(&q) || n.starts_with(&q) => Some(1),
                () if f.contains(&q) || n.contains(&q) => Some(2),
                () => None,
            }
        };
        let mut hits: Vec<_> = reagents()
            .iter()
            .filter_map(|r| {
                let s = [score(r.formula, r.es), score(r.formula, r.en)];
                Some((s.into_iter().flatten().min()?, r))
            })
            .collect();
        hits.sort_by_key(|h| (h.0, h.1.formula.len()));
        out.extend(hits.iter().take(limit).map(|(_, r)| {
            let f = r.formula.to_owned();
            (
                f.clone(),
                labaxis_core::pretty(&f),
                l.t(r.es, r.en).to_owned(),
            )
        }));
    }
    let b = base();
    for h in b.search(query, 200) {
        let ok = match w {
            Wanted::Substance => matches!(h.kind, "master" | "species"),
            Wanted::Solid => h.kind == "solid",
            Wanted::Gas => h.kind == "gas",
            Wanted::Any => true,
        };
        if !ok || out.iter().any(|o| o.0 == h.name) || ["H2O", "e-"].contains(&h.name.as_str()) {
            continue;
        }
        let phase = b.phase(&h.name).filter(|_| h.kind != "species");
        let note = match phase {
            Some(r) => labaxis_core::pretty(&r.formula),
            None => b.name(&h.name, l).to_owned(),
        };
        out.push((h.name, h.display, note));
        if out.len() >= limit {
            break;
        }
    }
    out.truncate(limit);
    out
}

impl App {
    pub fn text(
        &mut self,
        ui: &mut Ui,
        id: &str,
        value: &mut String,
        hint: &str,
        rows: usize,
    ) -> bool {
        let now = self.forms.flush;
        text(&mut self.forms.drafts, ui, id, value, hint, rows, now)
    }

    /// Deja en un campo lo que se escribió y no se ha podido leer.
    pub fn keep_text(&mut self, ui: &Ui, id: &str, typed: &str) {
        let id = ui.scope_id().with(id);
        if let Some(d) = self.forms.drafts.get_mut(&id) {
            typed.clone_into(&mut d.text);
            d.refused = true;
        }
    }

    /// Buscador con sugerencias; devuelve lo elegido.
    pub fn picker(&mut self, ui: &mut Ui, id: &str, hint: &str, w: Wanted) -> Option<String> {
        let l = self.lang();
        let id = ui.scope_id().with(id);
        let d = (self.forms.drafts.entry(id)).or_insert_with(|| Draft::new(String::new()));
        let r = ui.add(
            TextEdit::singleline(&mut d.text)
                .id(id)
                .hint_text(hint)
                .desired_width(ui.available_width())
                .margin(egui::Margin::symmetric(7, 4)),
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            d.text.clear();
        }
        if d.text.trim().is_empty() {
            return None;
        }
        let list = suggest(&d.text, w, l, 8);
        let mut pick = None;
        let t = Tokens::of(ui);
        if list.is_empty() {
            let none = l.t(
                "Nada en la base. Prueba con la fórmula (Fe+3, SO4-2) o el nombre.",
                "Nothing in the database. Try the formula (Fe+3, SO4-2) or the name.",
            );
            ui.label(RichText::new(none).size(11.5).color(t.text2));
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for (name, display, note) in &list {
                let size = vec2(ui.available_width(), 25.0);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                let first = name == &list[0].0;
                if resp.hovered() || first {
                    let c = if resp.hovered() { t.hover } else { t.card };
                    ui.painter().rect_filled(rect, theme::RADIUS, c);
                }
                let y = rect.center().y;
                let a = elide(ui, display, theme::strong(12.5), t.text, size.x * 0.5);
                let x = rect.left() + 8.0;
                let next = x + a.size().x + 8.0;
                ui.painter()
                    .galley(pos2(x, y - a.size().y / 2.0), a, t.text);
                let room = rect.right() - next - 6.0;
                let b = elide(ui, note, FontId::proportional(11.5), t.text2, room);
                ui.painter()
                    .galley(pos2(next, y - b.size().y / 2.0), b, t.text2);
                if resp.on_hover_text(name).clicked() {
                    pick = Some(name.clone());
                }
            }
        });
        if enter {
            pick = pick.or(list.first().map(|x| x.0.clone()));
            r.request_focus();
        }
        if pick.is_some() {
            self.forms.drafts.remove(&id);
        }
        pick
    }

    /// Fila «sustancia · número · quitar». Devuelve `true` para quitarla.
    pub fn substance_row(
        &mut self,
        ui: &mut Ui,
        name: &str,
        value: &mut f64,
        num: Num<'_>,
    ) -> bool {
        let l = self.lang();
        let mut remove = false;
        // De derecha a izquierda: el nombre se queda con lo que dejan los controles.
        let size = vec2(ui.available_width(), 24.0);
        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            let hint = l.t("Quitar", "Remove");
            remove = Btn::icon(Icon::Close).hint(hint).show(ui).clicked();
            num.show(ui, value);
            let w = ui.available_width();
            let label = shown(name);
            if self.name_label(ui, &label, name, w).clicked() {
                self.selected = Some(name.to_owned());
            }
        });
        remove
    }

    /// Nombre de una sustancia que abre su ficha.
    pub fn name_label(&self, ui: &mut Ui, label: &str, name: &str, w: f32) -> Response {
        let t = Tokens::of(ui);
        let (rect, r) = ui.allocate_exact_size(vec2(w.max(20.0), 24.0), Sense::click());
        let c = if r.hovered() { t.accent_text } else { t.text };
        let g = elide(ui, label, theme::strong(12.5), c, rect.width());
        let at = Rect::from_min_size(rect.min, rect.size());
        ui.painter()
            .galley(pos2(at.left(), at.center().y - g.size().y / 2.0), g, c);
        let common = common_name(name, self.lang());
        if common.is_empty() {
            r.on_hover_text(name)
        } else {
            r.on_hover_text(format!("{common} ({name})"))
        }
    }
}

/// Fórmula tipográfica de una especie de la base, de un reactivo o propia.
pub fn shown(name: &str) -> String {
    let b = base();
    if b.phase(name).is_some_and(|p| p.kind == Kind::Solid) && b.species(name).is_none() {
        return name.to_owned();
    }
    if b.species(name).is_some() || b.master(name).is_some() {
        b.display(name)
    } else {
        labaxis_core::pretty(name)
    }
}

pub fn common_name(name: &str, l: Lang) -> String {
    match labaxis_data::reagent(name) {
        Some(r) => l.t(r.es, r.en).to_owned(),
        None => base().name(name, l).to_owned(),
    }
}

/// Aclaración bajo un control.
pub fn note(ui: &mut Ui, text: &str) {
    let c = Tokens::of(ui).text2;
    ui.label(RichText::new(text).size(11.5).color(c));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_accept_units_and_commas() {
        let u = &units::CONCENTRATION;
        assert_eq!(read("0,1", u, ""), Some(0.1));
        assert_eq!(read("5 mM", u, ""), Some(0.005));
        assert!((read("2,5 uM", u, "").unwrap() - 2.5e-6).abs() < 1e-18);
        assert_eq!(read("25 mL", &[], "mL"), Some(25.0));
        assert_eq!(read("1e-8", u, ""), Some(1e-8));
        assert_eq!(read("agua", u, ""), None);
    }

    #[test]
    fn suggestions_find_reagents_and_species() {
        let first = |q, w| suggest(q, w, Lang::Es, 8).first().map(|x| x.0.clone());
        assert_eq!(first("NaCl", Wanted::Substance).as_deref(), Some("NaCl"));
        assert!(suggest("calcita", Wanted::Solid, Lang::Es, 8).len() <= 8);
        assert_eq!(first("Calcite", Wanted::Solid).as_deref(), Some("Calcite"));
        assert!(suggest("CO2", Wanted::Gas, Lang::Es, 8)
            .iter()
            .all(|x| base().phase(&x.0).unwrap().kind == Kind::Gas));
        // Todo lo que se ofrece para una disolución se puede usar en ella.
        for q in ["fe", "acet", "acido", "cl"] {
            for (n, ..) in suggest(q, Wanted::Substance, Lang::Es, 8) {
                let s = labaxis_solve::system::System::with(&[(&n, 1e-3)]);
                assert!(labaxis_solve::build::Problem::build(&s).is_ok(), "{n}");
            }
        }
    }
}
