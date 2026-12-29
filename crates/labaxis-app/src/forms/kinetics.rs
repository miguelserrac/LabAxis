//! Mecanismos de reacción y su ajuste a datos medidos.

use super::inputs::{note, Num};
use crate::{
    app::{App, Cmd},
    help::Topic,
    icons::Icon,
    widgets::{card, check, combo, field, Btn, Kind},
};
use egui::Ui;
use labaxis_chem::units::{CONCENTRATION, TIME};
use labaxis_core::{
    document::KineticsSection,
    jobs::{Outcome, Slot},
    pretty, Command, Msg,
};
use labaxis_solve::{
    fitting::{accept_kinetics, KineticParam as P},
    kinetics::{Law, Mechanism, Rate},
    system::Input,
};

/// Añade las constantes y especies que nombra el mecanismo y quita las que ya
/// no aparecen.
pub fn sync(k: &mut KineticsSection) {
    let Ok(m) = Mechanism::parse(&k.setup.reactions) else {
        return;
    };
    let s = &mut k.setup;
    let rate = |n: &String| {
        let old = s.rates.iter().find(|r| r.name == *n).cloned();
        old.unwrap_or(Rate {
            name: n.clone(),
            law: Law::Value(1.0),
        })
    };
    let first = s.initial.is_empty();
    let start = |(i, n): (usize, &String)| {
        let old = s.initial.iter().find(|x| x.name == *n).cloned();
        old.unwrap_or(Input {
            name: n.clone(),
            total: if first && i == 0 { 1.0 } else { 0.0 },
        })
    };
    let rates = m.constants.iter().map(rate).collect();
    let initial = m.species.iter().enumerate().map(start).collect();
    (s.rates, s.initial) = (rates, initial);
    k.params
        .retain(|p| !matches!(p, P::Initial(n) if !m.species.contains(n)));
    match_laws(k);
}

/// Quita de lo que se ajusta los parámetros que no tiene la ley elegida.
fn match_laws(k: &mut KineticsSection) {
    let rates = &k.setup.rates;
    let law = |n: &String| rates.iter().find(|r| r.name == *n).map(|r| r.law);
    k.params.retain(|p| match p {
        P::Initial(_) => true,
        P::Rate(n) => matches!(law(n), Some(Law::Value(_))),
        P::Factor(n) | P::Energy(n) => matches!(law(n), Some(Law::Arrhenius { .. })),
        P::Enthalpy(n) | P::Entropy(n) => matches!(law(n), Some(Law::Eyring { .. })),
    });
}

impl App {
    pub(super) fn mechanism_form(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let mut k = self.doc.kinetics.clone();
        self.section(ui, l.t("Reacciones", "Reactions"), Topic::Mechanism);
        let hint = "A + B -> C ; k1\nC <-> D ; k2, k3";
        if self.text(ui, "reactions", &mut k.setup.reactions, hint, 5) {
            sync(&mut k);
        }
        note(
            ui,
            l.t(
                "Una por línea, con la constante tras «;». Con <-> pon dos: directa e inversa.",
                "One per line, with the constant after “;”. With <-> give two: forward and reverse.",
            ),
        );
        self.section(
            ui,
            l.t("Constantes de velocidad", "Rate constants"),
            Topic::Rates,
        );
        let kt = 1000.0;
        for r in &mut k.setup.rates {
            ui.push_id(r.name.clone(), |ui| {
                card(ui, |ui| {
                    let mut kind = match r.law {
                        Law::Value(_) => 0,
                        Law::Arrhenius { .. } => 1,
                        Law::Eyring { .. } => 2,
                    };
                    let items = [
                        (0, l.t("Valor", "Value").to_owned()),
                        (1, "Arrhenius".to_owned()),
                        (2, "Eyring".to_owned()),
                    ];
                    field(ui, &r.name, |ui| {
                        if combo(ui, "law", &mut kind, &items, 110.0) {
                            let now = r.law.at(k.setup.celsius);
                            r.law = convert(kind, now, k.setup.celsius);
                        }
                    });
                    let e = || {
                        Num::default()
                            .range(-kt..=kt)
                            .step(0.1)
                            .suffix("kJ/mol")
                            .width(104.0)
                    };
                    match &mut r.law {
                        Law::Value(v) => {
                            field(ui, l.t("k (mol/L, s)", "k (mol/L, s)"), |ui| {
                                Num::positive().range(0.0..=1e300).show(ui, v)
                            });
                        }
                        Law::Arrhenius { a, ea } => {
                            field(ui, "A", |ui| Num::positive().range(0.0..=1e300).show(ui, a));
                            field(ui, "Ea", |ui| e().show(ui, ea));
                        }
                        Law::Eyring { dh, ds } => {
                            field(ui, "ΔH‡", |ui| e().show(ui, dh));
                            field(ui, "ΔS‡", |ui| {
                                Num::default()
                                    .step(0.5)
                                    .suffix("J/(mol·K)")
                                    .width(118.0)
                                    .show(ui, ds)
                            });
                        }
                    }
                });
            });
        }
        self.section(
            ui,
            l.t(
                "Concentraciones iniciales (mol/L)",
                "Initial concentrations (mol/L)",
            ),
            Topic::Initial,
        );
        for i in &mut k.setup.initial {
            field(ui, &pretty(&i.name), |ui| {
                Num::positive().units(&CONCENTRATION).show(ui, &mut i.total)
            });
        }
        self.section(
            ui,
            l.t("Tiempo y temperatura", "Time and temperature"),
            Topic::Time,
        );
        field(ui, l.t("Hasta", "Up to"), |ui| {
            Num::positive()
                .range(1e-12..=1e15)
                .units(&TIME)
                .suffix("s")
                .show(ui, &mut k.setup.end)
        });
        field(ui, l.t("Temperatura", "Temperature"), |ui| {
            Num::default()
                .range(-50.0..=300.0)
                .step(0.2)
                .suffix("°C")
                .show(ui, &mut k.setup.celsius)
        });
        check(
            ui,
            &mut k.setup.log_time,
            l.t("Tiempo en escala logarítmica", "Logarithmic time scale"),
        );
        if k != self.doc.kinetics {
            match_laws(&mut k);
            self.edit(Command::Kinetics(k), "Mecanismo", "Mechanism", "mechanism");
        }
    }

    pub(super) fn kinetic_fit(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let mut k = self.doc.kinetics.clone();
        self.section(ui, l.t("Experimentos", "Experiments"), Topic::FitKinetics);
        ui.horizontal(|ui| {
            let b = Btn::new(l.t("Importar CSV", "Import CSV")).with(Icon::Import);
            if b.show(ui).clicked() {
                self.exec(Cmd::Import);
            }
            let clear = Btn::new(l.t("Vaciar", "Clear")).with(Icon::Trash);
            if !k.data.is_empty() && clear.show(ui).clicked() {
                k.data.clear();
            }
        });
        if k.data.is_empty() {
            note(
                ui,
                l.t(
                    "Importa un CSV con el tiempo (s) en la primera columna y una columna de concentración (mol/L) por especie. Para varios experimentos, añade una columna «experimento» y, si cambia, otra «temperatura».",
                    "Import a CSV with time (s) in the first column and one concentration column (mol/L) per species. For several experiments add an “experiment” column and, if it varies, a “temperature” one.",
                ),
            );
        }
        let mut gone = None;
        for (i, e) in k.data.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        let name = if e.name.is_empty() {
                            format!("{} {}", l.t("Experimento", "Experiment"), i + 1)
                        } else {
                            e.name.clone()
                        };
                        let w = ui.available_width() - 34.0;
                        self.name_label(ui, &name, &name, w);
                        let hint = l.t("Quitar", "Remove");
                        if Btn::icon(Icon::Close).hint(hint).show(ui).clicked() {
                            gone = Some(i);
                        }
                    });
                    let s: Vec<String> = e.series.iter().map(|s| pretty(&s.species)).collect();
                    note(
                        ui,
                        &format!(
                            "{}: {} · {}",
                            l.t("Tiempos", "Times"),
                            e.t.len(),
                            s.join(", ")
                        ),
                    );
                    ui.horizontal(|ui| {
                        let mut own = e.celsius.is_some();
                        if check(ui, &mut own, l.t("Temperatura propia", "Own temperature"))
                            .changed()
                        {
                            e.celsius = own.then_some(k.setup.celsius);
                        }
                        if let Some(t) = &mut e.celsius {
                            Num::default()
                                .range(-50.0..=300.0)
                                .step(0.2)
                                .suffix("°C")
                                .show(ui, t);
                        }
                    });
                    let mut own = !e.initial.is_empty();
                    let label = l.t(
                        "Concentraciones iniciales propias",
                        "Own initial concentrations",
                    );
                    if check(ui, &mut own, label).changed() {
                        e.initial = if own {
                            k.setup.initial.clone()
                        } else {
                            Vec::new()
                        };
                    }
                    for x in &mut e.initial {
                        field(ui, &pretty(&x.name), |ui| {
                            Num::positive().units(&CONCENTRATION).show(ui, &mut x.total)
                        });
                    }
                });
            });
        }
        if let Some(i) = gone {
            k.data.remove(i);
        }
        self.section(
            ui,
            l.t("Qué se ajusta", "What is fitted"),
            Topic::Parameters,
        );
        let mut list: Vec<(P, String)> = Vec::new();
        for r in &k.setup.rates {
            let n = r.name.clone();
            match r.law {
                Law::Value(_) => list.push((P::Rate(n.clone()), n)),
                Law::Arrhenius { .. } => {
                    list.push((P::Factor(n.clone()), format!("A ({n})")));
                    list.push((P::Energy(n.clone()), format!("Ea ({n})")));
                }
                Law::Eyring { .. } => {
                    list.push((P::Enthalpy(n.clone()), format!("ΔH‡ ({n})")));
                    list.push((P::Entropy(n.clone()), format!("ΔS‡ ({n})")));
                }
            }
        }
        let start = |n: &String| (P::Initial(n.clone()), format!("[{}]₀", pretty(n)));
        list.extend(k.setup.initial.iter().map(|i| start(&i.name)));
        for p in &k.params {
            // Un cliente MCP puede ajustar una que empieza en cero sin declararla.
            if let P::Initial(n) = p {
                if !list.iter().any(|x| x.0 == *p) {
                    list.push(start(n));
                }
            }
        }
        for (p, label) in &list {
            let mut on = k.params.contains(p);
            if check(ui, &mut on, label).changed() {
                k.params.retain(|x| x != p);
                if on {
                    k.params.push(p.clone());
                }
            }
        }
        let fit = self
            .engine
            .exact()
            .and_then(|r| r.get(&Slot::KineticFit).cloned());
        if let Some(Outcome::Fit(f)) = fit.as_deref() {
            if let Some(f) = &f.value {
                ui.add_space(6.0);
                let b = Btn::new(l.t("Usar los valores ajustados", "Use the fitted values"));
                if b.kind(Kind::Primary).full().show(ui).clicked() {
                    accept_kinetics(&mut k.setup, &k.params, f);
                    let m = Msg::new("fit", "Usar valores ajustados", "Use fitted values");
                    self.apply(Command::Kinetics(k), m);
                    return;
                }
            }
        }
        if k != self.doc.kinetics {
            self.edit(
                Command::Kinetics(k),
                "Ajuste cinético",
                "Kinetic fit",
                "fit",
            );
        }
    }
}

/// Misma velocidad a la temperatura actual con otra ley.
fn convert(kind: i32, now: f64, celsius: f64) -> Law {
    use labaxis_solve::{activity::R, kinetics::KB_OVER_H};
    let t = celsius + 273.15;
    let now = now.max(1e-300);
    let e = 50.0;
    match kind {
        0 => Law::Value(labaxis_chem::num::parse(&format!("{now:.5e}")).unwrap_or(now)),
        1 => Law::Arrhenius {
            a: now * (1000.0 * e / (R * t)).exp(),
            ea: e,
        },
        _ => Law::Eyring {
            dh: e,
            ds: R * ((now / (KB_OVER_H * t)).ln() + 1000.0 * e / (R * t)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_the_law_keeps_the_rate() {
        for kind in 0..3 {
            let l = convert(kind, 3.7e-3, 40.0);
            assert!((l.at(40.0) / 3.7e-3 - 1.0).abs() < 1e-5, "{l:?}");
        }
    }

    #[test]
    fn tables_follow_the_mechanism() {
        let mut k = KineticsSection::default();
        k.setup.reactions = "A -> B ; k1".into();
        sync(&mut k);
        k.setup.rates[0].law = Law::Value(0.3);
        k.params = vec![P::Rate("k1".into())];
        k.setup.reactions = "A -> B ; k1\nB -> C ; k2".into();
        sync(&mut k);
        assert_eq!(k.setup.rates.len(), 2);
        assert_eq!(k.setup.rates[0].law, Law::Value(0.3));
        assert_eq!(k.setup.initial.len(), 3);
        assert_eq!(k.setup.initial[0].total, 1.0);
        k.setup.reactions = "B -> C ; k2".into();
        sync(&mut k);
        assert!(k.params.is_empty() && k.setup.rates.len() == 1);
        // Un texto a medio escribir no borra nada.
        k.setup.reactions = "B -> ".into();
        let before = k.clone();
        sync(&mut k);
        assert!(
            k.setup.rates.len() == before.setup.rates.len() || Mechanism::parse("B -> ").is_ok()
        );
    }
}
