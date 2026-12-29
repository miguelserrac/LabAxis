//! Magnitudes de reacción y constantes frente a la temperatura.

use super::{
    inputs::{note, Num},
    titration::pairs_text,
};
use crate::{
    app::{App, Cmd},
    help::Topic,
    icons::Icon,
    widgets::{check, field, segmented, Btn},
};
use egui::{ScrollArea, TextEdit, Ui};
use labaxis_core::{
    document::ThermoKind,
    import,
    jobs::{Outcome, Slot},
    pretty, Command,
};
use labaxis_data::{fold, substances};

impl App {
    pub(super) fn thermo_form(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let mut t = self.doc.thermo.clone();
        ui.add_space(4.0);
        let items = [
            (ThermoKind::Reaction, l.t("Reacción", "Reaction")),
            (ThermoKind::Curve, "K(T)"),
            (ThermoKind::Fit, l.t("Ajuste", "Fit")),
        ];
        segmented(ui, &mut t.kind, &items);
        match t.kind {
            ThermoKind::Reaction => {
                self.section(ui, l.t("Reacción", "Reaction"), Topic::Thermo);
                self.text(
                    ui,
                    "equation",
                    &mut t.equation,
                    "CaCO3(s) = Ca+2 + CO3-2",
                    2,
                );
                note(
                    ui,
                    l.t(
                        "Indica el estado si hay dudas: (s), (l), (g), (aq), o la forma: CaCO3(s, calcite).",
                        "Give the state when in doubt: (s), (l), (g), (aq), or the form: CaCO3(s, calcite).",
                    ),
                );
                let r = self
                    .engine
                    .exact()
                    .and_then(|r| r.get(&Slot::Reaction).cloned());
                if let Some(Outcome::Reaction(r)) = r.as_deref() {
                    let v = r
                        .value
                        .as_ref()
                        .and_then(|v| v.nbs.as_ref().or(v.base.as_ref()));
                    if let Some((k, h)) = v.and_then(|v| Some((v.log_k?, v.dh?))) {
                        let b = Btn::new(
                            l.t("Ver K frente a la temperatura", "See K against temperature"),
                        );
                        if b.with(Icon::Curve).full().show(ui).clicked() {
                            t.curve.log_k = k;
                            t.curve.dh = h;
                            t.curve.reference = 25.0;
                            t.curve.dcp = v.and_then(|v| v.dcp).unwrap_or(0.0);
                            t.kind = ThermoKind::Curve;
                        }
                    }
                }
                self.section(ui, l.t("Tablas NBS", "NBS tables"), Topic::Nbs);
                self.substance_search(ui);
            }
            ThermoKind::Curve => {
                self.section(
                    ui,
                    l.t("Datos de partida", "Starting data"),
                    Topic::VantHoff,
                );
                let c = &mut t.curve;
                field(ui, "log K", |ui| {
                    Num::default().step(0.02).show(ui, &mut c.log_k)
                });
                let deg = || Num::default().range(-50.0..=300.0).step(0.5).suffix("°C");
                field(ui, l.t("A la temperatura", "At temperature"), |ui| {
                    deg().show(ui, &mut c.reference)
                });
                field(ui, "ΔH°", |ui| {
                    Num::default()
                        .step(0.2)
                        .suffix("kJ/mol")
                        .width(108.0)
                        .show(ui, &mut c.dh)
                });
                field(ui, "ΔCp°", |ui| {
                    Num::default()
                        .step(0.5)
                        .suffix("J/(mol·K)")
                        .width(118.0)
                        .show(ui, &mut c.dcp)
                });
                self.section(ui, l.t("Intervalo", "Range"), Topic::Axes);
                field(ui, l.t("Desde", "From"), |ui| deg().show(ui, &mut c.from));
                field(ui, l.t("Hasta", "To"), |ui| deg().show(ui, &mut c.to));
            }
            ThermoKind::Fit => {
                self.section(ui, l.t("Datos K(T)", "K(T) data"), Topic::FitThermo);
                ui.horizontal(|ui| {
                    let b = Btn::new(l.t("Importar CSV", "Import CSV")).with(Icon::Import);
                    if b.show(ui).clicked() {
                        self.exec(Cmd::Import);
                    }
                    let clear = Btn::new(l.t("Vaciar", "Clear")).with(Icon::Trash);
                    if !t.data.is_empty() && clear.show(ui).clicked() {
                        t.data.clear();
                    }
                });
                note(
                    ui,
                    l.t(
                        "Una fila por medida: temperatura (°C) y log K.",
                        "One row per measurement: temperature (°C) and log K.",
                    ),
                );
                let (a, b): (Vec<f64>, Vec<f64>) = t.data.iter().map(|p| (p[0], p[1])).unzip();
                let mut text = pairs_text(&a, &b);
                if self.text(ui, "data", &mut text, "10\t-14.53\n25\t-14.00", 8) {
                    if text.trim().is_empty() {
                        t.data.clear();
                    } else {
                        match import::pairs(&text) {
                            Ok(d) => t.data = d,
                            Err(e) => {
                                self.keep_text(ui, "data", &text);
                                self.error(e.text(l).to_owned());
                            }
                        }
                    }
                }
                check(
                    ui,
                    &mut t.with_dcp,
                    l.t("Ajustar también ΔCp°", "Also fit ΔCp°"),
                );
            }
        }
        if t != self.doc.thermo {
            self.edit(
                Command::Thermo(t),
                "Termoquímica",
                "Thermochemistry",
                "thermo",
            );
        }
    }

    /// Consulta de las tablas por fórmula o nombre.
    fn substance_search(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let id = ui.scope_id().with("nbs");
        let mut q: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        ui.add(
            TextEdit::singleline(&mut q)
                .hint_text(l.t("Fórmula o nombre en inglés", "Formula or name"))
                .desired_width(ui.available_width())
                .margin(egui::Margin::symmetric(7, 4)),
        );
        ui.data_mut(|d| d.insert_temp(id, q.clone()));
        let k = fold(&q);
        if k.len() < 2 {
            return;
        }
        let mut hits: Vec<_> = substances()
            .iter()
            .filter(|s| fold(s.formula).starts_with(&k) || fold(s.name).contains(&k))
            .collect();
        hits.sort_by_key(|s| (fold(s.formula) != k, s.formula.len()));
        if hits.is_empty() {
            note(
                ui,
                l.t(
                    "Ninguna sustancia con ese nombre.",
                    "No substance with that name.",
                ),
            );
        }
        let or = |x: Option<f64>| x.map_or("—".to_owned(), labaxis_chem::num::exact);
        ScrollArea::vertical()
            .id_salt("nbs list")
            .max_height(300.0)
            .show(ui, |ui| {
                for s in hits.iter().take(40) {
                    let title = format!("{} ({}) {}", pretty(s.formula), s.state, s.name);
                    ui.label(egui::RichText::new(title).font(crate::theme::strong(12.0)));
                    note(
                        ui,
                        &format!(
                            "ΔfH° {} · ΔfG° {} kJ/mol · S° {} · Cp {} J/(mol·K)",
                            or(s.delta_h),
                            or(s.delta_g),
                            or(s.entropy),
                            or(s.cp)
                        ),
                    );
                }
            });
    }
}
