//! Curvas de especiación y diagramas de predominio.

use super::{
    inputs::{note, shown, Num},
    system::redox_elements,
};
use crate::{
    app::App,
    help::Topic,
    widgets::{combo, field, segmented},
};
use egui::Ui;
use labaxis_core::{document::DiagramKind, Command};
use labaxis_data::base;
use labaxis_solve::diagram::{Quantity, Variable};

impl App {
    pub(super) fn diagram_form(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let mut d = self.doc.diagrams.clone();
        ui.add_space(4.0);
        let items = [
            (DiagramKind::Curves, l.t("Curvas", "Curves")),
            (DiagramKind::Pourbaix, "Pourbaix (Eh–pH)"),
        ];
        segmented(ui, &mut d.kind, &items);
        let wide = |ui: &Ui| ui.available_width();
        if d.kind == DiagramKind::Pourbaix {
            let p = &mut d.pourbaix;
            self.section(ui, l.t("Elemento", "Element"), Topic::Pourbaix);
            let mut all = redox_elements();
            // Los de la disolución, primero.
            let own: Vec<String> = {
                let k = self.known();
                let of = |n: &String| base().master(n).map(|m| m.element.clone());
                k.components.iter().filter_map(of).collect()
            };
            all.extend(
                own.iter()
                    .filter(|e| !all.contains(e) && *e != "H")
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            all.dedup();
            all.sort_by_key(|e| !own.contains(e));
            let items: Vec<_> = all.into_iter().map(|e| (e.clone(), e)).collect();
            combo(ui, "element", &mut p.element, &items, wide(ui));
            note(
                ui,
                l.t(
                    "La concentración total y los ligandos son los de la disolución; los sólidos, los que hayas permitido.",
                    "Total concentration and ligands come from the solution; solids are the ones you allowed.",
                ),
            );
            self.section(ui, l.t("Ejes", "Axes"), Topic::Axes);
            let ph = Num::default().range(-3.0..=17.0).step(0.05);
            range(ui, "pH", &mut p.ph, ph);
            let eh = Num::default().range(-3.0..=3.0).step(0.01);
            range(ui, "Eh (V)", &mut p.eh, eh);
            field(ui, l.t("Detalle", "Detail"), |ui| {
                let items = [
                    (128, l.t("Rápido", "Fast").to_owned()),
                    (256, l.t("Normal", "Normal").to_owned()),
                    (512, l.t("Fino", "Fine").to_owned()),
                ];
                combo(ui, "detail", &mut p.resolution, &items, 120.0);
            });
        } else {
            let c = &mut d.curves;
            self.section(ui, l.t("Se representa", "Shown"), Topic::Curves);
            let items = [
                (
                    Quantity::Fraction,
                    l.t("Fracción α de cada especie", "Fraction α of each species")
                        .to_owned(),
                ),
                (
                    Quantity::LogC,
                    l.t("log C de todas las especies", "log C of all species")
                        .to_owned(),
                ),
                (
                    Quantity::Solubility,
                    l.t("Solubilidad de un sólido", "Solubility of a solid")
                        .to_owned(),
                ),
                (
                    Quantity::Buffer,
                    l.t("Capacidad tampón", "Buffer capacity").to_owned(),
                ),
            ];
            let before = c.quantity;
            combo(ui, "quantity", &mut c.quantity, &items, wide(ui));
            let names = match c.quantity {
                Quantity::Fraction => self.known().components.clone(),
                Quantity::Solubility => self.known().solids.clone(),
                _ => Vec::new(),
            };
            let names: Vec<String> = names.into_iter().filter(|n| n != "H+").collect();
            if before != c.quantity && !names.contains(&c.target) {
                c.target = names.first().cloned().unwrap_or_default();
                if c.quantity == Quantity::Buffer {
                    c.variable = Variable::Ph;
                }
            }
            if matches!(c.quantity, Quantity::Fraction | Quantity::Solubility) {
                let mut items: Vec<_> = names
                    .iter()
                    .map(|n| (n.clone(), self.full_name(n)))
                    .collect();
                if !names.contains(&c.target) && !c.target.is_empty() {
                    items.push((c.target.clone(), self.full_name(&c.target)));
                }
                let label = if c.quantity == Quantity::Solubility {
                    l.t("Sólido", "Solid")
                } else {
                    l.t("Componente", "Component")
                };
                field(ui, label, |ui| {
                    combo(ui, "target", &mut c.target, &items, wide(ui))
                });
            }
            self.section(ui, l.t("Eje horizontal", "Horizontal axis"), Topic::Axes);
            let mut kind = match c.variable {
                Variable::Ph => 0,
                Variable::Pe => 1,
                Variable::Free(_) => 2,
                Variable::LogTotal(_) => 3,
                Variable::Celsius => 4,
            };
            let items = [
                (0, "pH".to_owned()),
                (1, "pe".to_owned()),
                (
                    2,
                    l.t("pL: −log a de un ligando", "pL: −log a of a ligand")
                        .to_owned(),
                ),
                (
                    3,
                    l.t(
                        "log de una concentración total",
                        "log of a total concentration",
                    )
                    .to_owned(),
                ),
                (4, l.t("Temperatura", "Temperature").to_owned()),
            ];
            if combo(ui, "variable", &mut kind, &items, wide(ui)) {
                let free = self.known().components.iter().find(|n| *n != "H+").cloned();
                let input = self.doc.system.inputs.first().map(|i| i.name.clone());
                (c.variable, [c.from, c.to]) = match kind {
                    0 => (Variable::Ph, [0.0, 14.0]),
                    1 => (Variable::Pe, [-10.0, 20.0]),
                    2 => (Variable::Free(free.unwrap_or_default()), [0.0, 12.0]),
                    3 => (Variable::LogTotal(input.unwrap_or_default()), [-6.0, 0.0]),
                    _ => (Variable::Celsius, [0.0, 100.0]),
                };
            }
            let names: Vec<String> = match &c.variable {
                Variable::Free(_) => self.known().components.clone(),
                Variable::LogTotal(_) => self
                    .doc
                    .system
                    .inputs
                    .iter()
                    .map(|i| i.name.clone())
                    .collect(),
                _ => Vec::new(),
            };
            if let Variable::Free(n) | Variable::LogTotal(n) = &mut c.variable {
                let of = l.t("De", "Of");
                let items: Vec<_> = names.into_iter().map(|n| (n.clone(), shown(&n))).collect();
                field(ui, of, |ui| combo(ui, "which", n, &items, wide(ui)));
            }
            let mut r = [c.from, c.to];
            let num = match c.variable {
                Variable::Ph => Num::default().range(-3.0..=17.0).step(0.05),
                Variable::Celsius => Num::default().range(0.0..=100.0).step(0.5),
                _ => Num::default().range(-40.0..=40.0).step(0.05),
            };
            range(ui, l.t("Intervalo", "Range"), &mut r, num);
            [c.from, c.to] = r;
            field(ui, l.t("Puntos", "Points"), |ui| {
                let mut n = c.points as f64;
                Num::default()
                    .range(20.0..=1000.0)
                    .step(1.0)
                    .show(ui, &mut n);
                c.points = n.round() as usize;
            });
        }
        if d != self.doc.diagrams {
            self.edit(Command::Diagrams(d), "Diagrama", "Diagram", "diagram");
        }
    }
}

/// Dos números, inicio y final. Un intervalo invertido no se admite.
fn range(ui: &mut Ui, label: &str, r: &mut [f64; 2], n: Num<'_>) {
    let old = *r;
    let copy = n.clone();
    field(ui, label, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        n.width(62.0).show(ui, &mut r[0]);
        ui.label("–");
        copy.width(62.0).show(ui, &mut r[1]);
    });
    if r[0] >= r[1] {
        *r = old;
    }
}
