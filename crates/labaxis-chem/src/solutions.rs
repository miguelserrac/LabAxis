//! Preparación de disoluciones y diluciones.

use crate::Msg;
use serde::{Deserialize, Serialize};

fn positive(x: f64, es: &str, en: &str) -> Result<f64, Msg> {
    if x > 0.0 && x < 1e12 {
        Ok(x)
    } else if x >= 1e12 {
        Err(Msg::new(
            "value",
            format!("{es} es demasiado grande: revisa las unidades."),
            format!("{en} is too large: check the units."),
        ))
    } else {
        Err(Msg::new(
            "value",
            format!("{es} debe ser mayor que cero."),
            format!("{en} must be greater than zero."),
        ))
    }
}

/// Sólido que hay que pesar.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FromSolid {
    pub moles: f64,
    /// Gramos del producto comercial, con su pureza.
    pub grams: f64,
}

/// `purity` va de 0 a 1.
pub fn from_solid(
    molar_mass: f64,
    molarity: f64,
    litres: f64,
    purity: f64,
) -> Result<FromSolid, Msg> {
    positive(molar_mass, "La masa molar", "The molar mass")?;
    positive(molarity, "La concentración", "The concentration")?;
    positive(litres, "El volumen", "The volume")?;
    fraction(purity)?;
    let moles = molarity * litres;
    Ok(FromSolid {
        moles,
        grams: moles * molar_mass / purity,
    })
}

fn fraction(x: f64) -> Result<f64, Msg> {
    if x > 0.0 && x <= 1.0 {
        Ok(x)
    } else {
        Err(Msg::new(
            "purity",
            "El porcentaje debe estar entre 0 y 100.",
            "The percentage must be between 0 and 100.",
        ))
    }
}

/// Reactivo comercial concentrado.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FromStock {
    /// Concentración del reactivo, en mol/L.
    pub stock: f64,
    pub litres: f64,
    pub grams: f64,
}

/// `fraction` es la riqueza en masa (0 a 1) y `density`, g/mL.
pub fn from_stock(
    molar_mass: f64,
    mass_fraction: f64,
    density: f64,
    molarity: f64,
    litres: f64,
) -> Result<FromStock, Msg> {
    positive(molar_mass, "La masa molar", "The molar mass")?;
    positive(density, "La densidad", "The density")?;
    // El osmio, el elemento más denso, no llega a 23 g/mL.
    if density > 23.0 {
        return Err(Msg::new(
            "density",
            "La densidad va en g/mL y ninguna sustancia pasa de 23. Si la tienes en g/L o kg/m³, divídela entre 1000.",
            "The density is in g/mL and no substance exceeds 23. If yours is in g/L or kg/m³, divide it by 1000.",
        ));
    }
    fraction(mass_fraction)?;
    let stock = 1000.0 * density * mass_fraction / molar_mass;
    let v = dilution(stock, molarity, litres)?;
    Ok(FromStock {
        stock,
        litres: v,
        grams: v * 1000.0 * density,
    })
}

/// Volumen de disolución madre que hay que tomar, en litros.
pub fn dilution(stock: f64, molarity: f64, litres: f64) -> Result<f64, Msg> {
    positive(stock, "La concentración inicial", "The stock concentration")?;
    positive(
        molarity,
        "La concentración final",
        "The final concentration",
    )?;
    positive(litres, "El volumen", "The volume")?;
    if molarity > stock * (1.0 + 1e-12) {
        return Err(Msg::new(
            "dilution",
            "La concentración final supera la inicial: diluyendo no se puede alcanzar.",
            "The final concentration exceeds the stock: it cannot be reached by dilution.",
        ));
    }
    Ok(molarity * litres / stock)
}

/// Paso de una dilución seriada.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub molarity: f64,
    /// Volumen que se toma del tubo anterior, en litros.
    pub transfer: f64,
    pub diluent: f64,
}

/// Serie de `steps` diluciones 1 : `factor` con `litres` en cada tubo.
pub fn serial(stock: f64, factor: f64, steps: usize, litres: f64) -> Result<Vec<Step>, Msg> {
    positive(stock, "La concentración inicial", "The stock concentration")?;
    positive(litres, "El volumen", "The volume")?;
    if !(factor > 1.0 && factor.is_finite()) || steps == 0 || steps > 50 {
        return Err(Msg::new(
            "serial",
            "El factor debe ser mayor que 1 y hacen falta entre 1 y 50 pasos.",
            "The factor must be greater than 1, with 1 to 50 steps.",
        ));
    }
    let transfer = litres / factor;
    Ok((1..=steps)
        .map(|k| Step {
            molarity: stock / factor.powi(k as i32),
            transfer,
            diluent: litres - transfer,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepares_solutions() {
        let s = from_solid(249.677, 0.1, 0.25, 0.98).unwrap();
        assert!((s.grams - 0.025 * 249.677 / 0.98).abs() < 1e-12);
        // HCl comercial del 37 % y 1,18 g/mL.
        let c = from_stock(36.458, 0.37, 1.18, 0.1, 1.0).unwrap();
        assert!((c.stock - 11.976).abs() < 1e-3);
        assert!((c.litres - 0.1 / c.stock).abs() < 1e-15);
        assert!(dilution(0.1, 1.0, 1.0).is_err());
        assert!(from_solid(1.0, 1.0, 1.0, 1.2).is_err());
        let v = serial(1.0, 10.0, 3, 0.01).unwrap();
        assert!((v[2].molarity - 1e-3).abs() < 1e-18);
        assert!((v[0].transfer - 1e-3).abs() < 1e-18);
        assert!((v[0].transfer + v[0].diluent - 0.01).abs() < 1e-15);
    }
}
