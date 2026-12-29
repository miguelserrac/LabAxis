//! Valoraciones y su ajuste a datos medidos.

use super::inputs::{note, shown, Num};
use crate::{
    app::{App, Cmd},
    help::Topic,
    icons::Icon,
    widgets::{check, combo, field, segmented, Btn, Kind},
};
use egui::Ui;
use labaxis_chem::num;
use labaxis_core::{
    document::Companion,
    import,
    jobs::{Outcome, Slot},
    Command, Msg,
};
use labaxis_solve::{
    fitting::{accept_titration, TitrationParam as P},
    titration::Signal,
};

/// Datos en dos columnas, como texto que se puede editar o pegar.
pub fn pairs_text(a: &[f64], b: &[f64]) -> String {
    let row = |(x, y): (&f64, &f64)| format!("{}\t{}", num::exact(*x), num::exact(*y));
    a.iter().zip(b).map(row).collect::<Vec<_>>().join("\n")
}

impl App {
    pub(super) fn titration_form(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let mut t = self.doc.titration.clone();
        let s = &mut t.setup;
        self.section(ui, l.t("Volúmenes", "Volumes"), Topic::Titration);
        let ml = || Num::positive().suffix("mL");
        field(ui, l.t("Muestra", "Sample"), |ui| {
            ml().show(ui, &mut s.volume)
        });
        field(ui, l.t("Añadir hasta", "Add up to"), |ui| {
            ml().show(ui, &mut s.end)
        });
        self.section(
            ui,
            l.t("Valorante (mol/L)", "Titrant (mol/L)"),
            Topic::Titrant,
        );
        let hint = l.t("Añadir: NaOH, HCl, EDTA…", "Add: NaOH, HCl, EDTA…");
        self.substances(ui, "titrant", &mut s.titrant, hint, 0.1);
        self.section(ui, l.t("Señal", "Signal"), Topic::Signal);
        let mut kind = match s.signal {
            Signal::Ph => 0,
            Signal::Potential => 1,
            Signal::Free(_) => 2,
        };
        let items = [(0, "pH"), (1, l.t("Potencial", "Potential")), (2, "pX")];
        if segmented(ui, &mut kind, &items) {
            let first = self.known().components.iter().find(|c| *c != "H+").cloned();
            s.signal = match kind {
                0 => Signal::Ph,
                1 => Signal::Potential,
                _ => Signal::Free(first.unwrap_or_default()),
            };
            s.indicator = None;
        }
        if let Signal::Free(n) = &mut s.signal {
            let items: Vec<_> = self
                .known()
                .species
                .iter()
                .map(|n| (n.clone(), format!("p[{}]", shown(n))))
                .collect();
            field(ui, l.t("Especie", "Species"), |ui| {
                combo(ui, "free", n, &items, ui.available_width())
            });
        }
        if !matches!(s.signal, Signal::Free(_)) {
            let redox = s.signal == Signal::Potential;
            let mut items = vec![(None, l.t("Sin indicador", "No indicator").to_owned())];
            let unit = if redox { " V" } else { "" };
            items.extend(
                labaxis_data::indicators()
                    .iter()
                    .filter(|i| i.redox == redox)
                    .map(|i| {
                        let r = i.range.map(num::exact);
                        let name = l.t(i.es, i.en);
                        (
                            Some(i.en.to_owned()),
                            format!("{name} ({}–{}{unit})", r[0], r[1]),
                        )
                    }),
            );
            field(ui, l.t("Indicador", "Indicator"), |ui| {
                combo(
                    ui,
                    "indicator",
                    &mut s.indicator,
                    &items,
                    ui.available_width(),
                )
            });
        }
        self.section(ui, l.t("Gráfica inferior", "Lower plot"), Topic::Gran);
        let items = [
            (
                Companion::Derivative,
                l.t("Derivada", "Derivative").to_owned(),
            ),
            (
                Companion::Gran,
                l.t("Función de Gran", "Gran function").to_owned(),
            ),
            (Companion::Species, l.t("Especies", "Species").to_owned()),
            (Companion::None, l.t("Ninguna", "None").to_owned()),
        ];
        combo(
            ui,
            "companion",
            &mut t.companion,
            &items,
            ui.available_width(),
        );
        field(ui, l.t("Puntos", "Points"), |ui| {
            let mut n = t.setup.points as f64;
            Num::default()
                .range(20.0..=1000.0)
                .step(1.0)
                .show(ui, &mut n);
            t.setup.points = n.round() as usize;
        });
        if t != self.doc.titration {
            self.edit(
                Command::Titration(t),
                "Valoración",
                "Titration",
                "titration",
            );
        }
    }

    pub(super) fn titration_fit(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let mut t = self.doc.titration.clone();
        self.section(
            ui,
            l.t("Datos medidos", "Measured data"),
            Topic::FitTitration,
        );
        let n = t.data.v.len();
        ui.horizontal(|ui| {
            let b = Btn::new(l.t("Importar CSV", "Import CSV")).with(Icon::Import);
            if b.show(ui).clicked() {
                self.exec(Cmd::Import);
            }
            if n > 0
                && Btn::new(l.t("Vaciar", "Clear"))
                    .with(Icon::Trash)
                    .show(ui)
                    .clicked()
            {
                t.data.v.clear();
                t.data.y.clear();
            }
        });
        note(
            ui,
            &format!(
                "{}: {n}",
                l.t(
                    "Una fila por lectura: volumen (mL) y señal. Puntos",
                    "One row per reading: volume (mL) and signal. Points"
                )
            ),
        );
        let mut text = pairs_text(&t.data.v, &t.data.y);
        if self.text(ui, "data", &mut text, "0\t2.88\n1\t3.40", 8) {
            if text.trim().is_empty() {
                (t.data.v, t.data.y) = Default::default();
            } else {
                match import::titration(&text) {
                    Ok(d) => (t.data.v, t.data.y) = d,
                    Err(e) => {
                        self.keep_text(ui, "data", &text);
                        self.error(e.text(l).to_owned());
                    }
                }
            }
        }
        self.section(
            ui,
            l.t("Qué se ajusta", "What is fitted"),
            Topic::Parameters,
        );
        let setup = &self.doc.titration.setup;
        let signal = setup.signal.clone();
        let mut list: Vec<(P, String)> = Vec::new();
        let c = l.t("Concentración de", "Concentration of");
        for i in &self.doc.system.inputs {
            let s = l.t("en la muestra", "in the sample");
            list.push((
                P::Sample(i.name.clone()),
                format!("{c} {} {s}", shown(&i.name)),
            ));
        }
        for i in &setup.titrant {
            let s = l.t("en el valorante", "in the titrant");
            list.push((
                P::Titrant(i.name.clone()),
                format!("{c} {} {s}", shown(&i.name)),
            ));
        }
        let k = self.known();
        for a in &k.acids {
            list.push((
                P::Pka(a.clone()),
                format!("pKa {} {}", l.t("de", "of"), shown(a)),
            ));
        }
        if signal == Signal::Potential {
            for a in &k.couples {
                list.push((
                    P::Potential(a.clone()),
                    format!("E° {} {}", l.t("del par de", "of the couple of"), shown(a)),
                ));
            }
        }
        list.push((
            P::Offset,
            if signal == Signal::Potential {
                l.t("E° del electrodo (desfase)", "Electrode E° (offset)")
            } else {
                l.t("Desfase de la señal", "Signal offset")
            }
            .into(),
        ));
        list.push((P::Blank, l.t("Blanco (mL)", "Blank (mL)").into()));
        list.push((
            P::VolumeZero,
            l.t("Error de cero del volumen (mL)", "Volume zero error (mL)")
                .into(),
        ));
        let pool = k.constants.clone();
        for p in &t.data.params {
            if !list.iter().any(|x| x.0 == *p) {
                let name = match p {
                    P::LogK(n) => format!("log K {} {}", l.t("de", "of"), shown(n)),
                    P::Sample(n) | P::Titrant(n) | P::Pka(n) | P::Potential(n) => shown(n),
                    _ => String::new(),
                };
                list.push((p.clone(), name));
            }
        }
        for (p, label) in list {
            let mut on = t.data.params.contains(&p);
            if check(ui, &mut on, &label).changed() {
                t.data.params.retain(|x| *x != p);
                if on {
                    t.data.params.push(p);
                }
            }
        }
        let mut items: Vec<(String, String)> = pool
            .into_iter()
            .filter(|n| !t.data.params.contains(&P::LogK(n.clone())))
            .map(|n| (n.clone(), shown(&n)))
            .collect();
        if !items.is_empty() {
            let title = l.t("Ajustar otro log K…", "Fit another log K…").to_owned();
            items.insert(0, (String::new(), title));
            let mut pick = String::new();
            if combo(ui, "logk", &mut pick, &items, ui.available_width()) {
                t.data.params.push(P::LogK(pick));
            }
        }
        let fit = self
            .engine
            .exact()
            .and_then(|r| r.get(&Slot::TitrationFit).cloned());
        if let Some(Outcome::Fit(f)) = fit.as_deref() {
            if let Some(f) = &f.value {
                let some = t
                    .data
                    .params
                    .iter()
                    .any(|p| matches!(p, P::Sample(_) | P::Titrant(_)));
                ui.add_space(6.0);
                let b = Btn::new(l.t(
                    "Usar las concentraciones ajustadas",
                    "Use the fitted concentrations",
                ));
                if some && b.kind(Kind::Primary).full().show(ui).clicked() {
                    let mut s = self.doc.system.clone();
                    accept_titration(&mut s, &mut t.setup, &t.data, f);
                    let c = Command::Batch(vec![Command::System(s), Command::Titration(t)]);
                    self.apply(
                        c,
                        Msg::new("fit", "Usar valores ajustados", "Use fitted values"),
                    );
                    return;
                }
                note(
                    ui,
                    l.t(
                        "Las constantes ajustadas no cambian la base. Si quieres usarlas, añádelas en Equilibrio ▸ Constantes, con tu ajuste como fuente.",
                        "Fitted constants do not change the database. To use them, add them in Equilibrium ▸ Constants with your fit as the source.",
                    ),
                );
            }
        }
        if t != self.doc.titration {
            self.edit(
                Command::Titration(t),
                "Ajuste de la valoración",
                "Titration fit",
                "fit",
            );
        }
    }
}
