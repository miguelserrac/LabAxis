//! Unidades de laboratorio. Las magnitudes se guardan en mol, L, g, K y kJ.

use serde::{Deserialize, Serialize};

/// Unidad con el factor que la lleva a la de base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unit {
    pub name: &'static str,
    pub factor: f64,
}

const fn u(name: &'static str, factor: f64) -> Unit {
    Unit { name, factor }
}

/// Base: mol/L.
pub const CONCENTRATION: [Unit; 4] = [u("M", 1.0), u("mM", 1e-3), u("µM", 1e-6), u("nM", 1e-9)];
/// Base: litro.
pub const VOLUME: [Unit; 3] = [u("L", 1.0), u("mL", 1e-3), u("µL", 1e-6)];
/// Base: gramo.
pub const MASS: [Unit; 4] = [u("g", 1.0), u("mg", 1e-3), u("µg", 1e-6), u("kg", 1e3)];
/// Base: mol.
pub const AMOUNT: [Unit; 3] = [u("mol", 1.0), u("mmol", 1e-3), u("µmol", 1e-6)];
/// Base: segundo.
pub const TIME: [Unit; 3] = [u("s", 1.0), u("min", 60.0), u("h", 3600.0)];
/// Base: kJ/mol. La caloría termoquímica es exactamente 4,184 J.
pub const ENERGY: [Unit; 3] = [u("kJ/mol", 1.0), u("J/mol", 1e-3), u("kcal/mol", 4.184)];

pub fn find(set: &[Unit], name: &str) -> Option<Unit> {
    let n = name.trim().replace('μ', "µ");
    let n = if n.starts_with('u') {
        n.replacen('u', "µ", 1)
    } else {
        n
    };
    set.iter().copied().find(|x| x.name == n).or_else(|| {
        set.iter()
            .copied()
            .find(|x| x.name.eq_ignore_ascii_case(&n) && x.name != "M" && x.name != "mM")
    })
}

/// Temperatura absoluta.
pub const ZERO_C: f64 = 273.15;

pub fn kelvin(celsius: f64) -> f64 {
    celsius + ZERO_C
}

/// Cantidad de sustancia dada de tres maneras.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Amount {
    Moles(f64),
    Grams(f64),
    /// Concentración en mol/L y volumen en litros.
    Solution(f64, f64),
}

impl Amount {
    pub fn moles(self, molar_mass: f64) -> f64 {
        match self {
            Amount::Moles(n) => n,
            Amount::Grams(m) => m / molar_mass,
            Amount::Solution(c, v) => c * v,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_units_without_mixing_scales() {
        assert_eq!(find(&CONCENTRATION, "uM").unwrap().factor, 1e-6);
        assert_eq!(find(&CONCENTRATION, "μM").unwrap().factor, 1e-6);
        assert_eq!(find(&CONCENTRATION, "M").unwrap().factor, 1.0);
        assert_eq!(find(&CONCENTRATION, "mM").unwrap().factor, 1e-3);
        assert!(find(&CONCENTRATION, "kM").is_none());
        assert_eq!(find(&VOLUME, "ml").unwrap().factor, 1e-3);
        assert!((Amount::Grams(5.0).moles(50.0) - 0.1).abs() < 1e-15);
        assert!((Amount::Solution(0.1, 0.025).moles(1.0) - 0.0025).abs() < 1e-15);
    }
}
