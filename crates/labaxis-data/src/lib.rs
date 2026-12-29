//! Constantes de equilibrio, pesos atómicos y datos termodinámicos, con su
//! procedencia. Las tablas se generan con `labaxis-convert` a partir de los
//! ficheros originales de `data/`; aquí no hay ningún valor escrito a mano.

pub mod convert;

use labaxis_chem::{formula, pretty, Formula, Lang};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    sync::OnceLock,
};

const MINTEQ: &str = include_str!("../compiled/minteq.tsv");
const NBS: &str = include_str!("../compiled/nbs.tsv");
const MANIFEST: &str = include_str!("../compiled/manifest.tsv");
const EXCLUDED: &str = include_str!("../compiled/excluidas.tsv");
const WEIGHTS: &str = include_str!("../../../data/ciaaw/abridged-atomic-weights-2024.tsv");
const LIGANDS: &str = include_str!("../../../data/nombres/ligandos.tsv");
const NAMES: &str = include_str!("../../../data/nombres/especies.tsv");
const REAGENTS: &str = include_str!("../../../data/nombres/reactivos.tsv");
const SOURCES: &str = include_str!("../../../data/minteq/fuentes.tsv");
const INDICATORS: &str = include_str!("../../../data/indicadores/indicadores.tsv");
/// Aviso de derechos de USGS, tal como se distribuye.
pub const USGS_NOTICE: &str = include_str!("../../../data/minteq/Phreeqc_UserRightsNotice.txt");

/// Temperatura de referencia de la base, en °C.
pub const REFERENCE_C: f64 = 25.0;
pub const BASE_NAME: &str = "MINTEQ v4";
pub const BASE_VERSION: &str =
    "minteq.v4.dat, usgs-coupled/phreeqc3 ad051df9e511c5d3636386b4cf19fa0f8dd1903d";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Reacción que une dos estados de oxidación de un elemento.
    Couple,
    Aqueous,
    Gas,
    Solid,
}

/// Revisión que ha tenido una constante.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Review {
    /// Copiada de la base, sin contrastar con la publicación original.
    Unreviewed,
    /// Corregida, con cita.
    Corrected,
    /// Aportada por el usuario.
    User,
}

/// Una constante con su ficha completa.
#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    pub kind: Kind,
    pub name: String,
    pub formula: String,
    /// Coeficientes de las especies maestras. En las especies es su composición;
    /// en fases y gases, lo que liberan al disolverse.
    pub stoichiometry: Vec<(String, f64)>,
    /// A 25 °C y fuerza iónica cero.
    pub log_k: f64,
    /// En kJ/mol; `None` si no consta.
    pub delta_h: Option<f64>,
    /// Coeficientes de log K = a + bT + c/T + d·log T + e/T².
    pub analytic: Option<[f64; 5]>,
    pub id: String,
    pub source_k: String,
    pub source_h: String,
    /// Fuerza iónica y temperatura de la medida original.
    pub ionic: Option<f64>,
    pub celsius: Option<f64>,
    /// Reacción tal como la escribe la base.
    pub text: String,
    pub line: usize,
    pub correction: String,
}

/// Especie maestra: componente con el que se escriben los balances.
#[derive(Clone, Debug, PartialEq)]
pub struct Master {
    pub species: String,
    /// Elemento, o nombre del ligando.
    pub element: String,
    /// Estados de oxidación que representa, como `Fe(2)`.
    pub state: String,
    pub charge: i32,
}

pub struct Base {
    pub masters: Vec<Master>,
    pub reactions: Vec<Reaction>,
    pub ligands: BTreeMap<String, convert::Ligand>,
    index: HashMap<String, usize>,
    names: HashMap<&'static str, (&'static str, &'static str, &'static str)>,
    sources: HashMap<&'static str, &'static str>,
}

pub fn base() -> &'static Base {
    static B: OnceLock<Base> = OnceLock::new();
    B.get_or_init(Base::load)
}

fn number(s: &str) -> Option<f64> {
    s.parse().ok()
}

impl Base {
    fn load() -> Base {
        let ligands = convert::ligands(LIGANDS);
        let (head, body) = MINTEQ.split_once("---\n").unwrap_or(("", MINTEQ));
        let mut masters: Vec<Master> = Vec::new();
        for r in convert::rows(head) {
            let (element, state) = match r[0].split_once('(') {
                Some((e, _)) => (e, r[0]),
                None => (r[0], ""),
            };
            if let Some(m) = masters.iter_mut().find(|m| m.species == r[1]) {
                // La primaria aparece dos veces: se conserva la valencia.
                if m.state.is_empty() {
                    m.state = state.into();
                }
                continue;
            }
            masters.push(Master {
                species: r[1].into(),
                element: element.into(),
                state: state.into(),
                charge: charge(r[1]),
            });
        }
        let reactions: Vec<Reaction> = convert::rows(body)
            .map(|r| Reaction {
                kind: match r[0] {
                    "couple" => Kind::Couple,
                    "gas" => Kind::Gas,
                    "solid" => Kind::Solid,
                    _ => Kind::Aqueous,
                },
                name: r[1].into(),
                formula: r[2].into(),
                stoichiometry: r[3]
                    .split(' ')
                    .filter_map(|t| {
                        let (s, n) = t.rsplit_once(':')?;
                        Some((s.to_owned(), number(n)?))
                    })
                    .collect(),
                log_k: number(r[4]).unwrap_or(f64::NAN),
                delta_h: number(r[5]),
                analytic: {
                    let v: Vec<f64> = r[6].split(' ').filter_map(number).collect();
                    v.try_into().ok()
                },
                id: r[7].into(),
                source_k: r[8].into(),
                source_h: r[9].into(),
                ionic: number(r[10]),
                celsius: number(r[11]),
                text: r[12].into(),
                line: r[13].parse().unwrap_or(0),
                correction: r.get(14).copied().unwrap_or("").into(),
            })
            .collect();
        let index = reactions
            .iter()
            .enumerate()
            .map(|(i, r)| (key(r.kind, &r.name), i))
            .collect();
        let names = convert::rows(NAMES)
            .map(|r| (r[0], (r[1], r[2], r.get(3).copied().unwrap_or(""))))
            .collect();
        Base {
            masters,
            reactions,
            ligands,
            index,
            names,
            sources: convert::rows(SOURCES).map(|r| (r[0], r[1])).collect(),
        }
    }

    pub fn master(&self, species: &str) -> Option<&Master> {
        self.masters.iter().find(|m| m.species == species)
    }

    /// Reacción de una especie disuelta o de un par redox.
    pub fn species(&self, name: &str) -> Option<&Reaction> {
        self.index.get(name).map(|i| &self.reactions[*i])
    }

    /// Nombre con que la base llama a una especie escrita de otra forma:
    /// `CH3COO-` es `Acetate-` y `Fe3+`, `Fe+3`.
    pub fn alias(&self, name: &str) -> Option<&'static str> {
        static SHOWN: OnceLock<HashMap<String, String>> = OnceLock::new();
        let map = SHOWN.get_or_init(|| {
            let b = base();
            let masters = b.masters.iter().map(|m| &m.species);
            let rest = b.reactions.iter().filter(|r| r.kind == Kind::Aqueous);
            let mut m = HashMap::new();
            for n in masters.chain(rest.map(|r| &r.name)) {
                m.entry(b.display(n)).or_insert_with(|| n.clone());
            }
            m
        });
        map.get(&pretty(name.trim())).map(String::as_str)
    }

    /// Sólido o gas.
    pub fn phase(&self, name: &str) -> Option<&Reaction> {
        self.index
            .get(&format!("phase {name}"))
            .map(|i| &self.reactions[*i])
    }

    pub fn composition(&self, name: &str) -> Option<Formula> {
        convert::composition(name, &self.ligands).ok()
    }

    /// Fórmula tipográfica: `Acetate-` es CH₃COO⁻.
    pub fn display(&self, name: &str) -> String {
        if let Some((_, _, f)) = self.names.get(name).filter(|n| !n.2.is_empty()) {
            return pretty(f);
        }
        let mut t = name.to_owned();
        let mut keys: Vec<&String> = self
            .ligands
            .keys()
            .filter(|k| name.contains(k.as_str()))
            .collect();
        keys.sort_by_key(|k| std::cmp::Reverse(k.len()));
        for k in keys {
            let l = &self.ligands[k].label;
            t = t.replace(&format!("({k})"), &format!("({l})"));
            t = t.replace(k.as_str(), l);
        }
        pretty(&t)
    }

    /// Nombre de la sustancia, o cadena vacía si no tiene.
    pub fn name(&self, species: &str, l: Lang) -> &str {
        if let Some((es, en, _)) = self.names.get(species) {
            return l.t(es, en);
        }
        let bare = species.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-' || c == '+');
        let row = convert::rows(LIGANDS).find(|r| r[0] == bare);
        row.map_or("", |r| l.t(r[3], r[4]))
    }

    /// Referencia de un código de fuente.
    pub fn source(&self, code: &str) -> String {
        if code.is_empty() {
            return "base MINTEQ v4".into();
        }
        let head = code.split(' ').next().unwrap_or(code);
        match self.sources.get(head) {
            Some(t) => format!("{code}: {t}"),
            None => code.to_owned(),
        }
    }

    /// Busca especies, sólidos y gases por fórmula, nombre o composición.
    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let q = fold(query);
        let plain = |s: &str| fold(&s.chars().map(unscript).collect::<String>());
        let mut out: Vec<(u8, usize, Hit)> = Vec::new();
        let masters = self.masters.iter().map(|m| (m.species.as_str(), "master"));
        let rest = self.reactions.iter().filter(|r| r.kind != Kind::Couple);
        let rest = rest.map(|r| {
            let k = match r.kind {
                Kind::Gas => "gas",
                Kind::Solid => "solid",
                _ => "species",
            };
            (r.name.as_str(), k)
        });
        for (n, kind) in masters.chain(rest) {
            if n == "e-" {
                continue;
            }
            let shown = self.display(n);
            let fields = [
                fold(n),
                plain(&shown),
                fold(self.name(n, Lang::Es)),
                fold(self.name(n, Lang::En)),
                self.phase(n)
                    .filter(|_| kind != "species" && kind != "master")
                    .map_or(String::new(), |r| fold(&r.formula)),
            ];
            let bare = |s: &str| s.trim_end_matches(|c: char| "+-0123456789".contains(c)) == q;
            let rank = if q.is_empty() || fields.contains(&q) {
                0
            } else if fields[..2].iter().any(|f| bare(f)) {
                1
            } else if fields.iter().any(|f| f.starts_with(&q)) {
                2
            } else if fields.iter().any(|f| f.contains(&q)) {
                3
            } else {
                continue;
            };
            out.push((
                rank,
                n.len(),
                Hit {
                    name: n.into(),
                    kind,
                    display: shown,
                },
            ));
        }
        out.sort_by_key(|x| (x.0, x.2.kind != "master", x.1));
        out.into_iter().take(limit).map(|x| x.2).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hit {
    pub name: String,
    pub kind: &'static str,
    pub display: String,
}

fn unscript(c: char) -> char {
    match c {
        '₀'..='₉' => char::from_u32(c as u32 - '₀' as u32 + '0' as u32).unwrap_or(c),
        '⁺' => '+',
        '⁻' => '-',
        '¹' => '1',
        '²' => '2',
        '³' => '3',
        '⁴'..='⁹' => char::from_u32(c as u32 - '⁴' as u32 + '4' as u32).unwrap_or(c),
        '·' => ':',
        c => c,
    }
}

/// Minúsculas y sin tildes, para buscar.
pub fn fold(s: &str) -> String {
    s.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

fn key(kind: Kind, name: &str) -> String {
    match kind {
        Kind::Gas | Kind::Solid => format!("phase {name}"),
        _ => name.to_owned(),
    }
}

/// Carga escrita al final de un nombre, aunque no sea una fórmula.
pub fn charge(name: &str) -> i32 {
    let digits = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let n = name[digits.len()..].parse::<i32>().unwrap_or(1);
    if digits.ends_with('+') {
        n
    } else if digits.ends_with('-') {
        -n
    } else {
        0
    }
}

/// Reactivo comercial: composición en especies maestras, sin H+ ni agua.
#[derive(Clone, Debug, PartialEq)]
pub struct Reagent {
    pub formula: &'static str,
    pub es: &'static str,
    pub en: &'static str,
    pub components: Vec<(&'static str, f64)>,
}

/// Indicador visual, solo orientativo: no interviene en los cálculos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Indicator {
    pub es: &'static str,
    pub en: &'static str,
    /// Sigue el potencial, en V, en vez del pH.
    pub redox: bool,
    /// Intervalo de viraje; en los redox, los dos extremos son E°.
    pub range: [f64; 2],
    /// Condiciones de medida; vacío si la fuente no las da.
    pub conditions: &'static str,
    /// Color de la forma ácida o reducida, en español e inglés.
    pub acid: [&'static str; 2],
    /// Color de la forma básica u oxidada.
    pub base: [&'static str; 2],
}

pub fn indicators() -> &'static [Indicator] {
    static I: OnceLock<Vec<Indicator>> = OnceLock::new();
    I.get_or_init(|| {
        convert::rows(INDICATORS)
            .map(|r| Indicator {
                redox: r[0] == "redox",
                es: r[1],
                en: r[2],
                range: [
                    r[3].parse().unwrap_or(f64::NAN),
                    r[4].parse().unwrap_or(f64::NAN),
                ],
                conditions: r[5],
                acid: [r[6], r[7]],
                base: [r[8], r[9]],
            })
            .collect()
    })
}

/// Palabras de enlace de las citas y motivos, que la base guarda en español.
const PHRASES: &[(&str, &str)] = &[
    (
        "El manual de MINTEQA2 v4 usa este código pero no da su referencia completa",
        "The manual of MINTEQA2 v4 uses this code but does not give its full reference",
    ),
    (
        "el paréntesis es la referencia del artículo dentro de esa base",
        "the text in brackets is the reference of the paper within that database",
    ),
    (
        "materia orgánica disuelta: la base le asigna carga nula y no tiene composición",
        "dissolved organic matter: the database gives it no charge and no composition",
    ),
    (
        "definición repetida: vale la última",
        "repeated definition: the last one is used",
    ),
    ("reacción sin ajustar:", "unbalanced reaction:"),
    (" carga ", " charge "),
    ("Base de MINTEQA2", "Database of MINTEQA2"),
    ("base MINTEQ v4", DATABASE),
    ("Nueva York", "New York"),
    ("versión", "version"),
    (", en Chemical", ", in Chemical"),
    (" para ", " for "),
    (" y ", " and "),
    (
        "Ajuste a los datos experimentales",
        "Fit to the experimental data",
    ),
    ("log K tabulado", "tabulated log K"),
];

/// Lo que consta en las entradas sin código de fuente.
const DATABASE: &str = "MINTEQ v4 database (no source recorded for this entry)";

/// Cita, motivo o corrección en el idioma pedido.
pub fn cite(s: &str, l: Lang) -> String {
    match l {
        Lang::Es => s.to_owned(),
        Lang::En => PHRASES
            .iter()
            .fold(s.to_owned(), |t, (a, b)| t.replace(a, b)),
    }
}

/// Indicador por su nombre en español o en inglés.
pub fn indicator(name: &str) -> Option<&'static Indicator> {
    let n = fold(name);
    let mut all = indicators().iter();
    all.find(|i| fold(i.es) == n || fold(i.en) == n)
}

pub fn reagents() -> &'static [Reagent] {
    static R: OnceLock<Vec<Reagent>> = OnceLock::new();
    R.get_or_init(|| {
        convert::rows(REAGENTS)
            .map(|r| Reagent {
                formula: r[0],
                es: r[1],
                en: r[2],
                components: r[3]
                    .split(' ')
                    .map(|c| {
                        let s = c.trim_start_matches(|x: char| x.is_ascii_digit());
                        (s, number(&c[..c.len() - s.len()]).unwrap_or(1.0))
                    })
                    .collect(),
            })
            .collect()
    })
}

/// Partes de una fórmula con puntos, como `FeSO4·7H2O`, con su coeficiente.
pub fn salt_parts(formula: &str) -> Vec<(f64, &str)> {
    let mut parts = formula.split(['·', ':', '*']).map(str::trim);
    let mut out = vec![(1.0, parts.next().unwrap_or_default())];
    out.extend(parts.map(|p| {
        let bare = p.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        let n = &p[..p.len() - bare.len()];
        (n.parse().unwrap_or(1.0), bare)
    }));
    out
}

/// Reactivo de la tabla, con su agua de cristalización o sin ella. Una sal doble
/// no está en la tabla: hay que mirar cada parte.
pub fn reagent(formula: &str) -> Option<&'static Reagent> {
    let formula = formula.trim();
    let parts = salt_parts(formula);
    let hydrate = parts[1..].iter().all(|p| p.1 == "H2O");
    // `hcl` vale por HCl, pero `COCl2` es fosgeno y no cloruro de cobalto.
    let loose = Formula::parse(formula).is_err();
    reagents().iter().find(|r| {
        r.formula == formula
            || hydrate && r.formula == parts[0].1
            || loose && r.formula.eq_ignore_ascii_case(formula)
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub z: usize,
    pub symbol: &'static str,
    pub name: &'static str,
    /// `None` si no tiene peso atómico estándar.
    pub weight: Option<f64>,
    pub uncertainty: Option<f64>,
}

pub fn elements() -> &'static [Element] {
    static E: OnceLock<Vec<Element>> = OnceLock::new();
    E.get_or_init(|| {
        convert::rows(WEIGHTS)
            .map(|r| Element {
                z: r[0].parse().unwrap_or(0),
                symbol: r[1],
                name: r[2],
                weight: number(r[3]),
                uncertainty: number(r[4]),
            })
            .collect()
    })
}

pub fn weight(symbol: &str) -> Option<f64> {
    elements().iter().find(|e| e.symbol == symbol)?.weight
}

/// Sustancia de las tablas NBS a 298,15 K y 1 bar.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Substance {
    pub formula: &'static str,
    pub state: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// kJ/mol
    pub delta_h: Option<f64>,
    /// kJ/mol
    pub delta_g: Option<f64>,
    /// J/(mol K)
    pub entropy: Option<f64>,
    /// J/(mol K)
    pub cp: Option<f64>,
    /// Algún valor procede de la errata publicada por NIST.
    pub erratum: bool,
    /// Diferencia entre ΔfG° y ΔfH° − T·ΔfS°, en kJ/mol; `None` si faltan datos
    /// para contrastarla.
    pub mismatch: Option<f64>,
}

impl Substance {
    /// La diferencia supera el redondeo: alguna cifra de la tabla está mal.
    pub fn suspicious(&self) -> bool {
        self.mismatch.is_some_and(|d| d.abs() > 2.0)
    }
}

pub fn substances() -> &'static [Substance] {
    static S: OnceLock<Vec<Substance>> = OnceLock::new();
    S.get_or_init(|| {
        convert::rows(NBS)
            .map(|r| Substance {
                formula: r[0],
                state: r[1],
                name: r[2],
                description: r[3],
                delta_h: number(r[4]),
                delta_g: number(r[5]),
                entropy: number(r[6]),
                cp: number(r[7]),
                erratum: r[8] == "1",
                mismatch: number(r[9]),
            })
            .collect()
    })
}

/// Sustancias con una composición y carga dadas; `state` filtra por estado.
pub fn substances_of(name: &str, state: Option<&str>) -> Vec<&'static Substance> {
    let Ok(f) = Formula::from_database(name) else {
        return Vec::new();
    };
    static INDEX: OnceLock<HashMap<String, Vec<usize>>> = OnceLock::new();
    let hash = |f: &Formula| {
        let mut s = f.charge.to_string();
        for (e, n) in &f.atoms {
            s += &format!(" {e}{n:.4}");
        }
        s
    };
    let index = INDEX.get_or_init(|| {
        let mut m: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, s) in substances().iter().enumerate() {
            if let Ok(f) = Formula::from_database(s.formula) {
                m.entry(hash(&f)).or_default().push(i);
            }
        }
        m
    });
    let all = index.get(&hash(&f)).into_iter().flatten();
    all.map(|i| &substances()[*i])
        .filter(|s| state.is_none_or(|x| same_state(s.state, x)))
        .collect()
}

/// Los códigos llevan un número cuando hay varias formas: `cr`, `cr2`…
pub fn same_state(code: &str, wanted: &str) -> bool {
    let c = code.trim_end_matches(|c: char| c.is_ascii_digit());
    match wanted {
        "s" => matches!(c, "cr" | "am" | "vit"),
        "aq" => matches!(c, "ao" | "ai" | "aq"),
        w => c == w || code == w,
    }
}

/// Entradas de la base que no se usan: nombre, línea y motivo.
pub fn excluded() -> Vec<(&'static str, usize, &'static str)> {
    convert::rows(EXCLUDED)
        .map(|r| (r[0], r[1].parse().unwrap_or(0), r[2]))
        .collect()
}

/// SHA-256 de un fichero fuente: `minteq`, `nbs` o `ciaaw`.
pub fn hash_of(source: &str) -> &'static str {
    let mut l = MANIFEST.lines().filter_map(|l| l.split_once('\t'));
    l.find(|x| x.0 == source).map_or("", |x| x.1)
}

/// Carga en texto tipográfico, para componer nombres.
pub fn charge_text(z: i32) -> String {
    formula::charge_text(z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_constant_has_its_record() {
        let b = base();
        let body = MINTEQ.split_once("---\n").unwrap().1;
        assert_eq!(b.reactions.len(), body.lines().count() - 1);
        for r in &b.reactions {
            assert!(r.log_k.is_finite(), "{}", r.name);
            assert!(r.line > 0 && r.text.contains(" = "), "{}", r.name);
            assert!(!r.stoichiometry.is_empty(), "{}", r.name);
            assert!(r.delta_h != Some(0.0), "{}", r.name);
            assert!(b.source(&r.source_k).len() > 6);
            assert_eq!(r.ionic.is_some(), r.celsius.is_some());
            if let Some(i) = r.ionic {
                // Fuerza iónica primero y temperatura después.
                assert!(i <= 5.0 && r.celsius.unwrap() >= 18.0, "{}", r.name);
            }
            if !r.source_k.is_empty() {
                let code = r.source_k.split(' ').next().unwrap();
                assert!(b.sources.contains_key(code), "{code}");
            }
        }
    }

    #[test]
    fn stoichiometry_conserves_atoms_and_charge() {
        let b = base();
        for r in &b.reactions {
            let mut f = Formula::default();
            for (s, n) in &r.stoichiometry {
                let c = b.composition(s).unwrap();
                f.charge = 0;
                f.add(
                    &Formula {
                        atoms: c.atoms,
                        charge: 0,
                    },
                    *n,
                );
            }
            let z: f64 = r
                .stoichiometry
                .iter()
                .map(|(s, n)| f64::from(charge(s)) * n)
                .sum();
            let own = b.composition(&r.formula).unwrap();
            assert!((z - f64::from(own.charge)).abs() < 1e-3, "{}", r.name);
            for (e, n) in &own.atoms {
                assert!((f.count(e) - n).abs() < 0.011, "{} {e}", r.name);
            }
        }
    }

    #[test]
    fn every_master_is_reachable() {
        let b = base();
        for m in &b.masters {
            let f = b
                .composition(&m.species)
                .unwrap_or_else(|| panic!("{}", m.species));
            assert_eq!(f.charge, m.charge, "{}", m.species);
        }
    }

    /// Los ligandos se contrastan con la masa que declara la propia base.
    #[test]
    fn ligand_formulas_match_the_mass_in_the_file() {
        let raw = include_bytes!("../../../data/minteq/minteq.v4.dat");
        let text: String = raw.iter().map(|b| char::from(*b)).collect();
        let mut n = 0;
        for l in text
            .lines()
            .skip(5)
            .take_while(|l| !l.starts_with("SOLUTION_SPECIES"))
        {
            let w: Vec<&str> = l.split_whitespace().collect();
            let Some(lig) = w.first().and_then(|k| base().ligands.get(*k)) else {
                continue;
            };
            let m = Formula::parse(&lig.formula).unwrap().mass(&weight).unwrap();
            let stated: f64 = w[4].parse().unwrap();
            assert!((m - stated).abs() < 0.03, "{}: {m} {stated}", w[0]);
            n += 1;
        }
        assert_eq!(n, base().ligands.len());
    }

    #[test]
    fn labels_have_the_right_composition() {
        let b = base();
        for (k, l) in &b.ligands {
            let abbreviation = ["EDTA", "NTA", "Cit", "Tart", "Gly", "Sal", "Glu", "en"];
            if abbreviation.contains(&l.label.as_str()) || l.label.ends_with("pic") {
                continue;
            }
            assert_eq!(
                Formula::parse(&l.label).unwrap().atoms,
                Formula::parse(&l.formula).unwrap().atoms,
                "{k}"
            );
        }
        for (n, (_, _, f)) in &b.names {
            let own = if b.phase(n).is_some() {
                b.phase(n).unwrap().formula.clone()
            } else {
                (*n).to_owned()
            };
            if !f.is_empty() {
                assert_eq!(b.composition(&own), Some(Formula::parse(f).unwrap()), "{n}");
            }
        }
        assert_eq!(b.display("Acetate-"), "CH₃COO⁻");
        assert_eq!(b.display("H(Acetate)"), "CH₃COOH");
        assert_eq!(b.display("Cu(Acetate)2"), "Cu(CH₃COO)₂");
        assert_eq!(b.display("Ca(Edta)-2"), "Ca(EDTA)²⁻");
        assert_eq!(b.name("Acetate-", Lang::Es), "acetato");
    }

    #[test]
    fn reagents_are_neutral_and_balanced() {
        let b = base();
        for r in reagents() {
            let own = Formula::parse(r.formula).unwrap();
            assert_eq!(own.charge, 0);
            let mut f = Formula::default();
            for (s, n) in &r.components {
                assert!(b.master(s).is_some(), "{} {s}", r.formula);
                f.add(&b.composition(s).unwrap(), *n);
            }
            // Lo que falta debe ser agua y protones.
            for (e, n) in &own.atoms {
                if e != "H" && e != "O" {
                    assert_eq!(f.count(e), *n, "{} {e}", r.formula);
                }
            }
            for e in f.atoms.keys() {
                assert!(
                    e == "H" || e == "O" || own.count(e) > 0.0,
                    "{} {e}",
                    r.formula
                );
            }
            let water = own.count("O") - f.count("O");
            let protons = own.count("H") - f.count("H") - 2.0 * water;
            assert_eq!(f64::from(f.charge) + protons, 0.0, "{}", r.formula);
        }
    }

    #[test]
    fn atomic_weights() {
        assert_eq!(elements().len(), 118);
        for (e, s) in elements().iter().zip(formula::SYMBOLS) {
            assert_eq!(e.symbol, s);
        }
        let m = Formula::parse("CuSO4·5H2O").unwrap().mass(&weight).unwrap();
        assert!((m - 249.68).abs() < 0.005, "{m}");
        assert!(Formula::parse("Tc").unwrap().mass(&weight).is_err());
    }

    #[test]
    fn nbs_lookup() {
        let w = substances_of("H2O", Some("l"));
        assert_eq!(w[0].delta_g, Some(-237.129));
        assert!(!substances_of("SO4-2", Some("aq")).is_empty());
        assert!(!w[0].suspicious() && w[0].mismatch.is_some());
        assert!(substances().len() > 9000);
        // El CSV de NIST da −9673 kJ/mol para una sustancia con ΔfH° de −1001.
        assert!(substances_of("ThOI2", Some("cr"))[0].suspicious());
    }

    #[test]
    fn search_finds_by_formula_and_name() {
        let b = base();
        assert_eq!(b.search("acetato", 5)[0].name, "Acetate-");
        assert_eq!(b.search("Ca", 5)[0].name, "Ca+2");
        assert_eq!(b.search("ácido acético", 5)[0].name, "H(Acetate)");
        assert_eq!(b.search("Fe3+", 3)[0].name, "Fe+3");
        assert!(b.search("CaCO3", 9).iter().any(|h| h.name == "Calcite"));
    }

    #[test]
    fn indicators_are_readable() {
        assert_eq!(indicators().len(), 19);
        for i in indicators() {
            assert!(i.range[0] <= i.range[1], "{}", i.en);
            assert!(!i.acid[0].is_empty() && !i.base[1].is_empty());
        }
    }
}
