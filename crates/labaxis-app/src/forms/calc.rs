//! Fórmulas, ecuaciones y preparación de disoluciones.

use super::inputs::{note, Num};
use crate::{
    app::{App, Cmd},
    help::Topic,
    icons::Icon,
    widgets::{check, combo, field, segmented, Btn},
};
use egui::Ui;
use labaxis_chem::{
    balance::Equation,
    units::{Amount, CONCENTRATION},
};
use labaxis_core::{document::CalcKind, pretty, Command};

impl App {
    pub(super) fn calc_form(&mut self, ui: &mut Ui) {
        let l = self.lang();
        let mut c = self.doc.calc.clone();
        ui.add_space(4.0);
        let kinds = [
            (
                CalcKind::MolarMass,
                l.t("Masa molar", "Molar mass").to_owned(),
            ),
            (
                CalcKind::Balance,
                l.t("Ajustar una ecuación", "Balance an equation")
                    .to_owned(),
            ),
            (
                CalcKind::Yield,
                l.t(
                    "Reactivo limitante y rendimiento",
                    "Limiting reactant and yield",
                )
                .to_owned(),
            ),
            (
                CalcKind::Solution,
                l.t("Preparar una disolución", "Prepare a solution")
                    .to_owned(),
            ),
            (CalcKind::Dilution, l.t("Diluir", "Dilute").to_owned()),
            (
                CalcKind::Serial,
                l.t("Diluciones seriadas", "Serial dilutions").to_owned(),
            ),
        ];
        combo(ui, "kind", &mut c.kind, &kinds, ui.available_width());
        let molar = || {
            Num::positive()
                .units(&CONCENTRATION)
                .suffix("mol/L")
                .width(104.0)
        };
        let ml = || Num::positive().suffix("mL").width(104.0);
        match c.kind {
            CalcKind::MolarMass => {
                self.section(ui, l.t("Fórmula", "Formula"), Topic::Formula);
                self.text(ui, "formula", &mut c.formula, "CuSO4·5H2O", 1);
                note(
                    ui,
                    l.t(
                        "Hidratos con · o *, cargas como SO4-2 o Fe+3, paréntesis y corchetes.",
                        "Hydrates with · or *, charges like SO4-2 or Fe+3, parentheses and brackets.",
                    ),
                );
            }
            CalcKind::Balance => {
                self.section(ui, l.t("Ecuación", "Equation"), Topic::Balance);
                self.text(
                    ui,
                    "equation",
                    &mut c.equation,
                    "MnO4- + Fe+2 -> Mn+2 + Fe+3",
                    2,
                );
                let label = l.t(
                    "Completar con H₂O y H⁺ o e⁻",
                    "Complete with H₂O and H⁺ or e⁻",
                );
                check(ui, &mut c.complete, label);
            }
            CalcKind::Yield => {
                self.section(ui, l.t("Ecuación", "Equation"), Topic::Yield);
                self.text(ui, "equation", &mut c.equation, "N2 + 3 H2 -> 2 NH3", 2);
                let label = l.t(
                    "Completar con H₂O y H⁺ o e⁻",
                    "Complete with H₂O and H⁺ or e⁻",
                );
                check(ui, &mut c.complete, label);
                let names: Vec<String> = Equation::parse(&c.equation)
                    .map(|e| e.left.iter().map(|t| t.name.clone()).collect())
                    .unwrap_or_default();
                self.section(
                    ui,
                    l.t("Cantidades de partida", "Starting amounts"),
                    Topic::Yield,
                );
                if names.len() != c.quantities.len() && !names.is_empty() {
                    c.quantities.resize(names.len(), Default::default());
                }
                for (i, (n, q)) in names.iter().zip(&mut c.quantities).enumerate() {
                    ui.push_id(i, |ui| amount(ui, &pretty(n), &mut q.amount, l));
                }
                self.section(
                    ui,
                    l.t("Producto obtenido", "Product obtained"),
                    Topic::Yield,
                );
                let mut on = c.obtained.is_some();
                let label = l.t(
                    "He pesado el primer producto",
                    "I weighed the first product",
                );
                if check(ui, &mut on, label).changed() {
                    c.obtained = on.then_some(1.0);
                }
                if let Some(g) = &mut c.obtained {
                    field(ui, l.t("Masa", "Mass"), |ui| {
                        Num::positive()
                            .units(&labaxis_chem::units::MASS)
                            .suffix("g")
                            .show(ui, g)
                    });
                }
            }
            CalcKind::Solution => {
                let p = &mut c.preparation;
                self.section(ui, l.t("Disolución", "Solution"), Topic::Prepare);
                self.text(ui, "reagent", &mut p.formula, "NaCl", 1);
                field(ui, l.t("Concentración", "Concentration"), |ui| {
                    molar().show(ui, &mut p.molarity)
                });
                field(ui, l.t("Volumen", "Volume"), |ui| {
                    ml().show(ui, &mut p.volume)
                });
                self.section(
                    ui,
                    l.t("Reactivo de partida", "Starting reagent"),
                    Topic::Prepare,
                );
                let items = [
                    (false, l.t("Sólido", "Solid")),
                    (true, l.t("Líquido concentrado", "Concentrated liquid")),
                ];
                segmented(ui, &mut p.liquid, &items);
                field(ui, l.t("Riqueza (% p/p)", "Purity (% w/w)"), |ui| {
                    Num::positive()
                        .range(0.001..=100.0)
                        .step(0.1)
                        .suffix("%")
                        .show(ui, &mut p.purity)
                });
                if p.liquid {
                    field(ui, l.t("Densidad", "Density"), |ui| {
                        Num::positive()
                            .range(0.01..=25.0)
                            .step(0.01)
                            .suffix("g/mL")
                            .show(ui, &mut p.density)
                    });
                    note(
                        ui,
                        l.t(
                            "La riqueza y la densidad están en la etiqueta del frasco.",
                            "Purity and density are on the bottle label.",
                        ),
                    );
                }
            }
            CalcKind::Dilution => {
                self.section(ui, l.t("Dilución", "Dilution"), Topic::Dilute);
                field(ui, l.t("De", "From"), |ui| molar().show(ui, &mut c.stock));
                field(ui, l.t("A", "To"), |ui| molar().show(ui, &mut c.molarity));
                field(ui, l.t("Volumen final", "Final volume"), |ui| {
                    ml().show(ui, &mut c.volume)
                });
            }
            CalcKind::Serial => {
                self.section(ui, l.t("Serie", "Series"), Topic::Dilute);
                field(ui, l.t("De", "From"), |ui| molar().show(ui, &mut c.stock));
                field(ui, l.t("Factor", "Factor"), |ui| {
                    Num::positive()
                        .range(1.0..=1e6)
                        .step(0.1)
                        .show(ui, &mut c.factor)
                });
                field(ui, l.t("Pasos", "Steps"), |ui| {
                    let mut n = c.steps as f64;
                    Num::positive().range(1.0..=50.0).step(0.1).show(ui, &mut n);
                    c.steps = n.round() as usize;
                });
                field(ui, l.t("Volumen de cada una", "Volume of each"), |ui| {
                    ml().show(ui, &mut c.volume)
                });
            }
        }
        if matches!(
            c.kind,
            CalcKind::Solution | CalcKind::Dilution | CalcKind::Serial
        ) {
            ui.add_space(8.0);
            let b = Btn::new(l.t("Hoja para imprimir", "Printable sheet")).with(Icon::Print);
            if b.full().show(ui).clicked() {
                self.exec(Cmd::Print);
            }
        }
        if c != self.doc.calc {
            self.edit(Command::Calc(c), "Cálculos", "Calculations", "calc");
        }
    }
}

/// Cantidad de un reactivo: masa, moles, disolución o en exceso.
fn amount(ui: &mut Ui, name: &str, a: &mut Option<Amount>, l: labaxis_core::Lang) {
    let mut kind = match a {
        None => 0,
        Some(Amount::Grams(_)) => 1,
        Some(Amount::Moles(_)) => 2,
        Some(Amount::Solution(..)) => 3,
    };
    let items = [
        (0, l.t("En exceso", "In excess").to_owned()),
        (1, l.t("Masa", "Mass").to_owned()),
        (2, l.t("Moles", "Moles").to_owned()),
        (3, l.t("Disolución", "Solution").to_owned()),
    ];
    field(ui, name, |ui| {
        if combo(ui, "amount", &mut kind, &items, 110.0) {
            *a = match kind {
                0 => None,
                1 => Some(Amount::Grams(1.0)),
                2 => Some(Amount::Moles(1.0)),
                _ => Some(Amount::Solution(0.1, 0.1)),
            };
        }
    });
    match a {
        Some(Amount::Grams(g)) => {
            let u = &labaxis_chem::units::MASS;
            field(ui, "", |ui| {
                Num::positive().units(u).suffix("g").show(ui, g)
            });
        }
        Some(Amount::Moles(n)) => {
            let u = &labaxis_chem::units::AMOUNT;
            field(ui, "", |ui| {
                Num::positive().units(u).suffix("mol").show(ui, n)
            });
        }
        Some(Amount::Solution(c, v)) => {
            field(ui, "", |ui| {
                Num::positive()
                    .units(&CONCENTRATION)
                    .suffix("mol/L")
                    .width(92.0)
                    .show(ui, c);
            });
            field(ui, "", |ui| {
                let mut x = *v * 1000.0;
                Num::positive().suffix("mL").width(92.0).show(ui, &mut x);
                if (x - *v * 1000.0).abs() > 1e-12 * x.abs() {
                    *v = x / 1000.0;
                }
            });
        }
        None => {}
    }
}
