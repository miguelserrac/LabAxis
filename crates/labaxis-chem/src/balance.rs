//! Ecuaciones químicas: lectura, ajuste exacto y rendimiento.

use crate::{num, Formula, Msg};
use serde::{Deserialize, Serialize};

/// Término de una ecuación.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Term {
    pub coeff: f64,
    pub name: String,
}

/// Ecuación escrita: reactivos a la izquierda y productos a la derecha.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Equation {
    pub left: Vec<Term>,
    pub right: Vec<Term>,
}

const ARROWS: [&str; 9] = ["<->", "<=>", "⇌", "⇄", "↔", "->", "→", "=>", "="];

impl Equation {
    pub fn parse(text: &str) -> Result<Equation, Msg> {
        let (a, b) = ARROWS
            .iter()
            .find_map(|s| text.split_once(s))
            .ok_or_else(|| {
                Msg::new(
                    "arrow",
                    "Falta la flecha: escribe reactivos -> productos.",
                    "The arrow is missing: write reactants -> products.",
                )
            })?;
        Ok(Equation {
            left: side(a)?,
            right: side(b)?,
        })
    }

    pub fn text(&self) -> String {
        self.with(&|s| s.to_owned(), "->")
    }

    /// Con fórmulas tipográficas.
    pub fn pretty(&self) -> String {
        self.with(&|s| crate::pretty(s), "→")
    }

    fn with(&self, f: &dyn Fn(&str) -> String, arrow: &str) -> String {
        let side = |v: &[Term]| {
            v.iter()
                .map(|t| {
                    let n = f(&t.name);
                    if t.coeff == 1.0 {
                        n
                    } else {
                        format!("{} {n}", num::exact(t.coeff))
                    }
                })
                .collect::<Vec<_>>()
                .join(" + ")
        };
        format!("{} {arrow} {}", side(&self.left), side(&self.right))
    }

    /// Desajuste de cada elemento y de la carga: derecha menos izquierda.
    pub fn defects(&self) -> Result<(Vec<(String, f64)>, f64), Msg> {
        let mut sum = Formula::default();
        let mut z = 0.0;
        for (v, k) in [(&self.right, 1.0), (&self.left, -1.0)] {
            for t in v {
                let f = Formula::parse(&t.name)?;
                z += f64::from(f.charge) * t.coeff * k;
                for (e, n) in &f.atoms {
                    *sum.atoms.entry(e.clone()).or_insert(0.0) += n * t.coeff * k;
                }
            }
        }
        let bad = sum
            .atoms
            .into_iter()
            .filter(|(_, n)| n.abs() > 1e-6)
            .collect();
        Ok((bad, if z.abs() > 1e-6 { z } else { 0.0 }))
    }
}

/// Separa los términos: un `+` suelto une, y pegado a la fórmula es una carga.
fn side(text: &str) -> Result<Vec<Term>, Msg> {
    let text = text.trim();
    let mut parts: Vec<String> = vec![String::new()];
    let c: Vec<char> = text.chars().collect();
    for i in 0..c.len() {
        let before = i > 0 && c[i - 1].is_whitespace();
        let after = c.get(i + 1).is_some_and(|x| x.is_whitespace());
        // `A+B` también separa; `Na+ + Cl-` y `Fe+3` no se parten en la carga.
        let glued = !before
            && c.get(i + 1)
                .is_some_and(|x| x.is_ascii_alphabetic() || *x == '(' || *x == '[');
        if c[i] == '+' && ((before && after) || (before && glued_next(&c, i)) || glued) {
            parts.push(String::new());
        } else if let Some(p) = parts.last_mut() {
            p.push(c[i]);
        }
    }
    let mut out = Vec::new();
    for p in &parts {
        let p = p.trim();
        if p.is_empty() {
            if parts.len() == 1 {
                break;
            }
            return Err(Msg::new(
                "term",
                "Sobra un signo + en la ecuación.",
                "There is an extra + in the equation.",
            ));
        }
        let end = p
            .find(|x: char| !x.is_ascii_digit() && x != '.')
            .unwrap_or(p.len());
        let (n, name) = p.split_at(end);
        let coeff = if n.is_empty() {
            1.0
        } else {
            num::parse(n).filter(|x| *x > 0.0).ok_or_else(|| {
                Msg::new(
                    "coefficient",
                    format!("El coeficiente «{n}» no es válido."),
                    format!("\"{n}\" is not a valid coefficient."),
                )
            })?
        };
        let name = name.trim();
        if name.is_empty() {
            return Err(Msg::new(
                "term",
                format!("Falta la fórmula después de «{n}»."),
                format!("The formula after \"{n}\" is missing."),
            ));
        }
        out.push(Term {
            coeff,
            name: name.to_owned(),
        });
    }
    Ok(out)
}

fn glued_next(c: &[char], i: usize) -> bool {
    c.get(i + 1).is_some_and(|x| !x.is_whitespace())
}

/// Fracción exacta.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Q(i128, i128);

fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 {
        a.abs()
    } else {
        gcd(b, a % b)
    }
}

impl Q {
    const ZERO: Q = Q(0, 1);
    fn new(a: i128, b: i128) -> Option<Q> {
        if b == 0 {
            return None;
        }
        let g = gcd(a, b).max(1) * b.signum();
        Some(Q(a / g, b / g))
    }
    fn mul(self, o: Q) -> Option<Q> {
        let (g, h) = (gcd(self.0, o.1).max(1), gcd(o.0, self.1).max(1));
        Q::new(
            (self.0 / g).checked_mul(o.0 / h)?,
            (self.1 / h).checked_mul(o.1 / g)?,
        )
    }
    fn div(self, o: Q) -> Option<Q> {
        self.mul(Q::new(o.1, o.0)?)
    }
    fn sub(self, o: Q) -> Option<Q> {
        Q::new(
            self.0
                .checked_mul(o.1)?
                .checked_sub(o.0.checked_mul(self.1)?)?,
            self.1.checked_mul(o.1)?,
        )
    }
}

/// Decimal con un denominador pequeño, como los de los hidratos fraccionarios.
fn rational(x: f64) -> Option<Q> {
    let d = (x * 10_000.0).round();
    ((d / 10_000.0 - x).abs() < 1e-9)
        .then(|| Q::new(d as i128, 10_000))
        .flatten()
}

/// Ajusta una ecuación con coeficientes enteros mínimos. Los coeficientes que
/// lleve escritos se ignoran. Con `complete` puede añadir H2O, H+ y e-.
pub fn balance(eq: &Equation, complete: bool) -> Result<Equation, Msg> {
    let mut names: Vec<(String, bool)> = Vec::new();
    for (v, left) in [(&eq.left, true), (&eq.right, false)] {
        for t in v {
            names.push((t.name.clone(), left));
        }
    }
    if eq.left.is_empty() || eq.right.is_empty() {
        return Err(Msg::new(
            "side",
            "Hacen falta reactivos y productos.",
            "Both reactants and products are needed.",
        ));
    }
    match solve(&names) {
        Ok(v) => Ok(build(&names, &v)),
        Err(e) if !complete => Err(e),
        Err(e) => {
            let has = |n: &str| {
                names
                    .iter()
                    .any(|(m, _)| Formula::parse(m).ok() == Formula::parse(n).ok())
            };
            // Se prueban juntos primero los añadidos más sencillos.
            for set in [
                &["H2O"][..],
                &["H+"],
                &["e-"],
                &["H2O", "H+"],
                &["H2O", "e-"],
                &["H+", "e-"],
                &["H2O", "H+", "e-"],
            ] {
                if set.iter().any(|n| has(n)) {
                    continue;
                }
                let mut all = names.clone();
                all.extend(set.iter().map(|n| ((*n).to_owned(), true)));
                if let Ok(v) = nullspace(&all) {
                    // Los añadidos pueden acabar en cualquier lado.
                    let k = names.len();
                    let s = v[0].signum();
                    if v[..k]
                        .iter()
                        .zip(&names)
                        .all(|(x, n)| (x * s > 0) == n.1 && *x != 0)
                    {
                        for (i, x) in v[k..].iter().enumerate() {
                            all[k + i].1 = x * s > 0;
                        }
                        let v: Vec<i128> = v.iter().map(|x| x.abs()).collect();
                        return Ok(build(&all, &v));
                    }
                }
            }
            Err(e)
        }
    }
}

fn build(names: &[(String, bool)], v: &[i128]) -> Equation {
    let mut out = Equation::default();
    for ((n, left), k) in names.iter().zip(v) {
        if *k == 0 {
            continue;
        }
        let t = Term {
            coeff: *k as f64,
            name: n.clone(),
        };
        if *left {
            out.left.push(t);
        } else {
            out.right.push(t);
        }
    }
    out
}

fn solve(names: &[(String, bool)]) -> Result<Vec<i128>, Msg> {
    let v = nullspace(names)?;
    let s = v[0].signum();
    if let Some(((n, _), _)) = names
        .iter()
        .zip(&v)
        .find(|((_, left), x)| (**x * s > 0) != *left || **x == 0)
    {
        return Err(Msg::new(
            "side",
            format!("{n} no puede estar en ese lado: con estas sustancias la ecuación solo se ajusta si cambia de lado o se quita."),
            format!("{n} cannot be on that side: with these substances the equation only balances if it is moved or removed."),
        ));
    }
    Ok(v.iter().map(|x| x.abs()).collect())
}

/// Único vector entero de coeficientes, con reactivos de un signo y productos
/// del otro.
fn nullspace(names: &[(String, bool)]) -> Result<Vec<i128>, Msg> {
    let forms = names
        .iter()
        .map(|(n, _)| Formula::parse(n))
        .collect::<Result<Vec<_>, _>>()?;
    let mut elements: Vec<&String> = forms.iter().flat_map(|f| f.atoms.keys()).collect();
    elements.sort();
    elements.dedup();
    let big = || {
        Msg::new(
            "size",
            "Los subíndices son demasiado grandes para ajustarla con exactitud.",
            "The subscripts are too large to balance it exactly.",
        )
    };
    let mut m: Vec<Vec<Q>> = Vec::new();
    for e in &elements {
        let row = forms.iter().map(|f| rational(f.count(e)));
        m.push(row.collect::<Option<_>>().ok_or_else(big)?);
    }
    m.push(forms.iter().map(|f| Q(i128::from(f.charge), 1)).collect());
    let n = names.len();
    let mut pivots = Vec::new();
    let mut r = 0;
    for c in 0..n {
        let Some(p) = (r..m.len()).find(|i| m[*i][c] != Q::ZERO) else {
            continue;
        };
        m.swap(r, p);
        let d = m[r][c];
        for x in &mut m[r] {
            *x = x.div(d).ok_or_else(big)?;
        }
        for i in 0..m.len() {
            if i != r && m[i][c] != Q::ZERO {
                let k = m[i][c];
                for j in 0..n {
                    let y = m[r][j].mul(k).ok_or_else(big)?;
                    m[i][j] = m[i][j].sub(y).ok_or_else(big)?;
                }
            }
        }
        pivots.push(c);
        r += 1;
        if r == m.len() {
            break;
        }
    }
    let free: Vec<usize> = (0..n).filter(|c| !pivots.contains(c)).collect();
    match free.len() {
        0 => Err(Msg::new(
            "impossible",
            "No se puede ajustar: revisa las fórmulas. Puede faltar una sustancia, como H2O, H+ o e-.",
            "It cannot be balanced: check the formulas. A substance such as H2O, H+ or e- may be missing.",
        )),
        1 => {
            let mut v = vec![Q::ZERO; n];
            v[free[0]] = Q(1, 1);
            for (i, c) in pivots.iter().enumerate() {
                v[*c] = Q(-m[i][free[0]].0, m[i][free[0]].1);
            }
            let l = v.iter().try_fold(1i128, |l, q| {
                (l / gcd(l, q.1).max(1)).checked_mul(q.1)
            });
            let l = l.ok_or_else(big)?;
            let mut v: Vec<i128> = v
                .iter()
                .map(|q| q.0.checked_mul(l / q.1))
                .collect::<Option<_>>()
                .ok_or_else(big)?;
            let g = v.iter().fold(0, |g, x| gcd(g, *x)).max(1);
            v.iter_mut().for_each(|x| *x /= g);
            if v[0] == 0 {
                return Err(Msg::new(
                    "impossible",
                    format!("{} no interviene en ningún ajuste posible.", names[0].0),
                    format!("{} takes no part in any possible balance.", names[0].0),
                ));
            }
            Ok(v)
        }
        k => Err(Msg::new(
            "ambiguous",
            format!("Hay infinitos ajustes: la ecuación mezcla {k} reacciones independientes. Sepárala en varias."),
            format!("There are infinitely many solutions: the equation mixes {k} independent reactions. Split it."),
        )),
    }
}

/// Cantidad inicial de un reactivo, en moles.
#[derive(Clone, Debug, PartialEq)]
pub struct Yield {
    /// Índice del reactivo limitante.
    pub limiting: usize,
    /// Avance máximo, en moles de reacción.
    pub extent: f64,
    /// Moles sobrantes de cada reactivo.
    pub left_over: Vec<f64>,
    /// Moles teóricos de cada producto.
    pub products: Vec<f64>,
}

/// Reactivo limitante y productos teóricos. `None` en un reactivo indica exceso.
pub fn theoretical(eq: &Equation, moles: &[Option<f64>]) -> Result<Yield, Msg> {
    if moles.len() != eq.left.len() {
        return Err(Msg::new(
            "amounts",
            "Falta la cantidad de algún reactivo.",
            "The amount of a reactant is missing.",
        ));
    }
    let best = eq
        .left
        .iter()
        .zip(moles)
        .enumerate()
        .filter_map(|(i, (t, n))| n.map(|n| (i, n / t.coeff)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let Some((limiting, extent)) = best.filter(|b| b.1 >= 0.0 && b.1.is_finite()) else {
        return Err(Msg::new(
            "amounts",
            "Indica la cantidad de al menos un reactivo; no puede ser negativa.",
            "Give the amount of at least one reactant; it cannot be negative.",
        ));
    };
    Ok(Yield {
        limiting,
        extent,
        left_over: eq
            .left
            .iter()
            .zip(moles)
            .map(|(t, n)| n.map_or(f64::INFINITY, |n| (n - extent * t.coeff).max(0.0)))
            .collect(),
        products: eq.right.iter().map(|t| extent * t.coeff).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(s: &str, complete: bool) -> String {
        match Equation::parse(s).and_then(|e| balance(&e, complete)) {
            Ok(e) => {
                assert_eq!(e.defects().unwrap(), (vec![], 0.0), "{s}");
                e.text()
            }
            Err(m) => format!("!{}", m.code),
        }
    }

    #[test]
    fn balances_molecular_ionic_and_redox() {
        for (a, x) in [
            ("H2 + O2 -> H2O", "2 H2 + O2 -> 2 H2O"),
            ("C3H8+O2=CO2+H2O", "C3H8 + 5 O2 -> 3 CO2 + 4 H2O"),
            (
                "KMnO4 + HCl -> KCl + MnCl2 + H2O + Cl2",
                "2 KMnO4 + 16 HCl -> 2 KCl + 2 MnCl2 + 8 H2O + 5 Cl2",
            ),
            (
                "MnO4- + Fe+2 + H+ -> Mn+2 + Fe+3 + H2O",
                "MnO4- + 5 Fe+2 + 8 H+ -> Mn+2 + 5 Fe+3 + 4 H2O",
            ),
            (
                "Cr2O7-2 + C2H5OH + H+ -> Cr+3 + CO2 + H2O",
                "2 Cr2O7-2 + C2H5OH + 16 H+ -> 4 Cr+3 + 2 CO2 + 11 H2O",
            ),
            ("Ag+ + Cl- -> AgCl", "Ag+ + Cl- -> AgCl"),
            ("CuSO4·5H2O -> CuSO4 + H2O", "CuSO4·5H2O -> CuSO4 + 5 H2O"),
        ] {
            assert_eq!(b(a, false), x);
        }
        assert_eq!(
            b("MnO4- -> Mn+2", true),
            "MnO4- + 8 H+ + 5 e- -> Mn+2 + 4 H2O"
        );
        assert_eq!(b("Fe+2 -> Fe+3", true), "Fe+2 -> Fe+3 + e-");
        assert_eq!(
            b("MnO4- + Fe+2 -> Mn+2 + Fe+3", true),
            "MnO4- + 5 Fe+2 + 8 H+ -> Mn+2 + 5 Fe+3 + 4 H2O"
        );
        assert_eq!(b("H2 -> O2", false), "!impossible");
        assert_eq!(
            b("H2O2 + KMnO4 + H2SO4 -> O2 + MnSO4 + K2SO4 + H2O", false),
            "!ambiguous"
        );
        assert_eq!(b("H2O + O2 -> H2", false), "!side");
        assert_eq!(b("H2O", false), "!arrow");
    }

    #[test]
    fn limiting_reagent() {
        let e = Equation::parse("2 H2 + O2 -> 2 H2O").unwrap();
        let y = theoretical(&e, &[Some(3.0), Some(1.0)]).unwrap();
        assert_eq!((y.limiting, y.extent), (1, 1.0));
        assert_eq!((y.left_over, y.products), (vec![1.0, 0.0], vec![2.0]));
        assert!(theoretical(&e, &[None, None]).is_err());
        assert!(theoretical(&e, &[Some(-1.0), Some(1.0)]).is_err());
    }
}
