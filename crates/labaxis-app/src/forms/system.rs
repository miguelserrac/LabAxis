//! Composición, condiciones y constantes propias de la disolución.

use super::inputs::{common_name, note, shown, Num};
use super::Wanted;
use crate::{
    app::App,
    help::Topic,
    icons::Icon,
    widgets::{card, check, combo, field, segmented, Btn},
};
use egui::{ScrollArea, Ui};
use labaxis_chem::units::CONCENTRATION;
use labaxis_core::{report::activity_name, Command};
use labaxis_data::{base, Kind};
use labaxis_solve::{
    activity::Activity,
    system::{Custom, Gas, Input, Pe, Ph, Solids, System},
};

/// Elementos con varios estados de oxidación en la base.
pub fn redox_elements() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for r in base().reactions.iter().filter(|r| r.kind == Kind::Couple) {
        let terms = r.stoichiometry.iter().map(|x| x.0.as_str());
        for m in terms.filter_map(|n| base().master(n)) {
            let skip = ["H", "O", "e", "E"].contains(&m.element.as_str());
            if !skip && !v.contains(&m.element) {
                v.push(m.element.clone());
            }
        }
    }
    v.sort();
    v
}

impl App {
    fn save_system(&mut self, s: System, es: &str, en: &str, key: &str) {
        if s != self.doc.system {
            self.edit(Command::System(s), es, en, key);
        }
    }

    pub(super) fn solution_form(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let mut s = self.doc.system.clone();
        self.section(
            ui,
            l.t("Sustancias disueltas", "Dissolved substances"),
            Topic::Substances,
        );
        note(
            ui,
            l.t(
                "Total en mol/kg de agua (≈ mol/L si es diluida)",
                "Total in mol/kg of water (≈ mol/L if dilute)",
            ),
        );
        let mut gone = None;
        for (i, x) in s.inputs.iter_mut().enumerate() {
            let n = Num::positive().units(&CONCENTRATION);
            if self.substance_row(ui, &x.name, &mut x.total, n) {
                gone = Some(i);
            }
        }
        if let Some(i) = gone {
            s.inputs.remove(i);
        }
        let hint = l.t("Añadir: NaCl, Fe+3, acético…", "Add: NaCl, Fe+3, acetic…");
        if let Some(n) = self.picker(ui, "add", hint, Wanted::Substance) {
            if !s.inputs.iter().any(|x| x.name == n) {
                s.inputs.push(Input {
                    name: n,
                    total: 0.01,
                });
            }
        }

        self.section(ui, l.t("Sólidos", "Solids"), Topic::Solids);
        let mut kind = match s.solids {
            Solids::None => 0,
            Solids::All => 1,
            Solids::List(_) => 2,
        };
        let items = [
            (0, l.t("Ninguno", "None")),
            (1, l.t("Todos", "All")),
            (2, l.t("Elegidos", "Chosen")),
        ];
        if segmented(ui, &mut kind, &items) {
            s.solids = match kind {
                0 => Solids::None,
                1 => Solids::All,
                _ => Solids::List(Vec::new()),
            };
        }
        match &mut s.solids {
            Solids::None => note(
                ui,
                l.t(
                    "No precipita nada. Se avisa de lo que precipitaría.",
                    "Nothing precipitates. You are told what would.",
                ),
            ),
            Solids::All => note(
                ui,
                l.t(
                    "Precipita cualquier fase sobresaturada, aunque en la práctica sea muy lenta.",
                    "Any supersaturated phase precipitates, even if it is very slow in practice.",
                ),
            ),
            Solids::List(list) => {
                let mut all = self.known().solids.clone();
                all.extend(
                    list.iter()
                        .filter(|x| !all.contains(x))
                        .cloned()
                        .collect::<Vec<_>>(),
                );
                if all.is_empty() {
                    note(
                        ui,
                        l.t(
                            "Ningún sólido de la base puede formarse con estas sustancias.",
                            "No solid in the database can form from these substances.",
                        ),
                    );
                }
                let area = ScrollArea::vertical().id_salt("solids").max_height(190.0);
                area.show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for n in &all {
                        let mut on = list.contains(n);
                        let f = base().phase(n).map(|p| labaxis_core::pretty(&p.formula));
                        let label = match f {
                            Some(f) if f != *n => format!("{n} · {f}"),
                            _ => n.clone(),
                        };
                        if check(ui, &mut on, &label).changed() {
                            if on {
                                list.push(n.clone());
                            } else {
                                list.retain(|x| x != n);
                            }
                        }
                    }
                });
            }
        }

        self.section(ui, l.t("Gases", "Gases"), Topic::Gases);
        let mut gone = None;
        for (i, g) in s.gases.iter_mut().enumerate() {
            card(ui, |ui| {
                ui.push_id(i, |ui| {
                    let n = Num::positive().suffix("bar");
                    if self.substance_row(ui, &g.name, &mut g.pressure, n) {
                        gone = Some(i);
                    }
                    let mut closed = g.volume.is_some();
                    let items = [
                        (false, l.t("Abierto", "Open")),
                        (true, l.t("Cerrado", "Closed")),
                    ];
                    if segmented(ui, &mut closed, &items) {
                        g.volume = closed.then_some(1.0);
                    }
                    if let Some(v) = &mut g.volume {
                        field(ui, l.t("Gas por kg de agua", "Gas per kg of water"), |ui| {
                            Num::positive().suffix("L").show(ui, v);
                        });
                    }
                });
            });
        }
        if let Some(i) = gone {
            s.gases.remove(i);
        }
        let hint = l.t("Añadir gas: CO2, O2, NH3…", "Add gas: CO2, O2, NH3…");
        if let Some(n) = self.picker(ui, "gas", hint, Wanted::Gas) {
            if !s.gases.iter().any(|x| x.name == n) {
                // La presión del aire en CO2 no se supone: la pone el usuario.
                s.gases.push(Gas {
                    name: n,
                    pressure: 1.0,
                    volume: None,
                });
            }
        }
        self.save_system(s, "Disolución", "Solution", "solution");
    }

    pub(super) fn conditions_form(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let mut s = self.doc.system.clone();
        self.section(ui, "pH", Topic::Ph);
        let mut fixed = matches!(s.ph, Ph::Fixed(_));
        let items = [
            (false, l.t("Balance de carga", "Charge balance")),
            (true, l.t("Fijo", "Fixed")),
        ];
        if segmented(ui, &mut fixed, &items) {
            s.ph = if fixed { Ph::Fixed(7.0) } else { Ph::Balance };
        }
        if let Ph::Fixed(x) = &mut s.ph {
            field(ui, "pH", |ui| {
                Num::default().range(-3.0..=17.0).step(0.02).show(ui, x)
            });
        }

        self.section(ui, l.t("Redox (pe)", "Redox (pe)"), Topic::Redox);
        let mut kind = match s.pe {
            Pe::Off => 0,
            Pe::Fixed(_) => 1,
            Pe::Balance => 2,
        };
        let items = [
            (0, l.t("Sin redox", "Off")),
            (1, l.t("Fijo", "Fixed")),
            (2, l.t("Balance", "Balance")),
        ];
        if segmented(ui, &mut kind, &items) {
            s.pe = match kind {
                0 => Pe::Off,
                1 => Pe::Fixed(4.0),
                _ => Pe::Balance,
            };
        }
        if let Pe::Fixed(x) = &mut s.pe {
            field(ui, "pe", |ui| {
                Num::default().range(-30.0..=30.0).step(0.05).show(ui, x)
            });
        }
        if s.pe == Pe::Off {
            note(
                ui,
                l.t(
                    "Cada estado de oxidación se trata por separado.",
                    "Each oxidation state is treated separately.",
                ),
            );
        } else {
            let present: Vec<String> = {
                let k = self.known();
                let of = |n: &String| base().master(n).map(|m| m.element.clone());
                k.components.iter().filter_map(of).collect()
            };
            let mut list = redox_elements();
            list.retain(|e| present.contains(e) || s.coupled.contains(e));
            if list.is_empty() {
                note(
                    ui,
                    l.t(
                        "Ninguna sustancia de la disolución cambia de estado de oxidación.",
                        "No substance in the solution changes oxidation state.",
                    ),
                );
            } else {
                note(
                    ui,
                    l.t(
                        "Marca los elementos cuyos estados de oxidación están en equilibrio:",
                        "Tick the elements whose oxidation states are in equilibrium:",
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    for e in list {
                        let mut on = s.coupled.contains(&e);
                        if check(ui, &mut on, &e).changed() {
                            s.coupled.retain(|x| *x != e);
                            if on {
                                s.coupled.push(e);
                            }
                        }
                    }
                });
            }
        }

        self.section(ui, l.t("Temperatura", "Temperature"), Topic::Temperature);
        field(ui, l.t("Temperatura", "Temperature"), |ui| {
            Num::default()
                .range(0.0..=100.0)
                .step(0.2)
                .suffix("°C")
                .show(ui, &mut s.celsius)
        });

        self.section(ui, l.t("Actividades", "Activities"), Topic::Activity);
        let models: Vec<(Activity, String)> = Activity::ALL
            .into_iter()
            .map(|a| (a, activity_name(a, l).to_owned()))
            .collect();
        combo(
            ui,
            "activity",
            &mut s.activity,
            &models,
            ui.available_width(),
        );
        let mut fixed = s.ionic.is_some();
        let items = [
            (false, l.t("I calculada", "I calculated")),
            (true, l.t("I fijada", "I fixed")),
        ];
        if segmented(ui, &mut fixed, &items) {
            s.ionic = fixed.then_some(0.1);
        }
        if let Some(i) = &mut s.ionic {
            field(ui, l.t("Fuerza iónica", "Ionic strength"), |ui| {
                Num::positive()
                    .range(0.0..=6.0)
                    .units(&CONCENTRATION)
                    .show(ui, i)
            });
        }

        self.section(
            ui,
            l.t("Actividades fijas", "Fixed activities"),
            Topic::Fixed,
        );
        let mut gone = None;
        for (i, x) in s.fixed.iter_mut().enumerate() {
            let n = Num::default().range(-40.0..=3.0).step(0.05);
            if self.substance_row(ui, &x.name, &mut x.total, n) {
                gone = Some(i);
            }
        }
        if let Some(i) = gone {
            s.fixed.remove(i);
        }
        let free: Vec<String> = self.known().components.clone();
        let free = free
            .into_iter()
            .filter(|c| c != "H+" && !s.fixed.iter().any(|f| f.name == *c));
        let mut items: Vec<(String, String)> = free.map(|c| (c.clone(), shown(&c))).collect();
        if !items.is_empty() {
            let title = l.t("Fijar log a de…", "Fix log a of…").to_owned();
            items.insert(0, (String::new(), title));
            let mut pick = String::new();
            if combo(ui, "fixed", &mut pick, &items, ui.available_width()) {
                s.fixed.push(Input {
                    name: pick,
                    total: -3.0,
                });
            }
        }

        self.section(
            ui,
            l.t("Especies excluidas", "Excluded species"),
            Topic::Excluded,
        );
        let mut gone = None;
        for (i, n) in s.excluded.iter().enumerate() {
            ui.horizontal(|ui| {
                let w = ui.available_width() - 34.0;
                self.name_label(ui, &shown(n), n, w);
                let hint = l.t("Volver a incluir", "Include again");
                if Btn::icon(Icon::Close).hint(hint).show(ui).clicked() {
                    gone = Some(i);
                }
            });
        }
        if let Some(i) = gone {
            s.excluded.remove(i);
        }
        let k = self.known();
        let mut items: Vec<(String, String)> = k
            .species
            .iter()
            .filter(|n| !k.components.contains(n) && *n != "OH-")
            .map(|n| (n.clone(), shown(n)))
            .collect();
        if !items.is_empty() {
            let title = l.t("No tener en cuenta…", "Leave out…").to_owned();
            items.insert(0, (String::new(), title));
            let mut pick = String::new();
            if combo(ui, "exclude", &mut pick, &items, ui.available_width()) {
                s.excluded.push(pick);
            }
        }
        self.save_system(s, "Condiciones", "Conditions", "conditions");
    }

    pub(super) fn constants_form(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let mut s = self.doc.system.clone();
        self.section(
            ui,
            l.t("Buscar en la base", "Search the database"),
            Topic::Constants,
        );
        let hint = l.t("Especie, sólido o gas", "Species, solid or gas");
        if let Some(n) = self.picker(ui, "lookup", hint, Wanted::Any) {
            self.selected = Some(n);
            self.settings.right = true;
        }
        note(
            ui,
            l.t(
                "Al elegir una se abre su ficha a la derecha.",
                "Choosing one opens its record on the right.",
            ),
        );
        self.section(
            ui,
            l.t("Constantes propias", "Your own constants"),
            Topic::Custom,
        );
        let mut gone = None;
        for (i, c) in s.custom.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        let name = if c.name.is_empty() {
                            l.t("Constante nueva", "New constant").to_owned()
                        } else {
                            shown(&c.name)
                        };
                        let w = ui.available_width() - 34.0;
                        self.name_label(ui, &name, &c.name, w);
                        let hint = l.t("Quitar", "Remove");
                        if Btn::icon(Icon::Trash).hint(hint).show(ui).clicked() {
                            gone = Some(i);
                        }
                    });
                    note(ui, l.t("Especie que se define", "Species it defines"));
                    self.text(ui, "name", &mut c.name, "Cu(NH3)4+2", 1);
                    note(ui, l.t("Reacción", "Reaction"));
                    self.text(
                        ui,
                        "reaction",
                        &mut c.reaction,
                        "Cu+2 + 4 NH3 = Cu(NH3)4+2",
                        1,
                    );
                    field(ui, "log K (25 °C, I = 0)", |ui| {
                        Num::default().step(0.01).show(ui, &mut c.log_k)
                    });
                    ui.horizontal(|ui| {
                        let mut on = c.delta_h.is_some();
                        if check(ui, &mut on, "ΔH°").changed() {
                            c.delta_h = on.then_some(0.0);
                        }
                        if let Some(h) = &mut c.delta_h {
                            Num::default()
                                .step(0.1)
                                .suffix("kJ/mol")
                                .width(104.0)
                                .show(ui, h);
                        }
                        check(ui, &mut c.solid, l.t("Es un sólido", "It is a solid"));
                    });
                    note(ui, l.t("Fuente (obligatoria)", "Source (required)"));
                    let hint = l.t("Autor, publicación, año", "Author, publication, year");
                    self.text(ui, "source", &mut c.source, hint, 1);
                });
            });
        }
        if let Some(i) = gone {
            s.custom.remove(i);
            self.forms.reset();
        }
        let add = l.t("Añadir constante", "Add constant");
        if Btn::new(add).with(Icon::New).full().show(ui).clicked() {
            s.custom.push(Custom::default());
        }
        self.save_system(s, "Constantes propias", "Own constants", "custom");
    }

    /// Lista de sustancias con su cantidad y su buscador.
    pub(super) fn substances(
        &mut self,
        ui: &mut Ui,
        id: &str,
        list: &mut Vec<Input>,
        hint: &str,
        start: f64,
    ) {
        let mut gone = None;
        for (i, x) in list.iter_mut().enumerate() {
            let n = Num::positive().units(&CONCENTRATION);
            if self.substance_row(ui, &x.name, &mut x.total, n) {
                gone = Some(i);
            }
        }
        if let Some(i) = gone {
            list.remove(i);
        }
        if let Some(n) = self.picker(ui, id, hint, Wanted::Substance) {
            if !list.iter().any(|x| x.name == n) {
                list.push(Input {
                    name: n,
                    total: start,
                });
            }
        }
    }

    /// Nombre completo de una sustancia para listas de opciones.
    pub(super) fn full_name(&self, name: &str) -> String {
        let c = common_name(name, self.lang());
        if c.is_empty() {
            shown(name)
        } else {
            format!("{} · {c}", shown(name))
        }
    }
}
