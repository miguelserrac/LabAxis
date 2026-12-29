//! Ejemplos del menú. Las constantes salen de la base; los datos «medidos» se
//! generan aquí con un error conocido y su nombre lo dice.

use crate::document::{
    CalcKind, CalcSection, Companion, DiagramKind, Document, Module, Preparation, Quantity,
    ThermoKind,
};
use labaxis_chem::{units::Amount, Lang};
use labaxis_data::base;
use labaxis_solve::{
    diagram::{self, Diagram, Variable},
    fitting::{Experiment, KineticParam, Observed, TitrationData, TitrationParam},
    kinetics::{self, Kinetics, Law, Rate},
    pourbaix::Pourbaix,
    system::{Gas, Input, Pe, Ph, Solids, System},
    thermo::{van_t_hoff, VantHoff},
    titration::{self, Signal, Titration},
};

pub struct Example {
    pub id: &'static str,
    pub module: Module,
    pub es: &'static str,
    pub en: &'static str,
    /// Qué enseña.
    pub about: [&'static str; 2],
    make: fn(&mut Document),
}

impl Example {
    pub fn name(&self, l: Lang) -> &'static str {
        l.t(self.es, self.en)
    }

    pub fn build(&self, l: Lang) -> Document {
        let mut d = Document {
            title: self.name(l).into(),
            notes: l.t(self.about[0], self.about[1]).into(),
            module: self.module,
            ..Default::default()
        };
        (self.make)(&mut d);
        d
    }
}

pub fn find(id: &str) -> Option<&'static Example> {
    all().iter().find(|e| e.id == id)
}

/// Ejemplo del primer arranque.
pub const FIRST: &str = "acetic_titration";

fn inputs(v: &[(&str, f64)]) -> Vec<Input> {
    System::with(v).inputs
}

/// Error repetible entre −1 y 1.
fn noise(i: usize) -> f64 {
    let x = (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ (x >> 31)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((x ^ (x >> 29)) >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

fn round(x: f64, d: i32) -> f64 {
    let k = 10f64.powi(d);
    (x * k).round() / k
}

fn acid_base(d: &mut Document) {
    d.system = System::with(&[("CH3COOH", 0.1)]);
    d.titration.setup = Titration {
        titrant: inputs(&[("NaOH", 0.1)]),
        indicator: Some("Phenolphthalein (first transition)".into()),
        ..Default::default()
    };
}

fn measured_titration(d: &mut Document) {
    // La muestra «real» tiene 0,0927 mol/L y el electrodo lee 0,06 de más.
    let real = System::with(&[("CH3COOH", 0.0927)]);
    let t = Titration {
        titrant: inputs(&[("NaOH", 0.1)]),
        end: 40.0,
        ..Default::default()
    };
    if let Some(c) = titration::simulate(&real, &t, &|| false).value {
        let v: Vec<f64> = (0..=40).map(f64::from).collect();
        let at = |x: f64| {
            let i = c.v.partition_point(|a| *a < x).clamp(1, c.v.len() - 1);
            let (a, b) = (c.v[i - 1], c.v[i]);
            let k = if b > a { (x - a) / (b - a) } else { 0.0 };
            c.signal[i - 1] + k * (c.signal[i] - c.signal[i - 1])
        };
        let y = v.iter().enumerate();
        let y = y.map(|(i, x)| round(at(*x) + 0.06 + 0.012 * noise(i), 3));
        d.titration.data = TitrationData {
            y: y.collect(),
            v,
            params: vec![
                TitrationParam::Sample("CH3COOH".into()),
                TitrationParam::Offset,
            ],
        };
    }
    d.system = System::with(&[("CH3COOH", 0.1)]);
    d.titration.setup = t;
}

fn rates(v: &[(&str, Law)]) -> Vec<Rate> {
    v.iter()
        .map(|(n, l)| Rate {
            name: (*n).into(),
            law: *l,
        })
        .collect()
}

fn measured_kinetics(d: &mut Document) {
    let k = Kinetics {
        reactions: "A -> B ; k".into(),
        rates: rates(&[("k", Law::Arrhenius { a: 4.0e8, ea: 62.0 })]),
        initial: inputs(&[("A", 0.1)]),
        end: 600.0,
        points: 16,
        ..Default::default()
    };
    d.kinetics.data = [15.0, 25.0, 35.0]
        .into_iter()
        .enumerate()
        .filter_map(|(e, celsius)| {
            let run = Kinetics {
                celsius,
                ..k.clone()
            };
            let c = kinetics::simulate(&run, &|| false).value?;
            let y = c.c.first()?.iter().enumerate();
            let y = y.map(|(i, y)| Some(round(y + 0.0006 * noise(100 * e + i), 5)));
            Some(Experiment {
                name: format!("{celsius} °C"),
                celsius: Some(celsius),
                series: vec![Observed {
                    species: "A".into(),
                    y: y.collect(),
                }],
                t: c.t.iter().map(|t| round(*t, 3)).collect(),
                ..Default::default()
            })
        })
        .collect();
    d.kinetics.params = vec![
        KineticParam::Factor("k".into()),
        KineticParam::Energy("k".into()),
    ];
    d.kinetics.setup = Kinetics {
        rates: rates(&[("k", Law::Arrhenius { a: 1.0e8, ea: 60.0 })]),
        points: 300,
        ..k
    };
}

/// Autoionización del agua con los datos de la base.
fn water() -> VantHoff {
    let r = base().species("OH-");
    VantHoff {
        log_k: r.map_or(0.0, |r| r.log_k),
        dh: r.and_then(|r| r.delta_h).unwrap_or(0.0),
        ..Default::default()
    }
}

pub fn all() -> &'static [Example] {
    const L: &[Example] = &[
        Example {
            id: "acetic_acid",
            module: Module::Equilibrium,
            es: "Ácido acético 0,1 mol/L",
            en: "Acetic acid 0.1 mol/L",
            about: [
                "pH y especies de un ácido débil. Cambia la concentración o añade acetato de sodio para formar un tampón.",
                "pH and species of a weak acid. Change the concentration or add sodium acetate to make a buffer.",
            ],
            make: |d| d.system = System::with(&[("CH3COOH", 0.1)]),
        },
        Example {
            id: "phosphate_buffer",
            module: Module::Equilibrium,
            es: "Tampón fosfato equimolar",
            en: "Equimolar phosphate buffer",
            about: [
                "Mezcla de KH2PO4 y Na2HPO4. El pH no coincide con el pKa a fuerza iónica cero: compáralo con el modelo ideal.",
                "Mixture of KH2PO4 and Na2HPO4. The pH differs from the pKa at zero ionic strength: compare it with the ideal model.",
            ],
            make: |d| d.system = System::with(&[("KH2PO4", 0.025), ("Na2HPO4", 0.025)]),
        },
        Example {
            id: "calcite_air",
            module: Module::Equilibrium,
            es: "Calcita en agua en contacto con el aire",
            en: "Calcite in water open to the air",
            about: [
                "Exceso de CaCO3 con CO2 a 4,2·10⁻⁴ bar en sistema abierto: el agua dura se vuelve ligeramente básica.",
                "Excess CaCO3 with CO2 at 4.2·10⁻⁴ bar in an open system: hard water becomes slightly basic.",
            ],
            make: |d| {
                d.system = System {
                    gases: vec![Gas {
                        name: "CO2(g)".into(),
                        pressure: 4.2e-4,
                        volume: None,
                    }],
                    solids: Solids::List(vec!["Calcite".into()]),
                    ..System::with(&[("CaCO3", 0.01)])
                };
            },
        },
        Example {
            id: "phosphate_alpha",
            module: Module::Diagrams,
            es: "Especies del ácido fosfórico frente al pH",
            en: "Phosphoric acid species against pH",
            about: [
                "Fracción de cada especie. Las curvas se cruzan en los pKa.",
                "Fraction of each species. The curves cross at the pKa values.",
            ],
            make: |d| {
                d.system = System::with(&[("H3PO4", 0.01)]);
                d.diagrams.curves = Diagram {
                    target: "PO4-3".into(),
                    from: 1.0,
                    to: 13.0,
                    ..Default::default()
                };
            },
        },
        Example {
            id: "edta_calcium",
            module: Module::Diagrams,
            es: "Calcio y AEDT frente al pH",
            en: "Calcium and EDTA against pH",
            about: [
                "Concentración de las especies de calcio con AEDT: por debajo de pH 4 el complejo se rompe.",
                "Concentration of the calcium species with EDTA: below pH 4 the complex breaks down.",
            ],
            make: |d| {
                d.system = System::with(&[("CaCl2", 1e-3), ("Na2H2C10H12N2O8", 1e-3)]);
                d.diagrams.curves = Diagram {
                    quantity: diagram::Quantity::LogC,
                    target: "Ca+2".into(),
                    from: 1.0,
                    to: 13.0,
                    ..Default::default()
                };
            },
        },
        Example {
            id: "gibbsite",
            module: Module::Diagrams,
            es: "Solubilidad del hidróxido de aluminio",
            en: "Solubility of aluminium hydroxide",
            about: [
                "La gibbsita es anfótera: se disuelve en ácido y en base. El aviso recuerda que el diásporo, que tarda mucho en formarse, es aún menos soluble.",
                "Gibbsite is amphoteric: it dissolves in acid and in base. The warning is a reminder that diaspore, which forms very slowly, is even less soluble.",
            ],
            make: |d| {
                d.system = System::with(&[("AlCl3", 0.0)]);
                d.diagrams.curves = Diagram {
                    quantity: diagram::Quantity::Solubility,
                    target: "Gibbsite".into(),
                    from: 4.0,
                    to: 11.0,
                    variable: Variable::Ph,
                    points: 200,
                };
            },
        },
        Example {
            id: "iron_pourbaix",
            module: Module::Diagrams,
            es: "Diagrama de Pourbaix del hierro",
            en: "Pourbaix diagram of iron",
            about: [
                "Especies predominantes de hierro 10⁻⁵ mol/L frente a pH y potencial, con los sólidos hidratados que se forman pronto. El aviso nombra los óxidos más estables, que no se han permitido.",
                "Predominant species of 10⁻⁵ mol/L iron against pH and potential, with the hydrated solids that form quickly. The warning names the more stable oxides, which have not been allowed.",
            ],
            make: |d| {
                d.system = System {
                    solids: Solids::List(vec!["Ferrihydrite".into(), "Fe(OH)2".into()]),
                    coupled: vec!["Fe".into()],
                    ..System::with(&[("FeCl2", 1e-5)])
                };
                d.diagrams.kind = DiagramKind::Pourbaix;
                d.diagrams.pourbaix = Pourbaix {
                    element: "Fe".into(),
                    ph: [1.0, 13.0],
                    ..Default::default()
                };
            },
        },
        Example {
            id: "acetic_titration",
            module: Module::Titration,
            es: "Ácido acético con hidróxido de sodio",
            en: "Acetic acid with sodium hydroxide",
            about: [
                "25 mL de ácido acético 0,1 mol/L con NaOH 0,1 mol/L. Pasa el cursor por la curva para leer valores y prueba otro indicador.",
                "25 mL of 0.1 mol/L acetic acid with 0.1 mol/L NaOH. Move over the curve to read values and try another indicator.",
            ],
            make: acid_base,
        },
        Example {
            id: "carbonate_titration",
            module: Module::Titration,
            es: "Carbonato de sodio con ácido clorhídrico",
            en: "Sodium carbonate with hydrochloric acid",
            about: [
                "Una base diprótica: dos puntos de equivalencia, a 25 y 50 mL.",
                "A diprotic base: two equivalence points, at 25 and 50 mL.",
            ],
            make: |d| {
                d.system = System::with(&[("Na2CO3", 0.1)]);
                d.titration.setup = Titration {
                    titrant: inputs(&[("HCl", 0.1)]),
                    end: 70.0,
                    indicator: Some("Methyl orange".into()),
                    ..Default::default()
                };
            },
        },
        Example {
            id: "edta_titration",
            module: Module::Titration,
            es: "Calcio con AEDT a pH 10",
            en: "Calcium with EDTA at pH 10",
            about: [
                "Valoración complexométrica seguida con pCa.",
                "Complexometric titration followed with pCa.",
            ],
            make: |d| {
                d.system = System {
                    ph: Ph::Fixed(10.0),
                    ..System::with(&[("CaCl2", 0.01)])
                };
                d.titration.setup = Titration {
                    titrant: inputs(&[("Na2H2C10H12N2O8", 0.01)]),
                    signal: Signal::Free("Ca+2".into()),
                    ..Default::default()
                };
                d.titration.companion = Companion::Species;
            },
        },
        Example {
            id: "halides",
            module: Module::Titration,
            es: "Yoduro y cloruro con nitrato de plata",
            en: "Iodide and chloride with silver nitrate",
            about: [
                "Precipitación escalonada: primero AgI y después AgCl.",
                "Stepwise precipitation: first AgI, then AgCl.",
            ],
            make: |d| {
                d.system = System {
                    solids: Solids::List(vec!["Cerargyrite".into(), "Iodyrite".into()]),
                    ..System::with(&[("NaCl", 0.05), ("KI", 0.05)])
                };
                d.titration.setup = Titration {
                    titrant: inputs(&[("AgNO3", 0.1)]),
                    signal: Signal::Free("Ag+".into()),
                    end: 40.0,
                    ..Default::default()
                };
            },
        },
        Example {
            id: "permanganate",
            module: Module::Titration,
            es: "Hierro(II) con permanganato",
            en: "Iron(II) with permanganate",
            about: [
                "Valoración redox en medio sulfúrico, seguida con el potencial.",
                "Redox titration in sulfuric acid, followed with the potential.",
            ],
            make: |d| {
                d.system = System {
                    pe: Pe::Balance,
                    coupled: vec!["Fe".into(), "Mn".into()],
                    ..System::with(&[("FeSO4", 0.05), ("H2SO4", 0.2)])
                };
                d.titration.setup = Titration {
                    titrant: inputs(&[("KMnO4", 0.01)]),
                    signal: Signal::Potential,
                    ..Default::default()
                };
            },
        },
        Example {
            id: "titration_fit",
            module: Module::Titration,
            es: "Ajuste de una valoración (datos simulados)",
            en: "Titration fit (simulated data)",
            about: [
                "Los puntos se han simulado con 0,0927 mol/L y un electrodo que lee 0,06 de más. El ajuste recupera los dos valores.",
                "The points were simulated with 0.0927 mol/L and an electrode reading 0.06 too high. The fit recovers both values.",
            ],
            make: measured_titration,
        },
        Example {
            id: "consecutive",
            module: Module::Kinetics,
            es: "Reacciones consecutivas A → B → C",
            en: "Consecutive reactions A → B → C",
            about: [
                "El intermedio B pasa por un máximo. Cambia k1 y k2 para moverlo.",
                "The intermediate B goes through a maximum. Change k1 and k2 to move it.",
            ],
            make: |d| {
                d.kinetics.setup = Kinetics {
                    reactions: "A -> B ; k1\nB -> C ; k2".into(),
                    rates: rates(&[("k1", Law::Value(0.1)), ("k2", Law::Value(0.05))]),
                    initial: inputs(&[("A", 1.0)]),
                    ..Default::default()
                };
            },
        },
        Example {
            id: "enzyme",
            module: Module::Kinetics,
            es: "Mecanismo de Michaelis-Menten",
            en: "Michaelis-Menten mechanism",
            about: [
                "Enzima, sustrato y complejo, sin suponer estado estacionario. Las constantes son un ejemplo.",
                "Enzyme, substrate and complex, without assuming a steady state. The constants are an example.",
            ],
            make: |d| {
                d.kinetics.setup = Kinetics {
                    reactions: "E + S <-> ES ; kf, kr\nES -> E + P ; kcat".into(),
                    rates: rates(&[
                        ("kf", Law::Value(1e6)),
                        ("kr", Law::Value(100.0)),
                        ("kcat", Law::Value(50.0)),
                    ]),
                    initial: inputs(&[("E", 1e-6), ("S", 1e-3)]),
                    end: 60.0,
                    ..Default::default()
                };
            },
        },
        Example {
            id: "robertson",
            module: Module::Kinetics,
            es: "Problema rígido de Robertson",
            en: "Robertson's stiff problem",
            about: [
                "Tres reacciones con constantes que difieren en nueve órdenes de magnitud, en escala de tiempo logarítmica.",
                "Three reactions with constants nine orders of magnitude apart, on a logarithmic time scale.",
            ],
            make: |d| {
                d.kinetics.setup = Kinetics {
                    reactions: "A -> B ; k1\n2 B -> B + C ; k2\nB + C -> A + C ; k3".into(),
                    rates: rates(&[
                        ("k1", Law::Value(0.04)),
                        ("k2", Law::Value(3e7)),
                        ("k3", Law::Value(1e4)),
                    ]),
                    initial: inputs(&[("A", 1.0)]),
                    end: 1e6,
                    log_time: true,
                    ..Default::default()
                };
            },
        },
        Example {
            id: "arrhenius_fit",
            module: Module::Kinetics,
            es: "Energía de activación a tres temperaturas (datos simulados)",
            en: "Activation energy at three temperatures (simulated data)",
            about: [
                "Datos simulados con Ea = 62 kJ/mol y A = 4·10⁸ s⁻¹. Los dos parámetros salen muy correlacionados, y LabAxis lo avisa.",
                "Data simulated with Ea = 62 kJ/mol and A = 4·10⁸ s⁻¹. Both parameters are strongly correlated, and LabAxis warns about it.",
            ],
            make: measured_kinetics,
        },
        Example {
            id: "neutralisation",
            module: Module::Thermo,
            es: "Autoionización del agua",
            en: "Self-ionisation of water",
            about: [
                "ΔH°, ΔS°, ΔG° y log K con las tablas NBS y con la base de equilibrios, para comparar las dos fuentes.",
                "ΔH°, ΔS°, ΔG° and log K from the NBS tables and from the equilibrium database, to compare both sources.",
            ],
            make: |d| d.thermo.equation = "H2O(l) -> H+ + OH-".into(),
        },
        Example {
            id: "lime",
            module: Module::Thermo,
            es: "Descomposición de la calcita",
            en: "Decomposition of calcite",
            about: [
                "Reacción endotérmica que no es espontánea a 25 °C.",
                "An endothermic reaction that is not spontaneous at 25 °C.",
            ],
            make: |d| d.thermo.equation = "CaCO3(cr, calcite) -> CaO(s) + CO2(g)".into(),
        },
        Example {
            id: "kw_temperature",
            module: Module::Thermo,
            es: "Kw frente a la temperatura",
            en: "Kw against temperature",
            about: [
                "Ecuación de van 't Hoff con el log K y el ΔH° de la base. Supone ΔH° constante si ΔCp vale cero.",
                "Van 't Hoff equation with log K and ΔH° from the database. It assumes a constant ΔH° when ΔCp is zero.",
            ],
            make: |d| {
                d.thermo.kind = ThermoKind::Curve;
                d.thermo.curve = water();
            },
        },
        Example {
            id: "vant_hoff_fit",
            module: Module::Thermo,
            es: "ΔH° y ΔS° a partir de K(T) (datos simulados)",
            en: "ΔH° and ΔS° from K(T) (simulated data)",
            about: [
                "Ajuste de van 't Hoff a valores de log Kw simulados con los datos de la base y un error de ±0,01.",
                "Van 't Hoff fit to log Kw values simulated with database data and an error of ±0.01.",
            ],
            make: |d| {
                d.thermo.kind = ThermoKind::Fit;
                let v = water();
                d.thermo.data = (0..11)
                    .map(|i| {
                        let t = 5.0 * i as f64;
                        [t, round(van_t_hoff(&v, t) + 0.01 * noise(i), 4)]
                    })
                    .collect();
            },
        },
        Example {
            id: "copper_sulfate",
            module: Module::Calc,
            es: "Masa molar del sulfato de cobre pentahidratado",
            en: "Molar mass of copper sulfate pentahydrate",
            about: ["Fórmulas con hidratos, paréntesis y cargas.", "Formulas with hydrates, brackets and charges."],
            make: |d| d.calc = CalcSection::default(),
        },
        Example {
            id: "permanganate_balance",
            module: Module::Calc,
            es: "Ajuste de una ecuación redox",
            en: "Balancing a redox equation",
            about: [
                "LabAxis añade el agua y los protones que faltan.",
                "LabAxis adds the missing water and protons.",
            ],
            make: |d| {
                d.calc.kind = CalcKind::Balance;
                d.calc.equation = "MnO4- + Fe+2 -> Mn+2 + Fe+3".into();
                d.calc.complete = true;
            },
        },
        Example {
            id: "ammonia_yield",
            module: Module::Calc,
            es: "Reactivo limitante en la síntesis del amoniaco",
            en: "Limiting reactant in ammonia synthesis",
            about: [
                "10 g de N2 y 3 g de H2 dan 9,2 g de NH3 en el laboratorio.",
                "10 g of N2 and 3 g of H2 give 9.2 g of NH3 in the laboratory.",
            ],
            make: |d| {
                d.calc.kind = CalcKind::Yield;
                d.calc.equation = "N2 + H2 -> NH3".into();
                d.calc.quantities = [10.0, 3.0]
                    .map(|g| Quantity {
                        amount: Some(Amount::Grams(g)),
                    })
                    .into();
                d.calc.obtained = Some(9.2);
            },
        },
        Example {
            id: "hcl_solution",
            module: Module::Calc,
            es: "HCl 0,1 mol/L a partir del concentrado",
            en: "0.1 mol/L HCl from the concentrate",
            about: [
                "Riqueza y densidad de ejemplo: copia siempre las de la etiqueta de tu frasco.",
                "Example purity and density: always copy those on the label of your bottle.",
            ],
            make: |d| {
                d.calc.kind = CalcKind::Solution;
                d.calc.preparation = Preparation {
                    formula: "HCl".into(),
                    molarity: 0.1,
                    volume: 1000.0,
                    liquid: true,
                    purity: 37.0,
                    density: 1.19,
                };
            },
        },
    ];
    L
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::{run_all, status};
    use labaxis_solve::report::Status;

    #[test]
    fn every_example_gives_a_result() {
        for m in Module::ALL {
            assert!(all().iter().filter(|e| e.module == m).count() >= 2, "{m:?}");
        }
        std::thread::scope(|s| {
            for e in all() {
                s.spawn(move || {
                    let d = e.build(Lang::Es);
                    d.validate().unwrap();
                    let r = run_all(&d, d.module, &|| false);
                    let (w, _) = crate::jobs::messages(&r);
                    let codes: Vec<&str> = w.iter().map(|w| w.code.as_str()).collect();
                    // Solo avisan los que sirven para enseñar un aviso.
                    let want: &[&str] = match e.id {
                        "arrhenius_fit" | "vant_hoff_fit" => &["correlated"],
                        "kw_temperature" => &["constant_dh"],
                        "permanganate" | "gibbsite" | "iron_pourbaix" => &["oversaturated"],
                        _ => &[],
                    };
                    assert_eq!(codes, want, "{}: {w:?}", e.id);
                    let ok = if want.is_empty() {
                        Status::Verified
                    } else {
                        Status::Warnings
                    };
                    assert_eq!(status(&r), Some(ok), "{}", e.id);
                });
            }
        });
        assert!(find(FIRST).is_some());
    }

    #[test]
    fn fits_recover_the_simulated_values() {
        let check = |id: &str, want: &[f64], tol: &[f64]| {
            let d = find(id).unwrap().build(Lang::En);
            let r = run_all(&d, d.module, &|| false);
            let f = r
                .values()
                .find_map(|o| match &**o {
                    crate::Outcome::Fit(f) => f.value.clone(),
                    _ => None,
                })
                .unwrap();
            for ((p, w), t) in f.params.iter().zip(want).zip(tol) {
                assert!((p.value - w).abs() < *t, "{id}: {p:?}");
            }
        };
        check("titration_fit", &[0.0927, 0.06], &[2e-4, 0.01]);
        check("arrhenius_fit", &[4e8, 62.0], &[2e8, 1.0]);
        let v = water();
        check("vant_hoff_fit", &[v.dh], &[0.5]);
    }
}
