//! Genera los valores de referencia de `tests/phreeqc` con PHREEQC.
//!
//! ```text
//! cargo run -p labaxis-solve --example phreeqc -- <phreeqc> [--check]
//! ```
//!
//! `<phreeqc>` es el ejecutable compilado desde usgs-coupled/phreeqc3 en el
//! commit ad051df9e511c5d3636386b4cf19fa0f8dd1903d. Se usa la misma base que
//! LabAxis, pero sin las líneas `-gamma`: PHREEQC aplica entonces Davies a los
//! iones, 0,1·I a las neutras y a(H2O) = 1 − 0,017·Σm. También se quitan las
//! especies que el conversor excluye.

#[path = "../tests/phreeqc/cases.rs"]
mod cases;

use labaxis_data::{base, excluded};
use labaxis_solve::{build::Problem, system::*};
use std::{collections::BTreeMap, fmt::Write as _, fs, path::Path, process::Command};

/// Base de prueba: sin `-gamma`, sin especies excluidas y sin superficies.
fn test_base(dat: &str) -> String {
    let drop: Vec<(usize, &str)> = excluded().into_iter().map(|(n, l, _)| (l, n)).collect();
    let mut out = String::new();
    let mut skipping = false;
    for (i, l) in dat.lines().enumerate() {
        let t = l.trim();
        if t == "SURFACE_MASTER_SPECIES" {
            break;
        }
        if t.contains(" = ") && !t.starts_with('#') {
            skipping = drop.iter().any(|(k, _)| *k == i + 1);
        } else if t.chars().all(|c| c.is_ascii_uppercase() || c == '_') && !t.is_empty() {
            skipping = false;
        }
        if skipping || t.starts_with("-gamma") || t.starts_with("Dom_") {
            continue;
        }
        out.push_str(l);
        out.push('\n');
    }
    out.push_str("END\n");
    out
}

/// Total de cada elemento, o de cada estado de oxidación.
fn totals(s: &System, by_state: bool) -> BTreeMap<String, f64> {
    let plain = System {
        pe: Pe::Off,
        coupled: Vec::new(),
        gases: Vec::new(),
        ..s.clone()
    };
    let p = Problem::build(&plain).unwrap();
    let mut out = BTreeMap::new();
    for (c, t) in p.components.iter().zip(&p.totals) {
        if c.name == "H+" || *t == 0.0 {
            continue;
        }
        let m = base().master(&c.name).unwrap();
        let several = base()
            .masters
            .iter()
            .filter(|x| x.element == m.element)
            .count()
            > 1;
        let n = if several && by_state && !m.state.is_empty() {
            &m.state
        } else {
            &m.element
        };
        *out.entry(n.clone()).or_insert(0.0) += t;
    }
    out
}

fn input(s: &System, species: &[String]) -> String {
    let mut t = String::new();
    // Con pe fijo el elemento se reparte según ese pe.
    let by_state = !matches!(s.pe, Pe::Fixed(_));
    let fixed_solid = matches!((&s.solids, s.pe), (Solids::List(_), Pe::Fixed(_)));
    let _ = writeln!(t, "SOLUTION 1\n units mol/kgw\n temp {}", s.celsius);
    let _ = match s.ph {
        Ph::Fixed(p) => writeln!(t, " pH {p}"),
        Ph::Balance => writeln!(t, " pH 7 charge"),
    };
    if let Pe::Fixed(e) = s.pe {
        let _ = writeln!(t, " pe {e}");
    }
    let solids = match &s.solids {
        Solids::List(v) => v.clone(),
        _ => Vec::new(),
    };
    for (n, x) in totals(s, by_state) {
        if fixed_solid && s.coupled.contains(&n) {
            // El total disuelto es el que satura el sólido.
            let _ = writeln!(t, " {n} {x:e} {} 0", solids[0]);
        } else {
            let _ = writeln!(t, " {n} {x:e}");
        }
    }
    let phases = !fixed_solid && !(solids.is_empty() && s.gases.is_empty());
    let react = phases || s.pe == Pe::Balance;
    let _ = writeln!(
        t,
        "SELECTED_OUTPUT 1\n -file salida.txt\n -reset false\n -high_precision true\n -solution true\n -state true\n -pH true\n -pe true\n -ionic_strength true\n -molalities {}",
        species.join(" ")
    );
    if phases {
        let _ = writeln!(t, " -equilibrium_phases {}", solids.join(" "));
        let _ = writeln!(t, "EQUILIBRIUM_PHASES 1");
        for p in &solids {
            let _ = writeln!(t, " {p} 0 0");
        }
        for g in &s.gases {
            let _ = writeln!(t, " {} {} 10", g.name, g.pressure.log10());
        }
    }
    if react && !phases {
        let _ = writeln!(t, "REACTION 1\n H2O 1\n 0 moles");
    }
    t + "END\n"
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(exe) = args.first() else {
        eprintln!("uso: phreeqc <ejecutable> [--check]");
        std::process::exit(2);
    };
    let exe = fs::canonicalize(exe).expect("no se encuentra PHREEQC");
    let check = args.iter().any(|a| a == "--check");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let raw = fs::read(root.join("../../data/minteq/minteq.v4.dat")).unwrap();
    let dat: String = raw.iter().map(|b| char::from(*b)).collect();
    let dir = std::env::temp_dir().join(format!("labaxis-phreeqc-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("base.dat"), test_base(&dat)).unwrap();
    let mut out = String::from("case\tquantity\tvalue\n");
    for c in cases::cases() {
        let p = Problem::build(&c.system).unwrap_or_else(|e| panic!("{}: {e}", c.name));
        // Solo especies de la base: PHREEQC no conoce otras.
        let species: Vec<String> = p.species.iter().map(|s| s.name.clone()).collect();
        fs::write(dir.join("caso.pqi"), input(&c.system, &species)).unwrap();
        let _ = fs::remove_file(dir.join("salida.txt"));
        let r = Command::new(&exe)
            .args(["caso.pqi", "caso.pqo", "base.dat"])
            .current_dir(&dir)
            .output()
            .unwrap();
        let sel = fs::read_to_string(dir.join("salida.txt")).unwrap_or_default();
        let log = fs::read_to_string(dir.join("caso.pqo")).unwrap_or_default();
        if !r.status.success() || log.contains("ERROR") || sel.lines().count() < 2 {
            let e: Vec<&str> = log.lines().filter(|l| l.contains("ERROR")).collect();
            panic!(
                "PHREEQC falla en «{}»: {}\n{}",
                c.name,
                e.join("\n"),
                dir.display()
            );
        }
        let mut lines = sel.lines();
        let head: Vec<&str> = lines.next().unwrap().split('\t').map(str::trim).collect();
        let last: Vec<&str> = lines.last().unwrap().split('\t').map(str::trim).collect();
        for (h, v) in head.iter().zip(&last) {
            let q = match *h {
                // Sin pares redox el pe no está determinado.
                "pe" if c.system.pe == Pe::Off => continue,
                "pH" | "pe" | "mu" => (*h).to_owned(),
                h if h.starts_with("m_") => h[2..].split('(').next().map_or(String::new(), |_| {
                    // `m_Fe+2(mol/kgw)` → `Fe+2`
                    h[2..].trim_end_matches("(mol/kgw)").to_owned()
                }),
                h if h.starts_with("d_") || h.is_empty() || h == "soln" || h == "state" => continue,
                h => format!("[{h}]"),
            };
            let x: f64 = v.parse().unwrap_or(f64::NAN);
            // Por debajo de 1e-9 M no se compara.
            if h.starts_with("m_") && x < 1e-9 {
                continue;
            }
            let _ = writeln!(out, "{}\t{q}\t{x:.9e}", c.name);
        }
    }
    let _ = fs::remove_dir_all(&dir);
    let file = root.join("tests/phreeqc/referencia.tsv");
    if !check {
        fs::write(&file, out).unwrap();
        println!("Escrito {}", file.display());
        return;
    }
    // Otro compilador puede cambiar la última cifra.
    let old = fs::read_to_string(&file).unwrap();
    assert_eq!(
        old.lines().count(),
        out.lines().count(),
        "distinto número de valores"
    );
    for (a, b) in old.lines().zip(out.lines()).skip(1) {
        let (ka, va) = a.rsplit_once('\t').unwrap();
        let (kb, vb) = b.rsplit_once('\t').unwrap();
        let (va, vb): (f64, f64) = (va.parse().unwrap(), vb.parse().unwrap());
        assert_eq!(ka, kb);
        assert!(
            (va - vb).abs() <= 1e-6 * va.abs().max(1e-9),
            "{ka}: {va} {vb}"
        );
    }
    println!("Los valores de referencia se reproducen.");
}
