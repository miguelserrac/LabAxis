//! Descripción de un sistema químico tal como la escribe el usuario.

use crate::activity::Activity;
use serde::{Deserialize, Serialize};

/// Sustancia que se pone en la disolución: especie maestra, reactivo o especie
/// de la base, con su molalidad total.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Input {
    pub name: String,
    /// mol por kg de agua.
    pub total: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ph {
    /// Se calcula con el balance de carga.
    #[default]
    Balance,
    Fixed(f64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pe {
    /// Cada estado de oxidación es independiente.
    #[default]
    Off,
    Fixed(f64),
    /// Se calcula con el balance de electrones.
    Balance,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gas {
    pub name: String,
    /// Presión parcial en bar: la mantenida, si es abierto, o la inicial.
    pub pressure: f64,
    /// Litros de fase gas por kg de agua; `None` si el sistema es abierto.
    #[serde(default)]
    pub volume: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Solids {
    /// No precipita nada; se avisa de lo que precipitaría.
    #[default]
    None,
    All,
    List(Vec<String>),
}

/// Especie o sólido propio.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Custom {
    /// Especie que define la reacción; debe aparecer en ella con coeficiente 1.
    pub name: String,
    /// Reacción, como `Cu+2 + 4 NH3 = Cu(NH3)4+2`.
    pub reaction: String,
    /// log K de la reacción tal como está escrita, a 25 °C e I = 0.
    pub log_k: f64,
    #[serde(default)]
    pub delta_h: Option<f64>,
    #[serde(default)]
    pub solid: bool,
    /// Fuente de la constante. Es obligatoria.
    pub source: String,
}

/// Cambio que prueba un ajuste en un log K.
#[derive(Clone, Debug, PartialEq)]
pub struct Shift {
    pub name: String,
    /// Es una fase: hay especies disueltas y sólidos con el mismo nombre.
    pub phase: bool,
    pub by: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct System {
    pub inputs: Vec<Input>,
    pub ph: Ph,
    pub pe: Pe,
    /// Elementos cuyos estados de oxidación están en equilibrio entre sí.
    pub coupled: Vec<String>,
    /// Especies maestras con log de actividad fijo.
    pub fixed: Vec<Input>,
    pub gases: Vec<Gas>,
    pub solids: Solids,
    pub celsius: f64,
    pub activity: Activity,
    /// Fuerza iónica impuesta; `None` la calcula.
    pub ionic: Option<f64>,
    pub custom: Vec<Custom>,
    /// Especies de la base que no se tienen en cuenta.
    pub excluded: Vec<String>,
    /// Lo que un ajuste suma al log K de una especie o fase.
    #[serde(skip)]
    pub shifts: Vec<Shift>,
}

impl Default for System {
    fn default() -> System {
        System {
            inputs: Vec::new(),
            ph: Ph::Balance,
            pe: Pe::Off,
            coupled: Vec::new(),
            fixed: Vec::new(),
            gases: Vec::new(),
            solids: Solids::None,
            celsius: 25.0,
            activity: Activity::Davies,
            ionic: None,
            custom: Vec::new(),
            excluded: Vec::new(),
            shifts: Vec::new(),
        }
    }
}

impl System {
    pub fn with(inputs: &[(&str, f64)]) -> System {
        System {
            inputs: inputs
                .iter()
                .map(|(n, t)| Input {
                    name: (*n).into(),
                    total: *t,
                })
                .collect(),
            ..Default::default()
        }
    }
}
