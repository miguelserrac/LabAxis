//! Contenido de un proyecto.

use labaxis_chem::{units::Amount, Lang, Msg};
use labaxis_solve::{
    diagram::Diagram,
    fitting::{Experiment, KineticParam, TitrationData},
    kinetics::Kinetics,
    pourbaix::Pourbaix,
    system::System,
    thermo::VantHoff,
    titration::Titration,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Pestaña de la barra superior.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Module {
    #[default]
    Equilibrium,
    Diagrams,
    Titration,
    Kinetics,
    Thermo,
    Calc,
}

impl Module {
    pub const ALL: [Module; 6] = [
        Module::Equilibrium,
        Module::Diagrams,
        Module::Titration,
        Module::Kinetics,
        Module::Thermo,
        Module::Calc,
    ];

    pub fn name(self, l: Lang) -> &'static str {
        match self {
            Module::Equilibrium => l.t("Equilibrio", "Equilibrium"),
            Module::Diagrams => l.t("Diagramas", "Diagrams"),
            Module::Titration => l.t("Valoración", "Titration"),
            Module::Kinetics => l.t("Cinética", "Kinetics"),
            Module::Thermo => l.t("Termoquímica", "Thermochemistry"),
            Module::Calc => l.t("Cálculos", "Calculations"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagramKind {
    #[default]
    Curves,
    Pourbaix,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diagrams {
    pub kind: DiagramKind,
    pub curves: Diagram,
    pub pourbaix: Pourbaix,
}

/// Panel que acompaña a la curva de valoración.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Companion {
    None,
    #[default]
    Derivative,
    Gran,
    /// Molalidades de las especies.
    Species,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TitrationSection {
    pub setup: Titration,
    pub data: TitrationData,
    pub companion: Companion,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KineticsSection {
    pub setup: Kinetics,
    pub data: Vec<Experiment>,
    pub params: Vec<KineticParam>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThermoKind {
    /// ΔH°, ΔS° y ΔG° de una reacción.
    #[default]
    Reaction,
    /// K frente a la temperatura.
    Curve,
    /// ΔH° y ΔS° a partir de K(T).
    Fit,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThermoSection {
    pub kind: ThermoKind,
    pub equation: String,
    pub curve: VantHoff,
    /// Temperatura en °C y log K.
    pub data: Vec<[f64; 2]>,
    pub with_dcp: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalcKind {
    #[default]
    MolarMass,
    Balance,
    Yield,
    Solution,
    Dilution,
    Serial,
}

/// Cantidad de un reactivo; `None` si está en exceso.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Quantity {
    pub amount: Option<Amount>,
}

/// Disolución que se quiere preparar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preparation {
    pub formula: String,
    /// mol/L
    pub molarity: f64,
    /// mL
    pub volume: f64,
    /// Parte de un reactivo líquido concentrado en vez de un sólido.
    pub liquid: bool,
    /// Riqueza en masa, en %.
    pub purity: f64,
    /// g/mL, solo en líquidos.
    pub density: f64,
}

impl Default for Preparation {
    fn default() -> Preparation {
        Preparation {
            formula: "NaCl".into(),
            molarity: 0.1,
            volume: 250.0,
            liquid: false,
            purity: 100.0,
            density: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalcSection {
    pub kind: CalcKind,
    pub formula: String,
    pub equation: String,
    /// Completa la ecuación con H2O, H+ y OH− o electrones.
    pub complete: bool,
    pub quantities: Vec<Quantity>,
    /// Gramos obtenidos del primer producto.
    pub obtained: Option<f64>,
    pub preparation: Preparation,
    /// Concentración inicial en mol/L.
    pub stock: f64,
    pub molarity: f64,
    /// mL
    pub volume: f64,
    pub factor: f64,
    pub steps: usize,
}

impl Default for CalcSection {
    fn default() -> CalcSection {
        CalcSection {
            kind: CalcKind::MolarMass,
            formula: "CuSO4·5H2O".into(),
            equation: "Fe + O2 -> Fe2O3".into(),
            complete: false,
            quantities: Vec::new(),
            obtained: None,
            preparation: Preparation::default(),
            stock: 1.0,
            molarity: 0.1,
            volume: 100.0,
            factor: 10.0,
            steps: 5,
        }
    }
}

/// Encuadre y leyenda de la gráfica de un módulo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlotView {
    /// `None` encuadra los datos.
    pub x: Option<[f64; 2]>,
    pub y: Option<[f64; 2]>,
    /// Series ocultas, por su nombre.
    pub hidden: Vec<String>,
    pub legend: bool,
}

impl Default for PlotView {
    fn default() -> PlotView {
        PlotView {
            x: None,
            y: None,
            hidden: Vec::new(),
            legend: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Document {
    pub title: String,
    pub notes: String,
    pub module: Module,
    /// Disolución que comparten equilibrio, diagramas y valoraciones.
    pub system: System,
    pub diagrams: Diagrams,
    pub titration: TitrationSection,
    pub kinetics: KineticsSection,
    pub thermo: ThermoSection,
    pub calc: CalcSection,
    pub views: BTreeMap<Module, PlotView>,
}

const MAX_ROWS: usize = 200;
/// Caracteres del título, las notas y los demás textos.
pub const MAX_TITLE: usize = 200;
pub const MAX_NOTES: usize = 20_000;
pub const MAX_TEXT: usize = 2000;
/// Datos experimentales que admite un proyecto en cada tabla.
pub const MAX_DATA: usize = 20_000;

impl Document {
    pub fn view(&self, m: Module) -> PlotView {
        self.views.get(&m).cloned().unwrap_or_default()
    }

    /// Rechaza lo que ninguna orden de la aplicación produciría.
    pub fn validate(&self) -> Result<(), Msg> {
        let bad = |es: &str, en: &str| Err(Msg::new("project", es, en));
        let s = &self.system;
        let rows = [
            s.inputs.len(),
            s.gases.len(),
            s.custom.len(),
            s.fixed.len(),
            s.excluded.len(),
            self.titration.setup.titrant.len(),
            self.kinetics.setup.rates.len(),
            self.kinetics.setup.initial.len(),
            self.kinetics.params.len(),
            self.titration.data.params.len(),
            self.calc.quantities.len(),
        ];
        if rows.iter().any(|n| *n > MAX_ROWS) {
            return bad(
                "El proyecto tiene demasiadas filas en una tabla (máximo 200).",
                "The project has too many rows in a table (maximum 200).",
            );
        }
        let d = &self.titration.data;
        let kinetic: usize = self
            .kinetics
            .data
            .iter()
            .map(|e| e.t.len() * e.series.len().max(1))
            .sum();
        if d.v.len() > MAX_DATA || kinetic > MAX_DATA || self.thermo.data.len() > MAX_DATA {
            return bad(
                "El proyecto tiene demasiados datos experimentales (máximo 20 000).",
                "The project has too many experimental data (maximum 20,000).",
            );
        }
        let aligned = d.v.len() == d.y.len()
            && self
                .kinetics
                .data
                .iter()
                .all(|e| e.series.iter().all(|s| s.y.len() == e.t.len()));
        if !aligned {
            return bad(
                "Las columnas de datos del proyecto no tienen la misma longitud.",
                "The data columns of the project have different lengths.",
            );
        }
        let long = |t: &str, max: usize| t.len() > max && t.chars().count() > max;
        let texts = (s.inputs.iter().chain(&s.fixed).map(|i| &i.name))
            .chain(s.gases.iter().map(|g| &g.name))
            .chain(&s.excluded)
            .chain(
                s.custom
                    .iter()
                    .flat_map(|c| [&c.name, &c.reaction, &c.source]),
            )
            .chain(self.titration.setup.titrant.iter().map(|i| &i.name))
            .chain(self.kinetics.data.iter().map(|e| &e.name))
            .chain((self.kinetics.data.iter()).flat_map(|e| e.series.iter().map(|s| &s.species)))
            .chain([
                &self.thermo.equation,
                &self.calc.formula,
                &self.calc.equation,
            ]);
        if long(&self.title, MAX_TITLE)
            || long(&self.notes, MAX_NOTES)
            || texts.into_iter().any(|t| long(t, MAX_TEXT))
        {
            return bad(
                "Un texto del proyecto es demasiado largo: el título admite 200 caracteres, las notas 20 000 y los demás 2000.",
                "A text of the project is too long: the title takes 200 characters, the notes 20,000 and the others 2000.",
            );
        }
        if self.kinetics.setup.reactions.len() > 20_000 {
            return bad(
                "El mecanismo es demasiado largo.",
                "The mechanism is too long.",
            );
        }
        Ok(())
    }
}
