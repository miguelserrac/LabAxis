use crate::{
    activity::Activity,
    build::Problem,
    equilibrium::{Solver, State},
    system::*,
};

fn solve(s: &System) -> (Problem, State) {
    let p = Problem::build(s).unwrap_or_else(|e| panic!("{e}"));
    let r = Solver::new(&p).solve().unwrap_or_else(|e| panic!("{e}"));
    (p, r)
}

fn ph(r: &State) -> f64 {
    -r.log_activity(0)
}

fn c(p: &Problem, r: &State, n: &str) -> f64 {
    let i = p.species.iter().position(|s| s.name == n);
    r.c[i.unwrap_or_else(|| panic!("{n}"))]
}

#[test]
fn pure_water() {
    let (_, r) = solve(&System {
        activity: Activity::Ideal,
        ..Default::default()
    });
    assert!((ph(&r) - 6.9985).abs() <= 0.0005, "{}", ph(&r));
}

#[test]
fn very_dilute_strong_acid() {
    let (_, r) = solve(&System {
        activity: Activity::Ideal,
        ..System::with(&[("HCl", 1e-8)])
    });
    assert!((ph(&r) - 6.977).abs() < 0.0005, "{}", ph(&r));
}

#[test]
fn acetic_acid() {
    let (p, r) = solve(&System {
        activity: Activity::Ideal,
        ..System::with(&[("CH3COOH", 0.1)])
    });
    assert!((ph(&r) - 2.881).abs() < 0.0005, "{}", ph(&r));
    let sum = c(&p, &r, "Acetate-") + c(&p, &r, "H(Acetate)");
    assert!((sum - 0.1).abs() < 1e-12);
}

#[test]
fn mixtures_with_solids_gases_and_redox() {
    // Calcita en agua abierta al aire.
    let mut s = System::with(&[("CaCO3", 0.01)]);
    s.gases = vec![Gas {
        name: "CO2(g)".into(),
        pressure: 4e-4,
        volume: None,
    }];
    s.solids = Solids::All;
    let (p, r) = solve(&s);
    assert!((ph(&r) - 8.25).abs() < 0.1, "{}", ph(&r));
    assert_eq!(p.phases[r.solids[0].0].name, "Calcite");
    // Cerrado: todo el gas queda en los balances.
    s.gases[0].volume = Some(10.0);
    let (_, r) = solve(&s);
    assert!(r.gases[0] > 0.0);
    // Fe(II)/Fe(III) a partes iguales con cloruro ideal.
    let mut s = System::with(&[("FeCl2", 1e-3), ("FeCl3", 1e-3), ("HCl", 0.1)]);
    s.pe = Pe::Balance;
    s.coupled = vec!["Fe".into()];
    let (p, r) = solve(&s);
    let pe = -r.log_activity(p.electron.unwrap());
    assert!((12.0..13.1).contains(&pe), "{pe}");
    // pe fijo y pH por balance de carga.
    s.pe = Pe::Fixed(pe);
    let (_, q) = solve(&s);
    assert!((ph(&q) - ph(&r)).abs() < 1e-8, "{} {}", ph(&q), ph(&r));
    s.pe = Pe::Balance;
    s.inputs.remove(1);
    let p = Problem::build(&s).unwrap();
    assert_eq!(Solver::new(&p).solve().unwrap_err().code, "pe_undefined");
}

#[test]
fn custom_constants() {
    let mut s = System::with(&[("L-", 0.1)]);
    s.activity = Activity::Ideal;
    s.custom = vec![Custom {
        name: "HL".into(),
        reaction: "HL = H+ + L-".into(),
        log_k: -4.757,
        source: "prueba".into(),
        ..Default::default()
    }];
    let (_, r) = solve(&s);
    assert!((ph(&r) - 2.881).abs() < 0.0005, "{}", ph(&r));
    s.custom[0].reaction = "H+ + L- = HL".into();
    s.custom[0].log_k = 4.757;
    let (_, q) = solve(&s);
    assert!((ph(&r) - ph(&q)).abs() < 1e-12);
    s.custom[0].source.clear();
    assert!(Problem::build(&s).is_err());
}

/// El mismo sólido propio que uno de la base debe dar el mismo resultado.
#[test]
fn custom_solid_equals_the_database_one() {
    let mut s = System::with(&[("AgNO3", 0.01), ("NaCl", 0.02)]);
    s.solids = Solids::List(vec!["Cerargyrite".into()]);
    let (_, a) = solve(&s);
    let k = labaxis_data::base().phase("Cerargyrite").unwrap().log_k;
    s.solids = Solids::List(vec!["Sal(s)".into()]);
    s.custom = vec![Custom {
        name: "Sal(s)".into(),
        reaction: "Sal(s) = Ag+ + Cl-".into(),
        log_k: k,
        solid: true,
        source: "prueba".into(),
        ..Default::default()
    }];
    let (_, b) = solve(&s);
    assert!((a.solids[0].1 - b.solids[0].1).abs() < 1e-14);
    s.custom[0].reaction = "Ag+ + Cl- = Sal(s)".into();
    s.custom[0].log_k = -k;
    let (_, b) = solve(&s);
    assert!((a.solids[0].1 - b.solids[0].1).abs() < 1e-14);
}
