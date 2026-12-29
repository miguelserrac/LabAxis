//! Buscador y paleta de acciones (Ctrl+K).

use crate::{
    app::{App, Cmd},
    drawer::Tab,
    forms::{suggest, Wanted},
    icons::{self, Icon},
    theme::{self, Tokens},
    widgets::{elide, empty},
};
use egui::{
    pos2, vec2, Align2, Area, FontId, Frame, Id, Key, Margin, Modifiers, Order, Rect, ScrollArea,
    Sense, Stroke, TextEdit,
};
use labaxis_core::{examples, Lang, Module};
use labaxis_data::fold;

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    just_opened: bool,
    query: String,
    index: usize,
}

impl PaletteState {
    pub fn toggle(&mut self) {
        let open = !self.open;
        *self = PaletteState {
            open,
            just_opened: open,
            ..Default::default()
        };
    }
}

struct Item {
    label: String,
    note: String,
    icon: Icon,
    cmd: Cmd,
}

/// Todas las palabras de la consulta aparecen en el texto.
fn matches(q: &str, text: &str) -> bool {
    let t = fold(text);
    q.split_whitespace().all(|w| t.contains(w))
}

fn module_icon(m: Module) -> Icon {
    match m {
        Module::Equilibrium => Icon::Flask,
        Module::Diagrams => Icon::Curve,
        Module::Titration => Icon::Drop,
        Module::Kinetics => Icon::Clock,
        Module::Thermo => Icon::Heat,
        Module::Calc => Icon::Scale,
    }
}

impl App {
    fn commands(&self, l: Lang) -> Vec<Item> {
        let mut v: Vec<Item> = Vec::new();
        let mut add = |label: String, note: &str, icon, cmd| {
            v.push(Item {
                label,
                note: note.into(),
                icon,
                cmd,
            });
        };
        for (i, m) in Module::ALL.into_iter().enumerate() {
            let s = format!("{} {}", l.t("Ir a", "Go to"), m.name(l));
            add(
                s,
                &format!("Ctrl+{}", i + 1),
                module_icon(m),
                Cmd::Module(m),
            );
        }
        let shift = l.t("Ctrl+Mayús+S", "Ctrl+Shift+S");
        let other = match l {
            Lang::Es => ("Switch to English", Lang::En),
            Lang::En => ("Cambiar a español", Lang::Es),
        };
        let rest = [
            (
                l.t("Proyecto nuevo", "New project"),
                "Ctrl+N",
                Icon::New,
                Cmd::New,
            ),
            (
                l.t("Abrir proyecto", "Open project"),
                "Ctrl+O",
                Icon::Open,
                Cmd::Open,
            ),
            (l.t("Guardar", "Save"), "Ctrl+S", Icon::Save, Cmd::Save),
            (
                l.t("Guardar como", "Save as"),
                shift,
                Icon::Save,
                Cmd::SaveAs,
            ),
            (
                l.t("Título y notas del proyecto", "Project title and notes"),
                "",
                Icon::Edit,
                Cmd::Project,
            ),
            (
                l.t("Importar datos medidos (CSV)", "Import measured data (CSV)"),
                "Ctrl+I",
                Icon::Import,
                Cmd::Import,
            ),
            (
                l.t(
                    "Exportar gráfica, datos o informe",
                    "Export plot, data or report",
                ),
                "Ctrl+E",
                Icon::Export,
                Cmd::Export,
            ),
            (
                l.t("Hoja para imprimir", "Printable sheet"),
                "Ctrl+P",
                Icon::Print,
                Cmd::Print,
            ),
            (l.t("Deshacer", "Undo"), "Ctrl+Z", Icon::Undo, Cmd::Undo),
            (l.t("Rehacer", "Redo"), "Ctrl+Y", Icon::Redo, Cmd::Redo),
            (
                l.t("Encuadrar la gráfica", "Fit the plot"),
                "F",
                Icon::Fit,
                Cmd::Fit,
            ),
            (
                l.t("Mostrar u ocultar la leyenda", "Toggle the legend"),
                "L",
                Icon::Label,
                Cmd::Legend,
            ),
            (
                l.t("Ver la tabla", "Show the table"),
                "",
                Icon::Table,
                Cmd::Show(Tab::Table),
            ),
            (
                l.t("Ver los avisos", "Show the messages"),
                "",
                Icon::Warning,
                Cmd::Show(Tab::Messages),
            ),
            (
                l.t("Ver las constantes usadas", "Show the constants used"),
                "",
                Icon::Table,
                Cmd::Show(Tab::Constants),
            ),
            (
                l.t("Ver el registro MCP", "Show the MCP log"),
                "",
                Icon::Command,
                Cmd::Show(Tab::Log),
            ),
            (
                l.t(
                    "Mostrar u ocultar los datos de entrada",
                    "Toggle the inputs",
                ),
                "Ctrl+B",
                Icon::Left,
                Cmd::Left,
            ),
            (
                l.t("Mostrar u ocultar los resultados", "Toggle the results"),
                "",
                Icon::Panel,
                Cmd::Right,
            ),
            (
                l.t("Mostrar u ocultar la tabla", "Toggle the table"),
                "Ctrl+J",
                Icon::Table,
                Cmd::Drawer,
            ),
            (
                l.t("Cambiar de tema", "Switch theme"),
                "",
                Icon::Sun,
                Cmd::Theme,
            ),
            (other.0, "", Icon::Text, Cmd::Lang(other.1)),
            (
                l.t("Conexión MCP", "MCP connection"),
                "",
                Icon::Command,
                Cmd::Mcp,
            ),
            (
                l.t("Ajustes", "Settings"),
                "",
                Icon::Settings,
                Cmd::Settings,
            ),
            (
                l.t("Atajos de teclado", "Keyboard shortcuts"),
                "F1",
                Icon::Help,
                Cmd::Shortcuts,
            ),
            (
                l.t(
                    "Acerca de LabAxis y licencias",
                    "About LabAxis and licences",
                ),
                "",
                Icon::Help,
                Cmd::About,
            ),
        ];
        for (a, b, c, d) in rest {
            add(a.to_owned(), b, c, d);
        }
        v
    }

    /// Lo que coincide con la consulta, por orden de utilidad.
    fn found(&self, query: &str) -> Vec<Item> {
        let l = self.lang();
        let q = fold(query);
        let mut v: Vec<Item> = Vec::new();
        v.extend(
            self.commands(l)
                .into_iter()
                .filter(|c| matches(&q, &c.label)),
        );
        if q.is_empty() {
            return v;
        }
        let text = l.t("Ejemplo", "Example");
        for e in examples::all() {
            if matches(&q, &format!("{text} {} {}", e.name(l), e.module.name(l))) {
                v.push(Item {
                    label: e.name(l).into(),
                    note: text.into(),
                    icon: Icon::Demo,
                    cmd: Cmd::Example(e.id),
                });
            }
        }
        let solution = matches!(
            self.doc.module,
            Module::Equilibrium | Module::Diagrams | Module::Titration
        );
        if solution {
            let kinds = [
                (
                    Wanted::Substance,
                    Icon::Flask,
                    l.t("Añadir sustancia", "Add substance"),
                ),
                (
                    Wanted::Solid,
                    Icon::Table,
                    l.t("Permitir sólido", "Allow solid"),
                ),
                (Wanted::Gas, Icon::Drop, l.t("Añadir gas", "Add gas")),
            ];
            for (w, icon, note) in kinds {
                for (name, display, more) in suggest(query, w, l, 6) {
                    let label = if more.is_empty() || more == display {
                        display
                    } else {
                        format!("{display} · {more}")
                    };
                    v.push(Item {
                        label,
                        note: note.into(),
                        icon,
                        cmd: Cmd::Add(name),
                    });
                }
            }
        }
        v
    }

    pub fn show_palette(&mut self) {
        if !self.palette.open {
            return;
        }
        let ctx = self.ctx.clone();
        let l = self.lang();
        let t = Tokens::current(&ctx, self.settings.dark);
        let query = self.palette.query.trim().to_owned();
        let items = self.found(&query);
        let (up, down, enter, esc) = ctx.input_mut(|i| {
            let mut key = |k| i.consume_key(Modifiers::NONE, k);
            (
                key(Key::ArrowUp),
                key(Key::ArrowDown),
                key(Key::Enter),
                key(Key::Escape),
            )
        });
        let n = items.len();
        let p = &mut self.palette;
        if n > 0 {
            p.index = match (up, down) {
                (true, _) => (p.index.min(n - 1) + n - 1) % n,
                (_, true) => (p.index.min(n - 1) + 1) % n,
                _ => p.index.min(n - 1),
            };
        }
        let mut run = (enter && n > 0).then_some(p.index);
        let mut close = esc;
        let screen = ctx.content_rect();
        let w = 560.0_f32.min(screen.width() - 40.0);
        let area = Area::new(Id::unique("palette"))
            .order(Order::Foreground)
            .fixed_pos(pos2(screen.center().x - w / 2.0, screen.top() + 52.0));
        let r = area.show(&ctx, |ui| {
            let frame = Frame::new()
                .fill(t.panel)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(8)
                .shadow(ui.visuals().popup_shadow)
                .inner_margin(Margin::same(8));
            frame.show(ui, |ui| {
                ui.set_width(w - 16.0);
                let hint = l.t(
                    "Buscar una sustancia, un ejemplo o una acción",
                    "Search a substance, an example or an action",
                );
                let e = ui.add(
                    TextEdit::singleline(&mut p.query)
                        .hint_text(hint)
                        .font(FontId::proportional(14.0))
                        .margin(Margin::symmetric(10, 8))
                        .desired_width(f32::INFINITY),
                );
                if p.just_opened {
                    e.request_focus();
                }
                if e.changed() {
                    p.index = 0;
                }
                ui.spacing_mut().item_spacing.y = 1.0;
                if n == 0 {
                    empty(ui, l.t("Sin resultados", "No results"));
                }
                ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    for (i, x) in items.iter().enumerate() {
                        let size = vec2(ui.available_width(), 28.0);
                        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                        if resp.hovered() && ui.input(|i| i.pointer.is_moving()) {
                            p.index = i;
                        }
                        let on = p.index == i;
                        if on {
                            ui.painter().rect_filled(r, theme::RADIUS, t.hover);
                            if up || down {
                                resp.scroll_to_me(None);
                            }
                        }
                        let at = pos2(r.left() + 16.0, r.center().y);
                        let at = Rect::from_center_size(at, vec2(14.0, 14.0));
                        let c = if on { t.accent_text } else { t.text2 };
                        icons::paint(ui.painter(), at, x.icon, c);
                        let font = FontId::proportional(12.5);
                        let g = elide(ui, &x.label, font, t.text, r.width() - 170.0);
                        let at = pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0);
                        ui.painter().galley(at, g, t.text);
                        ui.painter().text(
                            pos2(r.right() - 10.0, r.center().y),
                            Align2::RIGHT_CENTER,
                            &x.note,
                            FontId::proportional(11.0),
                            t.muted,
                        );
                        if resp.clicked() {
                            run = Some(i);
                        }
                    }
                });
            });
        });
        if !p.just_opened && r.response.clicked_elsewhere() {
            close = true;
        }
        p.just_opened = false;
        if let Some(x) = run.and_then(|i| items.into_iter().nth(i)) {
            self.palette.open = false;
            self.exec(x.cmd);
        } else if close {
            self.palette.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ignores_accents_and_order() {
        assert!(matches("cinetica ir", "Ir a Cinética"));
        assert!(!matches("cinetica x", "Ir a Cinética"));
    }
}
