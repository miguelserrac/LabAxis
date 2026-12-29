//! Casos que alguna vez dieron un número erróneo sin avisar o un «Sin solución»
//! que sí la tenía.

use labaxis_solve::{
    activity::Activity,
    diagram::{self, Diagram, Quantity, Variable},
    pourbaix::{self, Pourbaix},
    report::{solve, Checked, Equilibrium, Status},
    system::{Custom, Gas, Input, Pe, Ph, Shift, Solids, System},
    titration::{simulate, Curve, Titration},
};

fn ideal(inputs: &[(&str, f64)]) -> System {
    System {
        activity: Activity::Ideal,
        ..System::with(inputs)
    }
}

fn own(name: &str, reaction: &str, log_k: f64) -> Custom {
    Custom {
        name: name.into(),
        reaction: reaction.into(),
        log_k,
        source: "prueba".into(),
        ..Default::default()
    }
}

fn codes<T>(c: &Checked<T>) -> Vec<&str> {
    c.warnings.iter().map(|m| m.code.as_str()).collect()
}

fn value(s: &System) -> Equilibrium {
    let r = solve(s);
    r.value.unwrap_or_else(|| panic!("{:?}", r.warnings))
}

fn total(e: &Equilibrium, n: &str) -> f64 {
    let c = e.components.iter().find(|c| c.name == n);
    c.unwrap_or_else(|| panic!("{n}")).total
}

fn molality(e: &Equilibrium, n: &str) -> f64 {
    let v: Vec<f64> = e
        .species
        .iter()
        .filter(|s| s.name == n)
        .map(|s| s.molality)
        .collect();
    assert!(v.len() < 2, "{n} repetida");
    v.first().copied().unwrap_or(0.0)
}

fn curve(s: &System, titrant: (&str, f64), end: f64) -> (Curve, Vec<String>) {
    let t = Titration {
        titrant: System::with(&[titrant]).inputs,
        end,
        ..Default::default()
    };
    let r = simulate(s, &t, &|| false);
    let w = r.warnings.iter().map(|m| m.code.clone()).collect();
    (r.value.unwrap(), w)
}

#[test]
fn double_salts_keep_every_part() {
    for n in ["(NH4)2SO4·FeSO4·6H2O", "FeSO4·(NH4)2SO4·6H2O"] {
        let e = value(&ideal(&[(n, 0.01)]));
        assert!((total(&e, "Fe+2") - 0.01).abs() < 1e-15, "{n}");
        assert!((total(&e, "NH4+") - 0.02).abs() < 1e-15, "{n}");
        assert!((total(&e, "SO4-2") - 0.02).abs() < 1e-15, "{n}");
    }
    let e = value(&ideal(&[("K2SO4·Al2(SO4)3·24H2O", 0.005)]));
    assert!((total(&e, "Al+3") - 0.01).abs() < 1e-15);
    assert!((total(&e, "SO4-2") - 0.02).abs() < 1e-15);
    assert!(e.ph < 5.0, "{}", e.ph);
    let e = value(&ideal(&[("CuSO4·5H2O", 0.01)]));
    assert!((total(&e, "Cu+2") - 0.01).abs() < 1e-15);
    // Una parte desconocida es un error, no un olvido.
    assert_eq!(codes(&solve(&ideal(&[("NaCl·XeF2", 0.01)]))), ["unknown"]);
    // El fosgeno no es cloruro de cobalto.
    assert_eq!(codes(&solve(&ideal(&[("COCl2", 0.01)]))), ["unknown"]);
}

#[test]
fn custom_couples_keep_their_electrons() {
    let couple = vec![own("Ce+3", "Ce+4 + e- = Ce+3", 29.0)];
    // Sin redox cada estado va por su lado, y se dice.
    let mut s = ideal(&[("Ce+3", 0.01), ("HCl", 0.1)]);
    s.custom = couple.clone();
    let r = solve(&s);
    assert!(codes(&r).contains(&"idle_couple"));
    let e = r.value.unwrap();
    assert!((molality(&e, "Ce+3") - 0.01).abs() < 1e-12);
    assert_eq!(molality(&e, "Ce+4"), 0.0);
    // A partes iguales, el pe es el log K del par.
    let mut s = ideal(&[("Ce+3", 0.01), ("Ce+4", 0.01), ("HCl", 0.1)]);
    s.custom = couple.clone();
    s.pe = Pe::Balance;
    let e = value(&s);
    assert!((e.pe.unwrap() - 29.0).abs() < 1e-3, "{:?}", e.pe);
    // El Ce(III) no oxida al Fe(II).
    let mut s = ideal(&[
        ("FeCl3", 0.01),
        ("FeCl2", 0.01),
        ("Ce+3", 0.01),
        ("HCl", 1.0),
    ]);
    s.custom = couple;
    s.pe = Pe::Balance;
    s.coupled = vec!["Fe".into()];
    let with = value(&s).pe.unwrap();
    s.inputs.retain(|i| i.name != "Ce+3");
    let without = value(&s).pe.unwrap();
    assert!((with - without).abs() < 1e-3, "{with} {without}");
}

#[test]
fn custom_reactions_replace_the_database_ones() {
    let mut s = ideal(&[("NH4Cl", 0.1)]);
    s.custom = vec![own("NH4+", "NH3 + H+ = NH4+", 9.0)];
    let e = value(&s);
    molality(&e, "NH4+");
    // pH = ½(pKa − log c).
    assert!((e.ph - 5.0).abs() < 1e-3, "{}", e.ph);
    // Con el agua, la constante propia es la que manda.
    let mut s = ideal(&[("NaCl", 0.1)]);
    s.custom = vec![own("H2O", "H+ + OH- = H2O", 14.0)];
    let e = value(&s);
    molality(&e, "OH-");
    assert!((e.ph - 7.0).abs() < 1e-6, "{}", e.ph);
    assert!((e.water_activity - 1.0).abs() < 1e-12);
    // Dos especies básicas: no hay nada que redefinir.
    s.custom = vec![own("Fe+2", "Fe+3 + e- = Fe+2", 13.0)];
    assert_eq!(codes(&solve(&s)), ["custom"]);
}

#[test]
fn custom_species_do_not_repeat_and_can_use_each_other() {
    let ligand = own("CuLig+", "Cu+2 + Lig- = CuLig+", 6.0);
    let mut s = ideal(&[("CuCl2", 1e-3), ("Lig-", 1e-3)]);
    s.ph = Ph::Fixed(5.0);
    s.custom = vec![ligand.clone(), ligand.clone()];
    assert_eq!(codes(&solve(&s)), ["custom"]);
    let second = own("CuLig2", "CuLig+ + Lig- = CuLig2", 4.0);
    s.custom = vec![ligand.clone(), second.clone()];
    let a = molality(&value(&s), "CuLig2");
    s.custom = vec![second, ligand];
    let b = molality(&value(&s), "CuLig2");
    assert!(a > 0.0 && (a - b).abs() < 1e-12 * a, "{a} {b}");
    s.custom = vec![own("Aa+", "Bb+ = Aa+", 1.0), own("Bb+", "Aa+ = Bb+", 1.0)];
    assert_eq!(codes(&solve(&s)), ["custom"]);
}

#[test]
fn a_solid_and_a_species_with_the_same_name_are_different() {
    let mut s = ideal(&[("ZnCl2", 1e-6)]);
    s.ph = Ph::Fixed(9.5);
    let before = value(&s);
    s.custom = vec![Custom {
        solid: true,
        ..own("Zn(OH)2", "Zn(OH)2 + 2 H+ = Zn+2 + 2 H2O", 11.0)
    }];
    let after = value(&s);
    let zn = |e: &Equilibrium| (molality(e, "Zn+2"), molality(e, "Zn(OH)2"));
    assert!(zn(&before).1 > 0.0);
    assert_eq!(zn(&before), zn(&after));
    // Un ajuste mueve solo la que se le pide.
    s.custom.clear();
    s.shifts = vec![Shift {
        name: "Zn(OH)2".into(),
        phase: true,
        by: 1.0,
    }];
    assert_eq!(zn(&before), zn(&value(&s)));
}

#[test]
fn gran_only_gives_volumes_from_straight_lines() {
    for (sample, titrant, end) in [
        (("CH3COOH", 0.1), ("NaOH", 0.1), 25.0),
        (("HCl", 0.1), ("NaOH", 0.1), 25.0),
        (("NH3", 0.1), ("HCl", 0.1), 25.0),
        (("H2SO4", 0.05), ("NaOH", 0.1), 25.0),
        (("H3PO4", 0.1), ("NaOH", 0.1), 50.0),
        (("HCl", 0.1), ("NH3", 0.1), 25.0),
        (("Na2CO3", 0.05), ("HCl", 0.1), 25.0),
        (("H3BO3", 0.1), ("NaOH", 0.1), 25.0),
    ] {
        for activity in [Activity::Ideal, Activity::Davies] {
            let mut s = System::with(&[sample]);
            s.activity = activity;
            let (c, _) = curve(&s, titrant, 2.0 * end);
            for g in &c.gran {
                if let Some(v) = g.volume {
                    let near = [1.0, 0.5]
                        .iter()
                        .any(|k| (v / (k * end) - 1.0).abs() < 2e-3);
                    assert!(near, "{sample:?} {} {v}", g.kind);
                }
            }
        }
    }
}

#[test]
fn an_uneven_jump_is_flagged() {
    let (c, w) = curve(&ideal(&[("H3BO3", 0.01)]), ("NaOH", 0.01), 50.0);
    assert!((c.equivalence[0].volume - 25.0).abs() > 0.3);
    assert_eq!(w, ["uneven_jump"]);
    let (_, w) = curve(&ideal(&[("H3PO4", 0.1)]), ("NaOH", 0.1), 80.0);
    assert!(w.is_empty(), "{w:?}");
}

#[test]
fn closed_gas_follows_the_temperature_axis() {
    let mut s = ideal(&[("Na2CO3", 1e-3), ("HCl", 2e-3)]);
    s.gases = vec![Gas {
        name: "CO2(g)".into(),
        pressure: 0.01,
        volume: Some(5.0),
    }];
    let d = Diagram {
        variable: Variable::Celsius,
        from: 5.0,
        to: 85.0,
        quantity: Quantity::LogC,
        points: 20,
        ..Default::default()
    };
    let c = diagram::compute(&s, &d, &|| false).value.unwrap();
    let y = &c.series.iter().find(|x| x.name == "H2CO3").unwrap().y;
    for (i, t) in [(0, 5.0), (y.len() - 1, 85.0)] {
        s.celsius = t;
        let direct = molality(&value(&s), "H2CO3").log10();
        assert!((y[i] - direct).abs() < 1e-9, "{t}: {} {direct}", y[i]);
    }
}

#[test]
fn closed_gas_keeps_its_volume_in_a_titration() {
    let mut s = ideal(&[]);
    s.ph = Ph::Fixed(3.0);
    s.gases = vec![Gas {
        name: "CO2(g)".into(),
        pressure: 0.1,
        volume: Some(1.0),
    }];
    let t = Titration {
        titrant: System::with(&[("NaCl", 0.01)]).inputs,
        end: 75.0,
        signal: labaxis_solve::titration::Signal::Free("H2CO3".into()),
        ..Default::default()
    };
    let c = simulate(&s, &t, &|| false).value.unwrap();
    let co2 = &c.species.iter().find(|x| x.0 == "H2CO3").unwrap().1;
    // n = c·(V + Vg/(RT·K)), con V y Vg en litros; K sale del primer punto.
    let (v0, vg) = (0.025, 0.025);
    let n = 0.1 * vg / (8.314_462_618e-2 * 298.15);
    let k = (n / co2[0] - v0) / vg;
    let want = n / (0.1 + k * vg);
    let got = co2[co2.len() - 1];
    // El HCO3− a pH 3 es despreciable, pero no nulo.
    assert!((got / want - 1.0).abs() < 2e-3, "{got} {want}");
}

#[test]
fn free_axis_is_the_species_asked_for() {
    let mut s = ideal(&[("FeCl2", 0.01)]);
    s.coupled = vec!["Fe".into()];
    s.pe = Pe::Fixed(13.0);
    s.ph = Ph::Fixed(1.0);
    let d = |n: &str| Diagram {
        variable: Variable::Free(n.into()),
        from: 2.0,
        to: 6.0,
        quantity: Quantity::LogC,
        points: 20,
        ..Default::default()
    };
    assert_eq!(
        codes(&diagram::compute(&s, &d("Fe+3"), &|| false)),
        ["diagram"]
    );
    let c = diagram::compute(&s, &d("Fe+2"), &|| false).value.unwrap();
    let y = &c.series.iter().find(|x| x.name == "Fe+2").unwrap().y;
    assert!((y[0] + 2.0).abs() < 1e-9);
}

#[test]
fn very_stable_complexes_converge() {
    let mut s = ideal(&[("VO2+", 1e-3)]);
    for ph in [13.0, 13.9, 14.0] {
        s.ph = Ph::Fixed(ph);
        value(&s);
    }
    let mut s = ideal(&[("U+4", 1e-3)]);
    for ph in [13.0, 14.0] {
        s.ph = Ph::Fixed(ph);
        value(&s);
    }
    let mut s = ideal(&[("U+4", 1e-3), ("FeCl3", 1e-3)]);
    s.coupled = vec!["U".into(), "Fe".into()];
    s.pe = Pe::Balance;
    for ph in [12.0, 13.0, 14.0] {
        s.ph = Ph::Fixed(ph);
        value(&s);
    }
    let r = pourbaix::compute(
        &ideal(&[("U+4", 1e-3)]),
        &Pourbaix {
            element: "U".into(),
            resolution: 64,
            ..Default::default()
        },
        &|| false,
    );
    assert!(!codes(&r).contains(&"gaps"), "{:?}", r.warnings);
}

#[test]
fn imposed_pe_with_water_couples_has_a_ph() {
    let with = |inputs: &[(&str, f64)], pe: f64, coupled: &[&str]| {
        let mut s = ideal(inputs);
        s.pe = Pe::Fixed(pe);
        s.coupled = coupled.iter().map(|e| (*e).to_owned()).collect();
        value(&s).ph
    };
    let a = with(&[("HCl", 0.01)], 18.0, &["O"]);
    assert!((a - 2.0).abs() < 0.1, "{a}");
    let a = with(&[("HCl", 0.1), ("FeCl3", 1e-3)], 14.0, &["Fe", "O"]);
    assert!((a - 1.0).abs() < 0.05, "{a}");
    let a = with(&[("NaOH", 0.01)], -12.0, &["H"]);
    assert!((a - 12.0).abs() < 0.1, "{a}");
}

#[test]
fn diagrams_warn_like_single_points() {
    let s = ideal(&[("FeCl3", 0.01)]);
    let d = Diagram {
        from: 2.0,
        to: 12.0,
        points: 20,
        ..Default::default()
    };
    assert!(codes(&diagram::compute(&s, &d, &|| false)).contains(&"oversaturated"));
    let map = |s: &System| {
        let d = Pourbaix {
            resolution: 64,
            ..Default::default()
        };
        pourbaix::compute(s, &d, &|| false)
    };
    assert!(codes(&map(&s)).contains(&"oversaturated"));
    // El aviso tiene en cuenta todo el diagrama, no el primer punto de cada zona.
    let mut s = System::with(&[("Fe+2", 1e-6)]);
    s.activity = Activity::Extended;
    s.solids = Solids::All;
    assert!(codes(&map(&s)).contains(&"ionic_range"));
    // La fuerza iónica del aviso es la mayor de la curva.
    let d = Diagram {
        from: -0.3,
        to: 5.0,
        points: 20,
        ..Default::default()
    };
    let r = diagram::compute(&System::with(&[("CH3COOH", 0.01)]), &d, &|| false);
    let m = r.warnings.iter().find(|m| m.code == "ionic_range").unwrap();
    assert!(m.es.contains("1.21"), "{}", m.es);
    // Un componente propio sin concentración.
    let mut s = ideal(&[("CuCl2", 1e-3)]);
    s.custom = vec![own("CuLig+", "Cu+2 + Lig- = CuLig+", 6.0)];
    let d = Diagram {
        from: 2.0,
        to: 5.0,
        points: 20,
        ..Default::default()
    };
    assert_eq!(
        codes(&diagram::compute(&s, &d, &|| false)),
        ["new_component"]
    );
}

#[test]
fn silent_assumptions_are_reported() {
    // Un sólido sin ΔH que casi precipita.
    let mut s = System::with(&[("SrCl2", 1e-4), ("Na2CO3", 1e-4)]);
    s.celsius = 80.0;
    s.solids = Solids::List(vec!["Strontianite".into()]);
    let r = solve(&s);
    let m = r.warnings.iter().find(|m| m.code == "no_enthalpy");
    assert!(
        m.is_some_and(|m| m.es.contains("Strontianite")),
        "{:?}",
        r.warnings
    );
    // Fuerza iónica impuesta por debajo de la real.
    let mut s = System::with(&[("KNO3", 0.4), ("CH3COOH", 0.01)]);
    s.ionic = Some(0.001);
    assert_eq!(codes(&solve(&s)), ["imposed_ionic"]);
    // Un electrolito de fondo sin escribir es un uso normal.
    let mut s = System::with(&[("CH3COOH", 0.01)]);
    s.ionic = Some(0.1);
    assert_eq!(solve(&s).status, Status::Verified);
    // pe fijado sin acoplar nada.
    let mut s = ideal(&[("FeCl2", 1e-3), ("HCl", 0.01)]);
    s.pe = Pe::Fixed(18.0);
    assert!(solve(&s).notes.iter().any(|m| m.code == "decoupled"));
    // Iones sin contraión.
    for n in ["Na+", "Cl-", "HCO3-"] {
        assert_eq!(codes(&solve(&ideal(&[(n, 0.01)]))), ["lone_ions"], "{n}");
    }
    let r = solve(&ideal(&[("Na+", 0.01), ("Cl-", 0.01)]));
    assert_eq!(r.status, Status::Verified);
    // Actividad fijada de algo que también se ha escrito.
    let mut s = ideal(&[("NaCl", 0.1), ("AgNO3", 0.01)]);
    s.fixed = vec![Input {
        name: "Cl-".into(),
        total: -3.0,
    }];
    assert!(codes(&solve(&s)).contains(&"imposed_total"));
    // Gas a más de 1 bar.
    let r = solve(&ideal(&[("Na2CO3", 0.2), ("HCl", 0.4)]));
    assert_eq!(codes(&r), ["gas_pressure"]);
}

#[test]
fn odd_requests_are_explained() {
    let none = || false;
    let s = ideal(&[("H3PO4", 0.01), ("CaCl2", 0.01)]);
    let d = |target: &str| Diagram {
        target: target.into(),
        points: 20,
        ..Default::default()
    };
    // Una forma del fosfato vale por el fosfato.
    let r = diagram::compute(&s, &d("HPO4-2"), &none);
    assert!(!codes(&r).contains(&"target"));
    assert!(r.value.unwrap().series.iter().any(|x| x.name == "H3PO4"));
    assert!(codes(&diagram::compute(&s, &d("Zn+2"), &none)).contains(&"target"));
    let far = Diagram {
        from: -20.0,
        to: 40.0,
        ..Default::default()
    };
    assert_eq!(codes(&diagram::compute(&s, &far, &none)), ["diagram"]);
    // La misma sustancia en dos filas.
    let twice = ideal(&[("NaCl", 0.01), ("NaCl", 0.02)]);
    let axis = Diagram {
        variable: Variable::LogTotal("NaCl".into()),
        from: -3.0,
        to: -2.0,
        quantity: Quantity::LogC,
        points: 20,
        ..Default::default()
    };
    let c = diagram::compute(&twice, &axis, &none).value.unwrap();
    let y = &c.series.iter().find(|x| x.name == "Na+").unwrap().y;
    assert!((y[0] + 3.0).abs() < 1e-9, "{}", y[0]);
    let mut s = ideal(&[("NaOH", 0.01)]);
    let gas = Gas {
        name: "CO2(g)".into(),
        pressure: 4e-4,
        volume: None,
    };
    s.gases = vec![gas.clone(), gas];
    assert_eq!(codes(&solve(&s)), ["gas"]);
    for e in ["O", "H"] {
        let d = Pourbaix {
            element: e.into(),
            ..Default::default()
        };
        assert_eq!(codes(&pourbaix::compute(&s, &d, &none)), ["element"]);
    }
    let mut s = ideal(&[("HCl", 0.1)]);
    s.ph = Ph::Fixed(3.0);
    let t = Titration {
        titrant: System::with(&[("NaOH", 0.1)]).inputs,
        ..Default::default()
    };
    assert_eq!(codes(&simulate(&s, &t, &none)), ["signal"]);
}

#[test]
fn several_ph_with_an_imposed_pe_are_reported() {
    // Con el pe fijado, la oxidación del uranio devuelve carga al subir el pH.
    let mut s = ideal(&[("U+4", 0.01), ("NaCl", 0.02)]);
    s.coupled = vec!["U".into()];
    s.pe = Pe::Fixed(-1.0);
    assert!(codes(&solve(&s)).contains(&"several_ph"));
    s.pe = Pe::Fixed(4.0);
    assert!(!codes(&solve(&s)).contains(&"several_ph"));
}
