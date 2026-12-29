//! Conversor determinista de los ficheros fuente a las tablas compiladas.
//!
//! No contiene ninguna constante: todo sale de `data/`.

use labaxis_chem::Formula;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write as _,
};

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Entrada de la base tal como está en el fichero, ya interpretada.
#[derive(Clone, Debug, Default)]
struct Entry {
    line: usize,
    phase: Option<String>,
    left: Vec<(f64, String)>,
    right: Vec<(f64, String)>,
    text: String,
    log_k: Option<String>,
    delta_h: Option<(f64, String)>,
    analytic: Option<String>,
    id: String,
    source_k: String,
    source_h: String,
    conditions: String,
}

/// Nombre y composición de un ligando orgánico o compuesto de la base.
#[derive(Clone, Debug)]
pub struct Ligand {
    pub formula: String,
    pub label: String,
}

/// Lee una tabla separada por tabuladores, sin comentarios ni cabecera.
pub fn rows(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .skip(1)
        .map(|l| l.split('\t').map(str::trim).collect())
}

pub fn ligands(table: &str) -> BTreeMap<String, Ligand> {
    rows(table)
        .filter(|r| r.len() >= 3)
        .map(|r| {
            let l = Ligand {
                label: r[1].into(),
                formula: r[2].into(),
            };
            (r[0].to_owned(), l)
        })
        .collect()
}

/// Composición de un nombre de la base, con los ligandos desplegados.
pub fn composition(name: &str, ligands: &BTreeMap<String, Ligand>) -> Result<Formula, String> {
    let mut t = name.to_owned();
    // De más largo a más corto: `Isobutyrate` contiene `Butyrate`.
    let mut keys: Vec<&String> = ligands.keys().collect();
    keys.sort_by_key(|k| std::cmp::Reverse(k.len()));
    for k in keys {
        t = t.replace(k.as_str(), &format!("({})", ligands[k].formula));
    }
    Formula::from_database(&t).map_err(|e| format!("{name}: {}", e.es))
}

fn species_list(s: &str) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    let mut k = 1.0;
    for w in s.split_whitespace() {
        if w == "+" {
            continue;
        }
        if let Ok(x) = w.parse::<f64>() {
            k = x;
            continue;
        }
        // Algunas líneas llevan el coeficiente pegado: `8H+`.
        let end = w
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(0);
        if end > 0 {
            k = w[..end].parse().unwrap_or(k);
        }
        out.push((k, w[end..].to_owned()));
        k = 1.0;
    }
    out
}

/// Todo lo que produce el conversor a partir de la base de equilibrios.
pub struct Minteq {
    pub table: String,
    /// Entradas excluidas, con su motivo.
    pub excluded: String,
}

struct Raw {
    masters: Vec<(String, String)>,
    entries: Vec<Entry>,
}

fn read(dat: &str) -> Raw {
    let mut masters = Vec::new();
    let mut entries: Vec<Entry> = Vec::new();
    let mut section = "";
    for (i, raw) in dat.lines().enumerate() {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(c) = t.strip_prefix('#') {
            let Some(e) = entries.last_mut() else {
                continue;
            };
            let Some((k, v)) = c.split_once(':') else {
                continue;
            };
            let v = v.trim().to_owned();
            match k.trim() {
                "Id" => e.id = v,
                "log K source" => e.source_k = v,
                "Delta H source" => e.source_h = v,
                "T and ionic strength" => e.conditions = v,
                _ => {}
            }
            continue;
        }
        if matches!(
            t,
            "SOLUTION_MASTER_SPECIES"
                | "SOLUTION_SPECIES"
                | "PHASES"
                | "SURFACE_MASTER_SPECIES"
                | "SURFACE_SPECIES"
                | "END"
        ) {
            section = t;
            continue;
        }
        // Los comentarios de final de línea no son datos.
        let t = t.split('#').next().unwrap_or(t).trim();
        let words: Vec<&str> = t.split_whitespace().collect();
        match section {
            "SOLUTION_MASTER_SPECIES" => {
                if words.len() >= 2 {
                    masters.push((words[0].to_owned(), words[1].to_owned()));
                }
            }
            "SOLUTION_SPECIES" | "PHASES" => match words[0] {
                "log_k" => {
                    if let Some(e) = entries.last_mut() {
                        e.log_k = Some(words[1].into());
                    }
                }
                "delta_h" => {
                    if let (Some(e), Ok(x)) = (entries.last_mut(), words[1].parse()) {
                        let unit = words.get(2).copied().unwrap_or("kJ");
                        let unit = unit.trim_end_matches("/mol");
                        e.delta_h = Some((x, unit.to_owned()));
                    }
                }
                "-analytic" => {
                    if let Some(e) = entries.last_mut() {
                        e.analytic = Some(words[1..].join(" "));
                    }
                }
                w if w.starts_with('-') => {}
                _ if t.contains(" = ") => {
                    let (a, b) = t.split_once(" = ").unwrap_or((t, ""));
                    let (left, right) = (species_list(a), species_list(b));
                    if section == "PHASES" {
                        // El nombre de la fase es la línea anterior.
                        if let Some(e) = entries.last_mut() {
                            (e.left, e.right) = (left, right);
                            e.text = words.join(" ");
                        }
                    } else {
                        entries.push(Entry {
                            line: i + 1,
                            left,
                            right,
                            text: words.join(" "),
                            ..Default::default()
                        });
                    }
                }
                _ if section == "PHASES" => entries.push(Entry {
                    line: i + 1,
                    phase: Some(words[0].to_owned()),
                    ..Default::default()
                }),
                _ => {}
            },
            _ => {}
        }
    }
    Raw { masters, entries }
}

/// kJ por kilocaloría termoquímica, por definición.
const KCAL: f64 = 4.184;

pub fn minteq(dat: &str, ligand_table: &str, corrections: &str) -> Result<Minteq, String> {
    let ligands = ligands(ligand_table);
    let raw = read(dat);
    let mut excluded = String::from("entry\tline\treason\n");
    let mut out = String::new();
    let drop_master = |n: &str| n.starts_with("Dom_");
    // Elemento y valencia de cada especie maestra; la primaria va sin valencia.
    let mut masters: Vec<(String, String)> = Vec::new();
    for (e, s) in &raw.masters {
        if e == "Alkalinity" || e == "E" || e == "O" || e == "H" || drop_master(s) {
            continue;
        }
        masters.push((e.clone(), s.clone()));
    }
    masters.push(("E".into(), "e-".into()));
    masters.push(("H".into(), "H+".into()));
    let is_master: BTreeSet<&str> = masters
        .iter()
        .map(|m| m.1.as_str())
        .chain(["H2O"])
        .collect();
    let mut last: HashMap<String, usize> = HashMap::new();
    for (i, e) in raw.entries.iter().enumerate() {
        let key = match &e.phase {
            Some(p) => format!("phase {p}"),
            None => defined(e, &is_master).to_owned(),
        };
        // Como en PHREEQC, vale la última definición.
        last.insert(key, i);
    }
    let fixes: Vec<Vec<&str>> = rows(corrections).collect();
    let mut used = BTreeSet::new();
    let mut lines: Vec<String> = Vec::new();
    for (i, e) in raw.entries.iter().enumerate() {
        let name = match &e.phase {
            Some(p) => p.clone(),
            None => defined(e, &is_master).to_owned(),
        };
        let key = match &e.phase {
            Some(p) => format!("phase {p}"),
            None => name.clone(),
        };
        if last[&key] != i {
            let _ = writeln!(
                excluded,
                "{name}\t{}\tdefinición repetida: vale la última",
                e.line
            );
            continue;
        }
        let all = || e.left.iter().chain(&e.right);
        if all().any(|(_, s)| drop_master(s) || s.contains("Dom_")) {
            let _ = writeln!(
                excluded,
                "{name}\t{}\tmateria orgánica disuelta: la base le asigna carga nula y no tiene composición",
                e.line
            );
            continue;
        }
        let identity = e.phase.is_none() && e.left == e.right;
        if identity {
            continue;
        }
        // Balance de átomos y de carga con las composiciones declaradas.
        let mut sum = Formula::default();
        let mut charge = 0.0;
        let mut formula_error = None;
        for (side, k) in [(&e.right, 1.0), (&e.left, -1.0)] {
            for (n, s) in side {
                match composition(s, &ligands) {
                    Ok(f) => {
                        charge += f64::from(f.charge) * n * k;
                        for (a, c) in &f.atoms {
                            *sum.atoms.entry(a.clone()).or_insert(0.0) += c * n * k;
                        }
                    }
                    Err(m) => formula_error = Some(m),
                }
            }
        }
        if let Some(m) = formula_error {
            let _ = writeln!(excluded, "{name}\t{}\tfórmula sin interpretar: {m}", e.line);
            continue;
        }
        let bad: Vec<String> = sum
            .atoms
            .iter()
            .filter(|(_, n)| n.abs() > 0.011)
            .map(|(a, n)| format!("{a} {n:+.3}"))
            .collect();
        if !bad.is_empty() || charge.abs() > 1e-3 {
            let _ = writeln!(
                excluded,
                "{name}\t{}\treacción sin ajustar: {} carga {charge:+.3}",
                e.line,
                bad.join(" ")
            );
            continue;
        }
        // Estequiometría respecto a las especies maestras.
        let mut nu: BTreeMap<&str, f64> = BTreeMap::new();
        let mut unknown = None;
        let solid = e.phase.as_ref().map(|_| e.left[0].1.as_str());
        for (side, k) in [(&e.right, 1.0), (&e.left, -1.0)] {
            for (n, s) in side {
                // `Sb(OH)3 = Sb(OH)3`: el sólido y la especie comparten nombre.
                let own = match solid {
                    Some(x) => k < 0.0 && s == x,
                    None => *s == name,
                };
                if own {
                    continue;
                }
                if !is_master.contains(s.as_str()) {
                    unknown = Some(s.clone());
                }
                *nu.entry(s).or_insert(0.0) += n * k;
            }
        }
        let own = if let Some(s) = solid {
            e.left.iter().find(|x| x.1 == s).map_or(1.0, |x| x.0)
        } else {
            all().find(|x| x.1 == name).map_or(1.0, |x| x.0)
        };
        let produced = e.right.iter().any(|x| x.1 == name);
        if unknown.is_some() || own != 1.0 || (solid.is_none() && !produced) {
            return Err(format!(
                "línea {}: {} no está en función de las maestras",
                e.line, e.text
            ));
        }
        // Especie = Σ ν maestra al formarse; fase = Σ ν maestra al disolverse.
        let k = if solid.is_some() { 1.0 } else { -1.0 };
        let stoich: Vec<String> = nu
            .iter()
            .filter(|(_, n)| n.abs() > 1e-12)
            .map(|(s, n)| format!("{s}:{}", n * k))
            .collect();
        let mut log_k = e
            .log_k
            .clone()
            .ok_or(format!("línea {}: falta log_k", e.line))?;
        let mut delta_h = match &e.delta_h {
            // Cero en la base no distingue un valor nulo de un dato ausente.
            None => String::new(),
            Some((x, _)) if *x == 0.0 => String::new(),
            Some((x, u)) if u == "kJ" => x.to_string(),
            Some((x, u)) if u == "kcal" => format!("{:.3}", x * KCAL),
            Some((_, u)) => return Err(format!("línea {}: unidad {u}", e.line)),
        };
        // Orden de la base: fuerza iónica y temperatura.
        let cond: Vec<&str> = e.conditions.split_whitespace().collect();
        let (ionic, temp) = match cond[..] {
            [i, t] => (i, t),
            [] => ("", ""),
            _ => return Err(format!("línea {}: condiciones {:?}", e.line, e.conditions)),
        };
        let mut note = String::new();
        for (n, f) in fixes.iter().enumerate() {
            if f[0] == key {
                used.insert(n);
                let slot = match f[1] {
                    "log_k" => &mut log_k,
                    "delta_h" => &mut delta_h,
                    x => return Err(format!("corrección de un campo desconocido: {x}")),
                };
                if *slot != f[2] {
                    return Err(format!("{}: la base dice {slot}, no {}", f[0], f[2]));
                }
                *slot = f[3].into();
                note = format!("{} {} → {}: {}", f[1], f[2], f[3], f[4]);
            }
        }
        let kind = match &e.phase {
            None if is_master.contains(name.as_str()) => "couple",
            None => "aqueous",
            Some(p) if p.ends_with("(g)") => "gas",
            Some(_) => "solid",
        };
        let clean = |s: &str| {
            if s == "0" {
                String::new()
            } else {
                s.to_owned()
            }
        };
        lines.push(
            [
                kind,
                &name,
                solid.unwrap_or(&name),
                &stoich.join(" "),
                &log_k,
                &delta_h,
                e.analytic.as_deref().unwrap_or(""),
                &clean(&e.id),
                &e.source_k,
                if delta_h.is_empty() { "" } else { &e.source_h },
                ionic,
                temp,
                &e.text,
                &e.line.to_string(),
                &note,
            ]
            .join("\t"),
        );
    }
    if used.len() != fixes.len() {
        return Err("hay correcciones que no corresponden a ninguna entrada".into());
    }
    out.push_str("master\tspecies\n");
    for (e, s) in &masters {
        let _ = writeln!(out, "{e}\t{s}");
    }
    out.push_str("---\nkind\tname\tformula\tstoichiometry\tlog_k\tdelta_h\tanalytic\tid\tsource_k\tsource_h\tionic\tcelsius\treaction\tline\tcorrection\n");
    for l in &lines {
        out.push_str(l);
        out.push('\n');
    }
    Ok(Minteq {
        table: out,
        excluded,
    })
}

/// Especie que define una reacción: la que no es maestra, o la última si todas
/// lo son, como hace PHREEQC con el primer producto.
fn defined<'a>(e: &'a Entry, masters: &BTreeSet<&str>) -> &'a str {
    e.right
        .iter()
        .find(|(_, s)| !masters.contains(s.as_str()))
        .or_else(|| e.right.first())
        .map_or("", |x| x.1.as_str())
}

/// Separa una línea de CSV con comillas.
pub fn csv_line(l: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    for c in l.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(String::new()),
            c => {
                if let Some(o) = out.last_mut() {
                    o.push(c);
                }
            }
        }
    }
    out
}

/// Tablas NBS: una fila por sustancia con algún dato a 298,15 K y 1 bar.
pub fn nbs(csv: &str) -> String {
    let csv = csv.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    // Las cabeceras tienen saltos de línea entre comillas.
    let mut lines: Vec<String> = Vec::new();
    let mut open = false;
    for l in csv.lines() {
        if open {
            if let Some(p) = lines.last_mut() {
                p.push(' ');
                p.push_str(l);
            }
        } else {
            lines.push(l.to_owned());
        }
        if l.matches('"').count() % 2 == 1 {
            open = !open;
        }
    }
    let mut out = String::from(
        "formula\tstate\tname\tdescription\tdelta_h\tdelta_g\tentropy\tcp\terratum\tmismatch\n",
    );
    let mut seen = BTreeSet::new();
    let mut kept: Vec<(String, String, [String; 4])> = Vec::new();
    for l in lines.iter().skip(2) {
        let r = csv_line(l);
        // Las disoluciones de concentración finita no son estados estándar.
        if r.len() < 12 || r[4].is_empty() || !r[1].is_empty() {
            continue;
        }
        let formula = r[0]
            .replace("<sup>", "^")
            .replace("</sup>", "")
            .replace('*', "")
            .trim()
            .to_owned();
        // Solo entran las que el propio programa sabe interpretar.
        if Formula::from_database(&formula).is_err() {
            continue;
        }
        let v = |i: usize| -> String {
            let t = r[i].trim().trim_end_matches('*').trim_end_matches('.');
            t.parse::<f64>().map_or(String::new(), |_| t.to_owned())
        };
        let mut vals = [v(7), v(8), v(10), v(11)];
        // Un cero en la entropía de un sólido, líquido o gas es un hueco.
        if vals[2].parse() == Ok(0.0) && !r[4].starts_with('a') {
            vals[2].clear();
        }
        if vals.iter().all(String::is_empty) {
            continue;
        }
        let erratum = r[5..12].iter().any(|x| x.contains('*'));
        let clean = |s: &str| s.trim().trim_end_matches('*').replace('\t', " ");
        let line = format!(
            "{formula}\t{}\t{}\t{}\t{}\t{}",
            clean(&r[4]),
            clean(&r[2]),
            clean(&r[3]),
            vals.join("\t"),
            if erratum { "1" } else { "" }
        );
        if seen.insert(line.clone()) {
            kept.push((line, formula, vals));
        }
    }
    let num = |s: &String| s.parse::<f64>().ok();
    // Entropía de cada elemento en su estado de referencia, por átomo.
    let mut reference: HashMap<String, f64> = HashMap::new();
    for (_, formula, v) in &kept {
        let Ok(f) = Formula::from_database(formula) else {
            continue;
        };
        if f.charge == 0 && f.atoms.len() == 1 && num(&v[0]) == Some(0.0) && num(&v[1]) == Some(0.0)
        {
            if let (Some((e, n)), Some(x)) = (f.atoms.iter().next(), num(&v[2])) {
                reference.entry(e.clone()).or_insert(x / n);
            }
        }
    }
    for (line, formula, v) in &kept {
        let mismatch = Formula::from_database(formula)
            .ok()
            .and_then(|f| gibbs_mismatch(&f, num(&v[0])?, num(&v[1])?, num(&v[2])?, &reference));
        out.push_str(line);
        out.push('\t');
        if let Some(d) = mismatch {
            // Sin cero negativo.
            let _ = write!(out, "{:.1}", (d * 10.0).round() / 10.0 + 0.0);
        }
        out.push('\n');
    }
    out
}

/// ΔfG° − (ΔfH° − T·ΔfS°): fuera del redondeo delata una cifra mal digitalizada.
fn gibbs_mismatch(
    f: &Formula,
    h: f64,
    g: f64,
    s: f64,
    reference: &HashMap<String, f64>,
) -> Option<f64> {
    let mut elements = 0.0;
    for (e, n) in &f.atoms {
        elements += n * reference.get(e)?;
    }
    // Convenio de los iones: el protón y el electrón se llevan ½ H2.
    let ion = f64::from(f.charge) * reference.get("H")?;
    Some(g - (h - 298.15 * (s - elements + ion) / 1000.0))
}

/// Extrae la tabla de pesos atómicos de la página de CIAAW.
pub fn ciaaw(html: &str) -> Result<String, String> {
    let strip = |s: &str| {
        let mut o = String::new();
        let mut tag = false;
        for c in s.chars() {
            match c {
                '<' => tag = true,
                '>' => tag = false,
                c if !tag => o.push(c),
                _ => {}
            }
        }
        o.replace("&nbsp;", " ")
            .replace("&plusmn;", "±")
            .replace("&mdash;", "")
            .trim()
            .to_owned()
    };
    let mut out = String::from("z\tsymbol\telement\tweight\tuncertainty\tnotes\n");
    let mut n = 0;
    for row in html.split("<tr><td>").skip(1) {
        let row = row.split("</tr>").next().unwrap_or("");
        let c: Vec<String> = row.split("<td>").map(|c| strip(&format!("{c} "))).collect();
        if c.len() < 5 {
            return Err(format!("fila de pesos atómicos sin interpretar: {row}"));
        }
        let (w, u) = c[3].split_once('±').unwrap_or((&c[3], ""));
        let (w, u) = (w.trim(), u.trim());
        if !w.is_empty() && w.parse::<f64>().is_err() {
            return Err(format!("peso atómico sin interpretar: {w}"));
        }
        let _ = writeln!(out, "{}\t{}\t{}\t{w}\t{u}\t{}", c[0], c[1], c[2], c[4]);
        n += 1;
    }
    if n != 118 {
        return Err(format!("se esperaban 118 elementos y hay {n}"));
    }
    Ok(out)
}
