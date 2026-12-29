//! Fórmulas químicas: elementos, grupos, hidratos y carga.

use crate::Msg;
use std::collections::BTreeMap;

/// Símbolos por número atómico, a partir del hidrógeno.
pub const SYMBOLS: [&str; 118] = [
    "H", "He", "Li", "Be", "B", "C", "N", "O", "F", "Ne", "Na", "Mg", "Al", "Si", "P", "S", "Cl",
    "Ar", "K", "Ca", "Sc", "Ti", "V", "Cr", "Mn", "Fe", "Co", "Ni", "Cu", "Zn", "Ga", "Ge", "As",
    "Se", "Br", "Kr", "Rb", "Sr", "Y", "Zr", "Nb", "Mo", "Tc", "Ru", "Rh", "Pd", "Ag", "Cd", "In",
    "Sn", "Sb", "Te", "I", "Xe", "Cs", "Ba", "La", "Ce", "Pr", "Nd", "Pm", "Sm", "Eu", "Gd", "Tb",
    "Dy", "Ho", "Er", "Tm", "Yb", "Lu", "Hf", "Ta", "W", "Re", "Os", "Ir", "Pt", "Au", "Hg", "Tl",
    "Pb", "Bi", "Po", "At", "Rn", "Fr", "Ra", "Ac", "Th", "Pa", "U", "Np", "Pu", "Am", "Cm", "Bk",
    "Cf", "Es", "Fm", "Md", "No", "Lr", "Rf", "Db", "Sg", "Bh", "Hs", "Mt", "Ds", "Rg", "Cn", "Nh",
    "Fl", "Mc", "Lv", "Ts", "Og",
];

/// Composición y carga de una especie.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Formula {
    /// Átomos de cada elemento, en orden alfabético.
    pub atoms: BTreeMap<String, f64>,
    pub charge: i32,
}

/// Pesos atómicos por símbolo.
pub trait Weights {
    fn weight(&self, symbol: &str) -> Option<f64>;
}

impl<F: Fn(&str) -> Option<f64>> Weights for F {
    fn weight(&self, symbol: &str) -> Option<f64> {
        self(symbol)
    }
}

impl Formula {
    pub fn parse(text: &str) -> Result<Formula, Msg> {
        let (body, charge) = split_charge(text)?;
        if body.is_empty() && charge != 0 {
            return Ok(Formula::electron(charge));
        }
        if body == "e" {
            return Ok(Formula::electron(-1));
        }
        let mut atoms = BTreeMap::new();
        for part in parts(&body) {
            let (k, rest) = leading_number(&part);
            let mut p = Parser {
                s: rest.chars().collect(),
                at: 0,
            };
            let group = p.group(None)?;
            for (e, n) in group {
                *atoms.entry(e).or_insert(0.0) += n * k.unwrap_or(1.0);
            }
        }
        if atoms.is_empty() {
            return Err(Msg::new(
                "formula",
                "Escribe una fórmula.",
                "Type a formula.",
            ));
        }
        Ok(Formula { atoms, charge })
    }

    fn electron(charge: i32) -> Formula {
        Formula {
            atoms: BTreeMap::new(),
            charge,
        }
    }

    pub fn count(&self, symbol: &str) -> f64 {
        self.atoms.get(symbol).copied().unwrap_or(0.0)
    }

    /// Suma `k` veces otra fórmula.
    pub fn add(&mut self, other: &Formula, k: f64) {
        for (e, n) in &other.atoms {
            let x = self.atoms.entry(e.clone()).or_insert(0.0);
            *x += n * k;
        }
        self.atoms.retain(|_, n| n.abs() > 1e-9);
        self.charge += (f64::from(other.charge) * k).round() as i32;
    }

    /// Masa molar en g/mol. La de los electrones ganados o perdidos se desprecia.
    pub fn mass(&self, w: &dyn Weights) -> Result<f64, Msg> {
        let mut m = 0.0;
        for (e, n) in &self.atoms {
            let a = w.weight(e).ok_or_else(|| {
                Msg::new(
                    "no_weight",
                    format!("{e} no tiene peso atómico estándar: no hay isótopos estables."),
                    format!("{e} has no standard atomic weight: it has no stable isotopes."),
                )
            })?;
            m += a * n;
        }
        Ok(m)
    }

    /// Fracción en masa de cada elemento.
    pub fn mass_fractions(&self, w: &dyn Weights) -> Result<Vec<(String, f64)>, Msg> {
        let total = self.mass(w)?;
        Ok(self
            .atoms
            .iter()
            .map(|(e, n)| (e.clone(), n * w.weight(e).unwrap_or(0.0) / total))
            .collect())
    }
}

/// Trozos de una fórmula con hidrato. `CuSO4.5H2O` es un hidrato, y en
/// `Mg2Si3O7.5OH`, `Cl.3` o `·2.67H2O` el punto es decimal.
fn parts(body: &str) -> Vec<String> {
    let c: Vec<char> = body.chars().collect();
    let mut out = vec![String::new()];
    for i in 0..c.len() {
        let strong = matches!(c[i], '·' | '•' | '*' | ':' | '⋅');
        let digits = c[i + 1..].iter().take_while(|x| x.is_ascii_digit()).count();
        let rest: String = c[i + 1 + digits..].iter().take(3).collect();
        let last = out.last().map(String::as_str).unwrap_or("");
        let count = out.len() > 1 && !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit());
        let decimal = digits > 0 && (count || !matches!(rest.as_str(), "H2O" | "NH3" | "D2O"));
        if strong || (c[i] == '.' && !decimal) {
            out.push(String::new());
        } else if let Some(o) = out.last_mut() {
            o.push(c[i]);
        }
    }
    out.retain(|p| !p.is_empty());
    out
}

fn leading_number(s: &str) -> (Option<f64>, &str) {
    let end = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    (s[..end].parse().ok(), &s[end..])
}

struct Parser {
    s: Vec<char>,
    at: usize,
}

impl Parser {
    fn number(&mut self) -> f64 {
        let from = self.at;
        while self
            .s
            .get(self.at)
            .is_some_and(|c| c.is_ascii_digit() || *c == '.')
        {
            self.at += 1;
        }
        let t: String = self.s[from..self.at].iter().collect();
        if t.is_empty() {
            1.0
        } else {
            t.parse().unwrap_or(f64::NAN)
        }
    }

    fn group(&mut self, close: Option<char>) -> Result<BTreeMap<String, f64>, Msg> {
        let mut out = BTreeMap::new();
        loop {
            let Some(&c) = self.s.get(self.at) else {
                return if close.is_none() {
                    Ok(out)
                } else {
                    Err(Msg::new(
                        "formula",
                        "Falta cerrar un paréntesis.",
                        "A bracket is not closed.",
                    ))
                };
            };
            if Some(c) == close {
                self.at += 1;
                return Ok(out);
            }
            let inner = match c {
                '(' | '[' | '{' => {
                    self.at += 1;
                    self.group(Some(match c {
                        '(' => ')',
                        '[' => ']',
                        _ => '}',
                    }))?
                }
                'A'..='Z' => {
                    let two: String = self.s[self.at..].iter().take(2).collect();
                    let one = c.to_string();
                    let e = if two.len() == 2 && SYMBOLS.contains(&two.as_str()) {
                        two
                    } else if SYMBOLS.contains(&one.as_str()) || c == 'D' {
                        one
                    } else {
                        return Err(unknown(&two));
                    };
                    self.at += e.len();
                    // Una minúscula suelta es un símbolo mal escrito.
                    if let Some(x) = self.s.get(self.at).filter(|x| x.is_ascii_lowercase()) {
                        return Err(unknown(&format!("{e}{x}")));
                    }
                    BTreeMap::from([(e, 1.0)])
                }
                _ => {
                    return Err(Msg::new(
                        "formula",
                        format!("No se entiende «{c}» en la fórmula."),
                        format!("Unexpected \"{c}\" in the formula."),
                    ))
                }
            };
            let n = self.number();
            if !(n.is_finite() && n > 0.0) {
                return Err(Msg::new(
                    "formula",
                    "Un subíndice no es válido.",
                    "A subscript is not valid.",
                ));
            }
            for (e, k) in inner {
                *out.entry(e).or_insert(0.0) += k * n;
            }
        }
    }
}

fn unknown(s: &str) -> Msg {
    Msg::new(
        "element",
        format!("«{s}» no es un elemento. Las mayúsculas importan: Co es cobalto y CO, monóxido de carbono."),
        format!("\"{s}\" is not an element. Case matters: Co is cobalt and CO is carbon monoxide."),
    )
}

fn plain(c: char) -> char {
    match c {
        '⁺' => '+',
        '⁻' | '\u{2212}' | '–' => '-',
        '⁰' | '₀' => '0',
        '¹' | '₁' => '1',
        '²' | '₂' => '2',
        '³' | '₃' => '3',
        '⁴' | '₄' => '4',
        '⁵' | '₅' => '5',
        '⁶' | '₆' => '6',
        '⁷' | '₇' => '7',
        '⁸' | '₈' => '8',
        '⁹' | '₉' => '9',
        c => c,
    }
}

fn is_super(c: char) -> bool {
    "⁺⁻⁰¹²³⁴⁵⁶⁷⁸⁹".contains(c)
}

/// Separa la carga del resto. Admite `SO4-2`, `SO4^2-`, `SO42-`, `Fe3+` y `SO₄²⁻`.
fn split_charge(text: &str) -> Result<(String, i32), Msg> {
    let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    // Las notas de estado no forman parte de la composición.
    let t = ["(aq)", "(s)", "(l)", "(g)", "(ac)"]
        .iter()
        .fold(t, |t, s| t.strip_suffix(s).map(str::to_owned).unwrap_or(t));
    let bad = || {
        Msg::new(
            "charge",
            "La carga no se entiende. Escríbela como SO4-2 o SO4^2-.",
            "Cannot read the charge. Write it as SO4-2 or SO4^2-.",
        )
    };
    let read = |s: &str| -> Result<i32, Msg> {
        let s: String = s
            .chars()
            .map(plain)
            .filter(|c| *c != '{' && *c != '}')
            .collect();
        let signs = s.matches(['+', '-']).count();
        let digits: String = s.chars().filter(char::is_ascii_digit).collect();
        let sign = if s.contains('-') { -1 } else { 1 };
        match (signs, digits.as_str()) {
            (0, _) => Err(bad()),
            (n, "") => Ok(sign * n as i32),
            (1, d) => d.parse::<i32>().map(|d| sign * d).map_err(|_| bad()),
            _ => Err(bad()),
        }
    };
    if let Some((a, b)) = t.split_once('^') {
        return Ok((a.chars().map(plain).collect(), read(b)?));
    }
    if let Some(i) = t.find(is_super) {
        return Ok((t[..i].chars().map(plain).collect(), read(&t[i..])?));
    }
    let t: String = t.chars().map(plain).collect();
    let Some(i) = t.find(['+', '-']) else {
        return Ok((t, 0));
    };
    let (body, tail) = t.split_at(i);
    if tail.len() > 1 || body == "e" {
        return Ok((body.to_owned(), read(tail)?));
    }
    // `X..n±`: las cifras pueden ser un subíndice o la carga.
    let letters = body.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &body[letters.len()..];
    let single = SYMBOLS.contains(&letters);
    let nonmetal = matches!(letters, "I" | "N" | "Br" | "Cl");
    let as_charge = match digits.len() {
        0 => 0,
        // Un catión de un solo elemento, o S2-, lleva la carga; I3- y N3- no.
        1 if single && (tail == "+" || !nonmetal) => 1,
        1 => 0,
        _ => 1,
    };
    let cut = body.len() - as_charge;
    Ok((
        body[..cut].to_owned(),
        read(&format!("{}{tail}", &body[cut..]))?,
    ))
}

fn sub(c: char) -> char {
    match c {
        '0'..='9' => char::from_u32('₀' as u32 + (c as u32 - '0' as u32)).unwrap_or(c),
        c => c,
    }
}

fn sup(c: char) -> char {
    match c {
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '0' | '4'..='9' => char::from_u32('⁰' as u32 + (c as u32 - '0' as u32)).unwrap_or(c),
        '+' => '⁺',
        '-' => '⁻',
        c => c,
    }
}

/// Carga en superíndice: `²⁻`, `⁺`.
pub fn charge_text(z: i32) -> String {
    if z == 0 {
        return String::new();
    }
    let s = if z > 0 { '⁺' } else { '⁻' };
    let mut t: String = if z.abs() == 1 {
        String::new()
    } else {
        z.abs().to_string().chars().map(sup).collect()
    };
    t.push(s);
    t
}

/// Fórmula con subíndices y superíndices tipográficos.
pub fn pretty(text: &str) -> String {
    let (body, z) = match split_charge(text) {
        Ok(x) => x,
        Err(_) => return text.to_owned(),
    };
    if body == "e" || (body.is_empty() && z != 0) {
        return "e⁻".into();
    }
    let mut out = String::new();
    let mut prev = ' ';
    for c in body.chars() {
        // Tras un punto las cifras son el número de moléculas de agua.
        let index = c.is_ascii_digit()
            && (prev.is_ascii_alphabetic() || matches!(prev, ')' | ']' | '}') || is_sub(prev));
        let d = match c {
            ':' | '*' => '·',
            c if index => sub(c),
            c => c,
        };
        out.push(d);
        prev = d;
    }
    out + &charge_text(z)
}

fn is_sub(c: char) -> bool {
    ('₀'..='₉').contains(&c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(s: &str) -> Formula {
        Formula::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    fn atoms(s: &str) -> Vec<(String, f64)> {
        f(s).atoms.into_iter().collect()
    }

    #[test]
    fn reads_groups_hydrates_and_charges() {
        assert_eq!(f("CuSO4·5H2O").count("O"), 9.0);
        assert_eq!(f("CuSO4.5H2O"), f("CuSO4:5H2O"));
        assert_eq!(f("CuSO4*5 H2O").count("H"), 10.0);
        assert_eq!(f("Ca3(PO4)2").count("O"), 8.0);
        assert_eq!(f("[Co(NH3)6]Cl3").count("H"), 18.0);
        assert_eq!(f("Mg2Si3O7.5OH:3H2O").count("O"), 11.5);
        assert_eq!(f("CdSO4:2.67H2O").count("H"), 5.34);
        assert!((f("Fe(OH)2.7Cl.3").count("Cl") - 0.3).abs() < 1e-12);
        for s in ["SO4-2", "SO4^2-", "SO42-", "SO₄²⁻", "SO4--", "SO4^-2"] {
            assert_eq!((f(s).charge, f(s).count("O")), (-2, 4.0), "{s}");
        }
        assert_eq!((f("Fe3+").charge, f("Fe3+").count("Fe")), (3, 1.0));
        assert_eq!((f("Fe+3").charge, f("Fe+3").count("Fe")), (3, 1.0));
        assert_eq!((f("NH4+").charge, f("NH4+").count("H")), (1, 4.0));
        assert_eq!((f("I3-").charge, f("I3-").count("I")), (-1, 3.0));
        assert_eq!((f("S2-").charge, f("S2-").count("S")), (-2, 1.0));
        assert_eq!((f("Hg2+2").charge, f("Hg2+2").count("Hg")), (2, 2.0));
        assert_eq!((f("e-").charge, f("e-").atoms.len()), (-1, 0));
        assert_eq!(atoms("H2O(l)"), atoms("H2O"));
        assert_eq!((f("PO43-").charge, f("PO43-").count("O")), (-3, 4.0));
    }

    #[test]
    fn rejects_what_is_not_a_formula() {
        for s in ["", "Xx2", "Cu(SO4", "CuSO4)", "cu", "Na%", "CO-2-3", "H0"] {
            assert!(Formula::parse(s).is_err(), "{s}");
        }
    }

    #[test]
    fn typographic_form() {
        for (a, b) in [
            ("CuSO4:5H2O", "CuSO₄·5H₂O"),
            ("Cu(NH3)4+2", "Cu(NH₃)₄²⁺"),
            ("SO4-2", "SO₄²⁻"),
            ("H+", "H⁺"),
            ("e-", "e⁻"),
            ("C12H22O11", "C₁₂H₂₂O₁₁"),
            ("H4SiO4", "H₄SiO₄"),
            ("Fe3+", "Fe³⁺"),
        ] {
            assert_eq!(pretty(a), b);
            assert_eq!(f(a), f(b));
        }
    }
}
