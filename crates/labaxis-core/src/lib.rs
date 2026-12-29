//! Documento de LabAxis, órdenes reversibles, cálculo por partes, proyectos,
//! gráficas y exportación.

pub mod calc;
pub mod document;
pub mod examples;
pub mod import;
pub mod jobs;
pub mod plot;
pub mod project;
pub mod report;
pub mod scene;
pub mod session;
pub mod svg;
pub mod table;

pub use document::{Document, Module};
pub use jobs::{Job, Outcome};
pub use labaxis_chem::{pretty, Lang, Msg};
pub use session::{Command, Session};
