//! Resultados sin gráfica: cálculos y magnitudes de reacción.

use crate::{
    theme::{self, Tokens},
    widgets::card,
};
use egui::{Align, Grid, Label, Layout, RichText, ScrollArea, Ui};
use labaxis_core::{
    calc::CalcResult,
    jobs::{self, Outcome, Results},
    report,
    table::{self, pretty_cell, Cell, Table},
    Document, Lang, Module,
};
use labaxis_solve::report::Status;

/// Contenido centrado de un módulo que no dibuja una gráfica.
pub fn show(ui: &mut Ui, d: &Document, _: Module, r: &Results, l: Lang) {
    let t = Tokens::of(ui);
    let w = ui.available_width().min(860.0);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 0.0),
        Layout::top_down(Align::Center),
        |ui| {
            ui.set_max_width(w);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.set_width(w);
                if jobs::status(r) == Some(Status::NoSolution) {
                    for m in jobs::messages(r).0 {
                        ui.label(RichText::new(m.text(l)).size(14.0).color(t.alert_text()));
                    }
                    return;
                }
                headline(ui, r, l);
                for x in table::tables(d, r, l) {
                    // Una ecuación ajustada ya es el titular.
                    if x.id != "equation" {
                        block(ui, &x, l);
                    }
                }
                for o in r.values() {
                    if let Outcome::Calc(c) = &**o {
                        if let Some(CalcResult::Sheet(s)) = &c.value {
                            steps(ui, s.steps.iter().map(|m| m.text(l)), l);
                        }
                    }
                }
            });
        },
    );
}

/// Las cifras que se buscaban, en grande.
fn headline(ui: &mut Ui, r: &Results, l: Lang) {
    let t = Tokens::of(ui);
    for o in r.values() {
        match &**o {
            Outcome::Reaction(c) => {
                if let Some(v) = &c.value {
                    let e = labaxis_chem::balance::Equation::parse(&v.equation);
                    let e = e.map_or_else(|_| v.equation.clone(), |e| e.pretty());
                    big(ui, &e, 20.0);
                }
            }
            Outcome::Calc(c) => {
                if let Some(CalcResult::Sheet(s)) = &c.value {
                    big(ui, s.title.text(l), 18.0);
                    continue;
                }
                let list = report::highlights(o, l);
                for (i, (k, v)) in list.iter().enumerate() {
                    ui.label(RichText::new(k).size(12.5).color(t.text2));
                    big(ui, v, if i == 0 { 26.0 } else { 18.0 });
                }
            }
            _ => {}
        }
    }
    ui.add_space(8.0);
}

fn big(ui: &mut Ui, text: &str, size: f32) {
    let text = RichText::new(text).font(theme::strong(size));
    ui.add(Label::new(text).wrap().selectable(true));
}

/// Tabla pequeña completa.
fn block(ui: &mut Ui, x: &Table, l: Lang) {
    let t = Tokens::of(ui);
    ui.push_id(x.id, |ui| {
        // La hoja de preparación ya lleva su nombre como titular.
        if x.id != "solution" {
            ui.label(RichText::new(&x.name).font(theme::strong(13.0)));
        }
        card(ui, |ui| {
            if x.rows.is_empty() {
                let none = l.t("Sin datos.", "No data.");
                ui.label(RichText::new(none).color(t.text2));
                return;
            }
            ScrollArea::horizontal().show(ui, |ui| {
                Grid::new("t").spacing([22.0, 6.0]).show(ui, |ui| {
                    for c in &x.columns {
                        let c = column(c);
                        ui.label(RichText::new(c).size(11.5).color(t.text2));
                    }
                    ui.end_row();
                    for r in &x.rows {
                        for (i, c) in r.iter().enumerate() {
                            let s = pretty_cell(i, &x.columns[i], c);
                            let s = RichText::new(s);
                            let s = if matches!(c, Cell::Num(_)) {
                                s.font(theme::mono(13.0))
                            } else {
                                s.size(13.0)
                            };
                            ui.add(Label::new(s).selectable(true).extend());
                        }
                        ui.end_row();
                    }
                });
            });
        });
        ui.add_space(8.0);
    });
}

/// Nombre de columna para leerlo en pantalla.
pub fn column(name: &str) -> String {
    let b = labaxis_data::base();
    if b.species(name).is_some() || b.master(name).is_some() {
        return b.display(name);
    }
    let units = [
        ("_kJ_mol", " (kJ/mol)"),
        ("_J_mol_K", " (J/(mol·K))"),
        ("_g_mol", " (g/mol)"),
        ("_mol_kg", " (mol/kg)"),
        ("_mol_L", " (mol/L)"),
        ("_25C_I0", " (25 °C, I = 0)"),
        ("_mL", " (mL)"),
        ("_s", " (s)"),
        ("_V", " (V)"),
        ("_C", " (°C)"),
        ("_T", " (T)"),
    ];
    let found = units
        .iter()
        .find_map(|(k, u)| Some((name.strip_suffix(k)?, *u)));
    // `log_s` es una magnitud, no segundos.
    let (stem, unit) = found.filter(|f| f.0 != "log").unwrap_or((name, ""));
    let stem = stem
        .replace("deltaf", "Δf")
        .replace("deltaCp", "ΔCp")
        .replace("delta", "Δ");
    let stem = stem.replace('_', " ");
    let symbol = ["pH", "pe", "log", "pK"]
        .iter()
        .any(|p| stem.split(' ').next() == Some(p) || stem.starts_with(p) && stem.len() < 8);
    let mut c = stem.chars();
    match c.next() {
        Some(f) if !symbol && stem.len() > 2 => {
            format!("{}{}{unit}", f.to_uppercase(), c.as_str())
        }
        _ => format!("{stem}{unit}"),
    }
}

fn steps<'a>(ui: &mut Ui, list: impl Iterator<Item = &'a str>, l: Lang) {
    let t = Tokens::of(ui);
    ui.label(RichText::new(l.t("Cómo se hace", "How to do it")).font(theme::strong(13.0)));
    card(ui, |ui| {
        for (i, s) in list.enumerate() {
            ui.horizontal_top(|ui| {
                let n = RichText::new(format!("{}", i + 1)).font(theme::strong(13.0));
                ui.label(n.color(t.accent_text));
                ui.add(Label::new(RichText::new(s).size(13.0)).wrap());
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_are_readable() {
        assert_eq!(column("log_K_25C_I0"), "log K (25 °C, I = 0)");
        assert_eq!(column("deltaH_kJ_mol"), "ΔH (kJ/mol)");
        assert_eq!(column("deltafG_kJ_mol"), "ΔfG (kJ/mol)");
        assert_eq!(column("molalidad_mol_kg"), "Molalidad (mol/kg)");
        assert_eq!(column("volumen_mL"), "Volumen (mL)");
        assert_eq!(column("pH"), "pH");
        assert_eq!(column("log_s"), "log s");
        assert_eq!(column("tiempo_s"), "Tiempo (s)");
    }
}
