//! Comparación con PHREEQC, con la misma base y las mismas molalidades.

#[path = "phreeqc/cases.rs"]
mod cases;

use labaxis_solve::{build::Problem, equilibrium::Solver};
use std::collections::HashMap;

const PH: f64 = 0.002;
const LOG_C: f64 = 0.005;
/// Molalidad a partir de la cual se comparan las especies.
const FLOOR: f64 = 1e-9;

#[test]
fn matches_phreeqc() {
    let mut want: HashMap<&str, HashMap<&str, f64>> = HashMap::new();
    for l in include_str!("phreeqc/referencia.tsv").lines().skip(1) {
        let v: Vec<&str> = l.split('\t').collect();
        want.entry(v[0])
            .or_default()
            .insert(v[1], v[2].parse().unwrap());
    }
    let cases = cases::cases();
    assert_eq!(cases.len(), want.len());
    let mut bad = Vec::new();
    let (mut n, mut worst) = (0, (0.0f64, 0.0f64));
    for c in &cases {
        let want = &want[c.name.as_str()];
        let p = Problem::build(&c.system).unwrap();
        let r = match Solver::new(&p).solve() {
            Ok(r) => r,
            Err(e) => {
                bad.push(format!("{}: {e}", c.name));
                continue;
            }
        };
        let ph = -r.log_activity(p.hydrogen);
        let d = (ph - want["pH"]).abs();
        worst.0 = worst.0.max(d);
        if !(d < PH) {
            bad.push(format!("{}: pH {ph:.4}, PHREEQC {:.4}", c.name, want["pH"]));
        }
        for (s, x) in p.species.iter().zip(&r.c) {
            // H2 y O2 disueltos: PHREEQC los forma siempre con su propio pe.
            if matches!(s.name.as_str(), "O2" | "H2") {
                continue;
            }
            let w = want.get(s.name.as_str()).copied().unwrap_or(0.0);
            if w < FLOOR && *x < FLOOR * 1.02 {
                continue;
            }
            n += 1;
            let d = (x.log10() - w.log10()).abs();
            worst.1 = worst.1.max(d);
            if !(d < LOG_C) {
                bad.push(format!("{}: {} {x:.4e}, PHREEQC {w:.4e}", c.name, s.name));
            }
        }
    }
    println!(
        "{} casos y {n} concentraciones; mayor diferencia: {:.5} en pH y {:.5} en log c",
        cases.len(),
        worst.0,
        worst.1
    );
    assert!(
        bad.is_empty(),
        "{} diferencias:\n{}",
        bad.len(),
        bad.join("\n")
    );
}
