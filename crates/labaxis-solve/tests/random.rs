//! Propiedades que debe cumplir cualquier equilibrio, con sistemas aleatorios.

use labaxis_solve::{activity::Activity, build::Problem, equilibrium::Solver, system::*};

struct Seed(u64);

impl Seed {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[(self.next() * v.len() as f64) as usize]
    }
}

fn random(r: &mut Seed) -> System {
    let all: Vec<&str> = labaxis_data::reagents()
        .iter()
        .map(|x| x.formula)
        .filter(|f| !matches!(*f, "O2" | "Na2S" | "H2S"))
        .collect();
    let mut s = System::default();
    for _ in 0..2 + (r.next() * 5.0) as usize {
        s.inputs.push(Input {
            name: (*r.pick(&all)).into(),
            total: 10f64.powf(-6.0 + 5.0 * r.next()),
        });
    }
    s.activity = *r.pick(&Activity::ALL);
    if r.next() < 0.5 {
        s.ph = Ph::Fixed((r.next() * 1400.0).round() / 100.0);
    }
    if r.next() < 0.5 {
        s.solids = Solids::All;
    }
    if r.next() < 0.3 {
        s.celsius = (5.0 + 70.0 * r.next()).round();
    }
    if r.next() < 0.25 {
        s.gases.push(Gas {
            name: "CO2(g)".into(),
            pressure: 10f64.powf(-5.0 + 4.0 * r.next()),
            volume: (r.next() < 0.5).then_some(1.0),
        });
    }
    if r.next() < 0.3 {
        s.pe = Pe::Fixed((r.next() * 22.0 - 5.0).round());
        s.coupled = vec!["Fe".into(), "Mn".into(), "Cu".into()];
    }
    s
}

/// Comprueba por barrido que ninguna fuerza iónica es coherente con la
/// especiación que produce: el modelo de actividad no tiene solución.
fn has_no_ionic_strength(s: &System) -> bool {
    (0..=80).all(|k| {
        let i = 6.0 * (f64::from(k) / 80.0).powi(2);
        let t = System {
            ionic: Some(i),
            ..s.clone()
        };
        let p = Problem::build(&t).unwrap();
        let Ok(r) = Solver::new(&p).solve() else {
            return true;
        };
        let found: f64 = p
            .species
            .iter()
            .zip(&r.c)
            .map(|(s, c)| 0.5 * s.charge.powi(2) * c)
            .sum();
        found > i
    })
}

// En partes, para que se ejecuten a la vez.
#[test]
fn balances_saturation_and_order_1() {
    check(0x1234_5678_9ABC_DEF1);
}

#[test]
fn balances_saturation_and_order_2() {
    check(0x2545_F491_4F6C_DD1D);
}

#[test]
fn balances_saturation_and_order_3() {
    check(0x9E37_79B9_7F4A_7C15);
}

fn check(seed: u64) {
    let mut r = Seed(seed);
    let mut failed = Vec::new();
    let total = 400;
    let mut without = 0;
    for n in 0..total {
        let s = random(&mut r);
        let p = Problem::build(&s).unwrap();
        let a = match Solver::new(&p).solve() {
            Ok(a) => a,
            Err(_) if has_no_ionic_strength(&s) => {
                without += 1;
                continue;
            }
            Err(e) => {
                failed.push(format!("{n}: {e} {s:?}"));
                continue;
            }
        };
        assert!(a.mass_error < 1e-10);
        if s.ph == Ph::Balance {
            assert!(a.charge_error < 1e-10, "{}", a.charge_error);
        }
        // Ningún sólido permitido queda sobresaturado ni con cantidad negativa.
        for (k, ph) in p.phases.iter().enumerate() {
            assert!(
                !ph.allowed || a.saturation[k] < 1e-8,
                "{n} {} {}",
                ph.name,
                a.saturation[k]
            );
        }
        assert!(a
            .solids
            .iter()
            .all(|x| x.1 >= 0.0 && a.saturation[x.0].abs() < 1e-8));
        // Regla de las fases.
        assert!(a.solids.len() <= p.components.len());
        // El orden de las especies y de las entradas no influye.
        let mut q = p.clone();
        q.species.reverse();
        let Ok(b) = Solver::new(&q).solve() else {
            failed.push(format!("{n}: invertido {s:?}"));
            continue;
        };
        for (x, y) in a.c.iter().zip(b.c.iter().rev()) {
            assert!((x - y).abs() <= 1e-7 * x.max(1e-12), "{n} {x} {y}");
        }
        let mut t = s.clone();
        t.inputs.reverse();
        let q = Problem::build(&t).unwrap();
        let Ok(b) = Solver::new(&q).solve() else {
            failed.push(format!("{n}: invertido {s:?}"));
            continue;
        };
        assert!((a.log_activity(0) - b.log_activity(0)).abs() < 1e-8);
    }
    // Son pocos: pH extremos con el modelo límite o con CO2 abierto.
    println!("{without} de {total} sin fuerza iónica posible");
    assert!(without <= total / 40);
    assert!(
        failed.is_empty(),
        "{} de {total} sin solución:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

/// Llegar a una especie por dos caminos da la misma constante.
#[test]
fn thermodynamic_cycles_close() {
    let mut s = System::with(&[
        ("Fe+2", 1e-4),
        ("Mn+2", 1e-4),
        ("Cu+2", 1e-4),
        ("NaCl", 0.01),
    ]);
    s.ph = Ph::Fixed(4.0);
    s.pe = Pe::Fixed(6.0);
    s.coupled = vec!["Fe".into(), "Mn".into(), "Cu".into()];
    let p = Problem::build(&s).unwrap();
    let a = Solver::new(&p).solve().unwrap();
    // El mismo hierro, dado como Fe(III): cambia la referencia del par.
    s.inputs[0].name = "Fe+3".into();
    s.inputs[1].name = "MnO4-".into();
    s.inputs[2].name = "Cu+".into();
    let q = Problem::build(&s).unwrap();
    let b = Solver::new(&q).solve().unwrap();
    for (i, x) in p.species.iter().enumerate() {
        let j = q.species.iter().position(|y| y.name == x.name);
        let j = j.unwrap_or_else(|| panic!("falta {}", x.name));
        assert!((a.c[i] - b.c[j]).abs() <= 1e-9 * a.c[i], "{}", x.name);
    }
    for (i, x) in p.phases.iter().enumerate() {
        let j = q.phases.iter().position(|y| y.name == x.name).unwrap();
        assert!(
            (a.saturation[i] - b.saturation[j]).abs() < 1e-9,
            "{}",
            x.name
        );
    }
}
