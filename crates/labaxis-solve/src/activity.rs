//! Coeficientes de actividad y constantes de Debye-Hückel del agua.

use serde::{Deserialize, Serialize};

/// Constante de los gases en J/(mol K), exacta en el SI (N_A · k_B).
pub const R: f64 = 8.314_462_618_153_24;
pub const LN10: f64 = std::f64::consts::LN_10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Activity {
    /// Todos los coeficientes valen uno.
    Ideal,
    /// Ley límite de Debye-Hückel.
    Limiting,
    /// Debye-Hückel extendida con B·å = 1 (forma de Güntelberg).
    Extended,
    #[default]
    Davies,
}

impl Activity {
    pub const ALL: [Activity; 4] = [
        Activity::Ideal,
        Activity::Limiting,
        Activity::Extended,
        Activity::Davies,
    ];

    /// Fuerza iónica hasta la que se recomienda el modelo.
    pub fn limit(self) -> Option<f64> {
        match self {
            Activity::Ideal => None,
            Activity::Limiting => Some(0.005),
            Activity::Extended => Some(0.1),
            Activity::Davies => Some(0.5),
        }
    }

    /// log10 γ de una especie de carga `z`.
    pub fn log_gamma(self, a: f64, z: f64, ionic: f64) -> f64 {
        if self == Activity::Ideal {
            return 0.0;
        }
        if z == 0.0 {
            return 0.1 * ionic;
        }
        let r = ionic.max(0.0).sqrt();
        let f = match self {
            Activity::Ideal => 0.0,
            Activity::Limiting => r,
            Activity::Extended => r / (1.0 + r),
            Activity::Davies => r / (1.0 + r) - 0.3 * ionic,
        };
        -a * z * z * f
    }

    /// Actividad del agua a partir de la suma de molalidades.
    pub fn water(self, molalities: f64) -> f64 {
        if self == Activity::Ideal {
            1.0
        } else {
            1.0 - 0.017 * molalities
        }
    }
}

/// Densidad del agua líquida en equilibrio con su vapor, en g/cm³.
/// Wagner y Pruss (2002), J. Phys. Chem. Ref. Data 31, 387, ec. 2.6.
pub fn water_density(celsius: f64) -> f64 {
    let th = 1.0 - (celsius + 273.15) / 647.096;
    let c = th.cbrt();
    322.0
        * (1.0 + 1.992_740_64 * c + 1.099_653_42 * c.powi(2)
            - 0.510_839_303 * c.powi(5)
            - 1.754_934_79 * c.powi(16)
            - 45.517_035_2 * c.powi(43)
            - 6.746_944_5e5 * c.powi(110))
        / 1000.0
}

/// Constante dieléctrica del agua a 1 bar.
/// Bradley y Pitzer (1979), J. Phys. Chem. 83, 1599.
pub fn dielectric(celsius: f64) -> f64 {
    let t = celsius + 273.15;
    let d1000 = 3.4279e2 * (t * (-5.0866e-3 + t * 9.469e-7)).exp();
    let c = -2.0525 + 3.1159e3 / (-1.8289e2 + t);
    let b = -8.0325e3 + 4.2142e6 / t + 2.1417 * t;
    d1000 + c * ((b + 1.0) / (b + 1000.0)).ln()
}

/// Parámetro A de Debye-Hückel en escala molal y base 10.
pub fn debye_a(celsius: f64) -> f64 {
    // e²/(4π ε0 k) en cm·K.
    let e2 = 1.671_008e-3 / (dielectric(celsius) * (celsius + 273.15));
    let b = (8.0 * std::f64::consts::PI * 6.022_140_76e23 * e2 * water_density(celsius) / 1000.0)
        .sqrt();
    b * e2 / (2.0 * LN10)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Valores que imprime PHREEQC a 1 atm para el agua pura (densidad y
    /// constante dieléctrica) y los habituales de A.
    #[test]
    fn water_properties() {
        assert!((water_density(25.0) - 0.99705).abs() < 1e-4);
        assert!((water_density(100.0) - 0.9584).abs() < 1e-3);
        assert!(
            (dielectric(25.0) - 78.38).abs() < 0.15,
            "{}",
            dielectric(25.0)
        );
        assert!((debye_a(25.0) - 0.5092).abs() < 0.001, "{}", debye_a(25.0));
        assert!(debye_a(60.0) > debye_a(25.0) && debye_a(5.0) < debye_a(25.0));
    }

    #[test]
    fn models_agree_when_dilute() {
        let a = debye_a(25.0);
        for m in Activity::ALL {
            assert_eq!(m.log_gamma(a, 2.0, 0.0), 0.0);
        }
        let g = |m: Activity| m.log_gamma(a, 1.0, 1e-6);
        assert!((g(Activity::Davies) - g(Activity::Limiting)).abs() < 1e-6);
        assert_eq!(Activity::Davies.log_gamma(a, 0.0, 0.2), 0.1 * 0.2);
        assert_eq!(Activity::Ideal.water(3.0), 1.0);
    }
}
