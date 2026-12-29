//! Sistemas que se comparan con PHREEQC. Los usan la prueba y el generador.

use labaxis_solve::{activity::Activity, system::*};

pub struct Case {
    pub name: String,
    pub system: System,
}

fn case(name: &str, system: System) -> Case {
    Case {
        name: name.into(),
        system,
    }
}

fn ph(inputs: &[(&str, f64)], ph: f64) -> System {
    System {
        ph: Ph::Fixed(ph),
        ..System::with(inputs)
    }
}

/// Generador congruencial: los casos deben ser siempre los mismos.
struct Seed(u64);

impl Seed {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as f64 / (1u64 << 31) as f64
    }
}

pub fn cases() -> Vec<Case> {
    let list = |v: &[&str]| Solids::List(v.iter().map(|s| (*s).to_owned()).collect());
    let mut out = vec![
        case("agua pura", System::default()),
        case("HCl 0,1", System::with(&[("HCl", 0.1)])),
        case("HCl 1e-8", System::with(&[("HCl", 1e-8)])),
        case("NaOH 0,01", System::with(&[("NaOH", 0.01)])),
        case("acético 0,1", System::with(&[("CH3COOH", 0.1)])),
        case(
            "tampón acetato",
            System::with(&[("CH3COOH", 0.05), ("CH3COONa", 0.05)]),
        ),
        case("fosfórico 0,02", System::with(&[("H3PO4", 0.02)])),
        case(
            "tampón fosfato",
            System::with(&[("NaH2PO4", 0.025), ("Na2HPO4", 0.025)]),
        ),
        case("cítrico 0,01", System::with(&[("C6H8O7", 0.01)])),
        case("amoniaco 0,05", System::with(&[("NH3", 0.05)])),
        case(
            "carbonato sódico",
            System::with(&[("Na2CO3", 0.01), ("NaCl", 0.1)]),
        ),
        case("sulfúrico 0,05", System::with(&[("H2SO4", 0.05)])),
        case(
            "cinc y EDTA",
            ph(&[("ZnSO4", 1e-3), ("Edta-4", 2e-3), ("NaCl", 0.05)], 6.0),
        ),
        case(
            "calcio, magnesio y EDTA",
            ph(&[("CaCl2", 2e-3), ("MgCl2", 1e-3), ("Edta-4", 2e-3)], 10.0),
        ),
        case(
            "cobre y etilendiamina",
            ph(&[("CuSO4", 1e-3), ("Ethylenediamine", 5e-3)], 8.0),
        ),
        case(
            "cadmio y cloruro",
            ph(&[("CdCl2", 1e-3), ("NaCl", 0.3)], 5.0),
        ),
        case(
            "plata y amoniaco",
            ph(&[("AgNO3", 1e-3), ("NH3", 0.05)], 9.5),
        ),
        case(
            "níquel, citrato y NTA",
            ph(
                &[("NiCl2", 1e-3), ("Citrate-3", 2e-3), ("Nta-3", 5e-4)],
                7.0,
            ),
        ),
        case(
            "aluminio y fluoruro",
            ph(&[("AlCl3", 1e-3), ("NaF", 5e-3)], 4.0),
        ),
        case("cromo hexavalente", ph(&[("K2Cr2O7", 0.01)], 3.0)),
        case("molibdato", ph(&[("Na2MoO4", 0.01)], 4.5)),
        case("vanadio(V)", ph(&[("VO2+", 1e-3), ("NaCl", 0.1)], 6.0)),
        case(
            "mercurio y haluros",
            ph(&[("HgCl2", 1e-3), ("KI", 5e-3), ("NaBr", 0.01)], 5.0),
        ),
    ];
    for t in [5.0, 40.0, 60.0] {
        for (n, s) in [
            (
                "carbonato",
                System::with(&[("NaHCO3", 0.02), ("CaCl2", 1e-4)]),
            ),
            (
                "acético",
                System::with(&[("CH3COOH", 0.01), ("NaCl", 0.05)]),
            ),
        ] {
            out.push(case(&format!("{n} a {t} °C"), System { celsius: t, ..s }));
        }
    }
    // Precipitación.
    for (n, i, solids) in [
        (
            "calcita",
            vec![("CaCl2", 0.01), ("Na2CO3", 0.01)],
            vec!["Calcite"],
        ),
        (
            "yeso",
            vec![("CaCl2", 0.05), ("Na2SO4", 0.05)],
            vec!["Gypsum"],
        ),
        (
            "cloruro de plata",
            vec![("AgNO3", 0.01), ("NaCl", 0.02)],
            vec!["Cerargyrite"],
        ),
        (
            "haluros de plata",
            vec![("AgNO3", 0.01), ("NaCl", 0.01), ("KBr", 0.005)],
            vec!["Cerargyrite", "Bromyrite"],
        ),
        (
            "barita y witherita",
            vec![("BaCl2", 0.01), ("Na2SO4", 0.004), ("Na2CO3", 0.01)],
            vec!["Barite", "Witherite"],
        ),
        (
            "hidróxidos",
            vec![("MgCl2", 0.01), ("Al2(SO4)3", 0.001), ("NaOH", 0.02)],
            vec!["Brucite", "Gibbsite"],
        ),
        (
            "fluorita disuelta",
            vec![("CaCl2", 1e-4), ("NaF", 1e-4)],
            vec!["Fluorite"],
        ),
        (
            "yoduro de plomo",
            vec![("Pb(NO3)2", 0.005), ("KI", 0.02)],
            vec!["PbI2"],
        ),
        (
            "fosfatos de calcio",
            vec![("CaCl2", 0.01), ("Na2HPO4", 0.006)],
            vec!["Hydroxylapatite"],
        ),
    ] {
        let s = System {
            solids: list(&solids),
            ..System::with(&i)
        };
        out.push(case(n, s));
    }
    // Sistemas abiertos a un gas.
    let co2 = |p: f64| {
        vec![Gas {
            name: "CO2(g)".into(),
            pressure: p,
            volume: None,
        }]
    };
    out.push(case(
        "agua con CO2 del aire",
        System {
            gases: co2(4.2e-4),
            ..System::default()
        },
    ));
    out.push(case(
        "calcita abierta al aire",
        System {
            gases: co2(4.2e-4),
            solids: list(&["Calcite"]),
            ..System::with(&[("CaCO3", 0.01)])
        },
    ));
    // Redox con pe fijo: puntos de los diagramas de Pourbaix.
    for (n, i, coupled, points) in [
        (
            "hierro",
            vec![("Fe+2", 1e-5)],
            "Fe",
            vec![
                (2.0, 13.0),
                (4.0, 8.0),
                (3.0, 12.0),
                (7.0, 2.0),
                (9.0, -4.0),
            ],
        ),
        (
            "manganeso",
            vec![("Mn+2", 1e-5)],
            "Mn",
            vec![(1.0, 19.0), (8.0, 8.0), (2.0, 17.0)],
        ),
        (
            "cobre con cloruro",
            vec![("Cu+2", 1e-5), ("NaCl", 0.1)],
            "Cu",
            vec![(4.0, 8.0), (6.0, 3.0), (5.0, 5.0)],
        ),
        (
            "nitrógeno",
            vec![("NO3-", 1e-3)],
            "N",
            vec![(7.0, 6.1), (4.0, 10.0)],
        ),
        (
            "cromo",
            vec![("CrO4-2", 1e-5)],
            "Cr",
            vec![(4.0, 13.0), (7.0, 7.5)],
        ),
        (
            "azufre",
            vec![("SO4-2", 1e-3)],
            "S",
            vec![(7.0, -3.6), (5.0, -1.0)],
        ),
    ] {
        for (p, e) in points {
            out.push(case(
                &format!("{n} a pH {p} y pe {e}"),
                System {
                    pe: Pe::Fixed(e),
                    coupled: vec![coupled.into()],
                    ..ph(&i, p)
                },
            ));
        }
    }
    // Solubilidad de un sólido a pH y pe dados.
    for (n, i, solid, coupled, p, e) in [
        (
            "ferrihidrita",
            ("Fe+3", 1e-3),
            "Ferrihydrite",
            "Fe",
            6.0,
            8.0,
        ),
        ("hematites", ("Fe+3", 1e-3), "Hematite", "Fe", 4.0, 5.0),
        ("cuprita", ("Cu+2", 1e-3), "Cuprite", "Cu", 8.0, 2.0),
        ("cobre metálico", ("Cu+2", 1e-3), "Cumetal", "Cu", 5.0, 1.0),
        ("pirolusita", ("Mn+2", 1e-3), "Pyrolusite", "Mn", 5.0, 15.0),
    ] {
        out.push(case(
            &format!("{n} a pH {p} y pe {e}"),
            System {
                pe: Pe::Fixed(e),
                coupled: vec![coupled.into()],
                solids: list(&[solid]),
                ..ph(&[i, ("NaCl", 0.01)], p)
            },
        ));
    }
    // pe por balance de electrones.
    for (n, i, e) in [
        (
            "Fe(II) y Fe(III)",
            vec![("FeCl2", 1e-3), ("FeCl3", 5e-4), ("HCl", 0.05)],
            vec!["Fe"],
        ),
        (
            "Mn(VII) y Fe(II)",
            vec![("KMnO4", 1e-4), ("FeSO4", 1e-3), ("H2SO4", 0.05)],
            vec!["Fe", "Mn"],
        ),
    ] {
        out.push(case(
            n,
            System {
                pe: Pe::Balance,
                coupled: e.iter().map(|e| (*e).to_owned()).collect(),
                ..System::with(&i)
            },
        ));
    }
    // Mezclas pseudoaleatorias a pH fijo.
    let cations = [
        "CaCl2", "MgSO4", "ZnCl2", "Cu(NO3)2", "NiSO4", "Pb(NO3)2", "Cd(NO3)2", "AlCl3",
    ];
    let ligands = [
        "Acetate-",
        "Citrate-3",
        "NaF",
        "Na2CO3",
        "Na2HPO4",
        "Tartarate-2",
        "Glycine-",
        "Edta-4",
        "NH4Cl",
        "Salicylate-2",
    ];
    let mut r = Seed(20260101);
    for k in 0..30 {
        let mut pick = |v: &[&'static str]| v[(r.next() * v.len() as f64) as usize];
        let (a, b, c) = (pick(&cations), pick(&cations), pick(&ligands));
        let d = pick(&ligands);
        let mut q = |lo: f64, hi: f64| 10f64.powf(lo + (hi - lo) * r.next());
        let mut i = vec![
            (a, q(-5.0, -2.5)),
            (c, q(-4.0, -2.0)),
            ("NaCl", q(-3.0, -0.7)),
        ];
        if a != b {
            i.push((b, q(-5.0, -2.5)));
        }
        if c != d {
            i.push((d, q(-4.0, -2.0)));
        }
        let p = 2.5 + 8.5 * r.next();
        let mut s = ph(&i, (p * 100.0).round() / 100.0);
        if k % 5 == 4 {
            s.activity = Activity::Davies;
            s.celsius = 35.0;
        }
        out.push(case(&format!("mezcla {}", k + 1), s));
    }
    out
}
