//! Panel izquierdo: datos de entrada de cada módulo.
//!
//! Cada formulario trabaja sobre una copia de su sección y envía una orden solo
//! si algo ha cambiado.

mod calc;
mod diagram;
mod inputs;
mod kinetics;
mod system;
mod thermo;
mod titration;

pub use inputs::{common_name, shown, suggest, typing, Draft, Wanted};

use crate::{app::App, theme::Tokens, widgets};
use egui::{Id, ScrollArea, Stroke, Ui};
use labaxis_core::{Document, Module};
use labaxis_data::Kind;
use labaxis_solve::{build::Problem, fitting, titration as titrate};
use std::{collections::HashMap, sync::Arc};

/// Parte del formulario a la vista.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Main,
    Solution,
    Conditions,
    Constants,
    Fit,
}

#[derive(Default)]
pub struct Forms {
    part: HashMap<Module, Part>,
    /// Textos a medio escribir.
    drafts: HashMap<Id, Draft>,
    known: Known,
    /// En este fotograma se confirma todo lo que esté a medio escribir.
    pub flush: bool,
}

/// Lo que se puede elegir con el sistema actual.
#[derive(Default)]
pub struct Known {
    doc: Option<Arc<Document>>,
    pub components: Vec<String>,
    pub species: Vec<String>,
    pub solids: Vec<String>,
    /// Constantes de equilibrio ajustables.
    pub constants: Vec<String>,
    pub acids: Vec<String>,
    pub couples: Vec<String>,
}

impl Known {
    fn read(d: &Arc<Document>) -> Known {
        let p = match d.module {
            Module::Titration => titrate::problem(&d.system, &d.titration.setup),
            _ => Problem::build(&d.system),
        };
        let mut k = Known {
            doc: Some(d.clone()),
            ..Default::default()
        };
        let Ok(p) = p else { return k };
        let own = |n: &&String| !["H2O", "e-"].contains(&n.as_str());
        k.components = p.components.iter().map(|c| c.name.clone()).collect();
        k.components.retain(|n| own(&n));
        k.species = p.species.iter().map(|s| s.name.clone()).collect();
        k.species.retain(|n| own(&n));
        k.species.sort();
        k.species.dedup();
        let solids = p.phases.iter().filter(|x| !x.gas);
        k.solids = solids.map(|x| x.name.clone()).collect();
        k.solids.sort();
        let c = p.constants.iter().filter(|c| c.kind != Kind::Couple);
        k.constants = c.map(|c| c.name.clone()).collect();
        k.constants.sort();
        if d.module == Module::Titration {
            k.acids = fitting::acids(&p);
            k.couples = fitting::couples(&p);
        }
        k
    }
}

impl Forms {
    /// Olvida lo que se estaba escribiendo: el documento ha cambiado por debajo.
    pub fn reset(&mut self) {
        self.drafts.clear();
    }

    /// Hay un texto que todavía no está en el documento.
    pub fn pending(&self) -> bool {
        self.drafts.values().any(Draft::pending)
    }

    /// Lleva a la vista los datos medidos.
    pub fn fit_tab(&mut self) {
        self.part.insert(Module::Titration, Part::Fit);
        self.part.insert(Module::Kinetics, Part::Fit);
    }

    pub fn show(&mut self, m: Module, p: Part) {
        self.part.insert(m, p);
    }
}

impl App {
    /// Lo que se puede elegir, al día con el documento.
    fn known(&mut self) -> &Known {
        let k = &self.forms.known;
        let same = k.doc.as_ref().is_some_and(|d| {
            Arc::ptr_eq(d, &self.doc)
                || d.module == self.doc.module
                    && d.system == self.doc.system
                    && d.titration.setup == self.doc.titration.setup
        });
        if !same {
            self.forms.known = Known::read(&self.doc);
        }
        &self.forms.known
    }

    pub fn left_panel(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let m = self.doc.module;
        let solution = l.t("Disolución", "Solution");
        let conditions = l.t("Condiciones", "Conditions");
        let constants = l.t("Constantes", "Constants");
        let fit = l.t("Ajuste", "Fit");
        let parts: Vec<(Part, &str)> = match m {
            Module::Equilibrium => vec![
                (Part::Solution, solution),
                (Part::Conditions, conditions),
                (Part::Constants, constants),
            ],
            Module::Diagrams => vec![
                (Part::Main, l.t("Diagrama", "Diagram")),
                (Part::Solution, solution),
                (Part::Conditions, conditions),
                (Part::Constants, constants),
            ],
            Module::Titration => vec![
                (Part::Main, l.t("Valoración", "Titration")),
                (Part::Solution, l.t("Muestra", "Sample")),
                (Part::Conditions, conditions),
                (Part::Fit, fit),
            ],
            Module::Kinetics => vec![
                (Part::Main, l.t("Mecanismo", "Mechanism")),
                (Part::Fit, fit),
            ],
            Module::Thermo | Module::Calc => vec![(Part::Main, m.name(l))],
        };
        let mut part = self.forms.part.get(&m).copied().unwrap_or(parts[0].0);
        if !parts.iter().any(|p| p.0 == part) {
            part = parts[0].0;
        }
        let r = ui.max_rect();
        let shown = part;
        if parts.len() > 1 {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.x = 0.0;
                let items: Vec<_> = parts.iter().map(|p| (p.0, p.1.to_owned())).collect();
                widgets::tabs(ui, &mut part, &items);
            });
            let y = ui.cursor().top() - ui.spacing().item_spacing.y;
            let line = Stroke::new(1.0, Tokens::of(ui).border);
            ui.painter().hline(r.x_range(), y, line);
        }
        self.forms.part.insert(m, part);
        if part != shown && self.typing() {
            // Antes de cambiar de pestaña se dibuja una vez más la que se deja,
            // para que confirme lo que se estaba escribiendo.
            part = shown;
            self.confirm();
            ui.ctx().request_repaint();
        }
        let area = ScrollArea::vertical()
            .id_salt((m, part as u8))
            .auto_shrink(false);
        area.show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match (m, part) {
                        (_, Part::Solution) => self.solution_form(ui),
                        (_, Part::Conditions) => self.conditions_form(ui),
                        (_, Part::Constants) => self.constants_form(ui),
                        (Module::Diagrams, _) => self.diagram_form(ui),
                        (Module::Titration, Part::Fit) => self.titration_fit(ui),
                        (Module::Titration, _) => self.titration_form(ui),
                        (Module::Kinetics, Part::Fit) => self.kinetic_fit(ui),
                        (Module::Kinetics, _) => self.mechanism_form(ui),
                        (Module::Thermo, _) => self.thermo_form(ui),
                        (Module::Calc, _) => self.calc_form(ui),
                        (Module::Equilibrium, _) => self.solution_form(ui),
                    }
                    ui.add_space(20.0);
                });
        });
    }
}
