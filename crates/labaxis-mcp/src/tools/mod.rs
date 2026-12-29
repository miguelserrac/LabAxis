//! Herramientas del servidor: catálogo, argumentos y ejecución.
//!
//! Las descripciones, los avisos y los errores que ve el cliente están en
//! inglés.

mod batch;
mod calc;
mod data;
mod equilibrium;
mod fit;
mod kinetics;
mod lookup;
mod project;
mod show;
mod system;
mod thermo;
mod titration;
mod view;

use crate::{
    host::Host,
    hub::{Hub, LogEntry, Request},
    Control,
};
use labaxis_core::{
    jobs::{self, Job, Results, Slot},
    Command, Document, Lang, Module, Msg,
};
use labaxis_solve::report::Status;
use schemars::{generate::SchemaSettings, JsonSchema};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Map, Value};
use show::{answer, page, Page};
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

/// Tiempo de cálculo por llamada.
pub const TIMEOUT: Duration = Duration::from_secs(60);
/// Bytes de un mensaje de error.
const MAX_ERROR: usize = 16_000;

/// Lo que tiene a mano una herramienta.
pub struct Ctx {
    pub hub: Arc<Hub>,
    pub host: Arc<dyn Host>,
    /// Carpetas permitidas; vacío admite cualquier ruta local.
    pub folders: Vec<PathBuf>,
    pub ctl: Control,
    /// Proyecto que estaba abierto al empezar.
    session: u64,
}

impl Ctx {
    pub fn new(hub: Arc<Hub>, host: Arc<dyn Host>, folders: Vec<PathBuf>, ctl: Control) -> Ctx {
        let session = hub.session.lock().id();
        Ctx {
            hub,
            host,
            folders,
            ctl,
            session,
        }
    }
}

/// Resultado de una llamada.
#[derive(Debug, Default)]
pub struct Out {
    pub value: Value,
    /// Resumen para el registro de la ventana.
    pub detail: String,
    /// Imagen PNG adjunta.
    pub image: Option<Vec<u8>>,
}

impl Out {
    fn new(value: Value, detail: impl Into<String>) -> Out {
        Out {
            value,
            detail: detail.into(),
            image: None,
        }
    }
}

pub type Res = Result<Out, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// No cambia nada.
    Read,
    /// Cambia el documento o lo que se mira; se puede deshacer.
    Edit,
    /// Escribe archivos o sustituye el proyecto.
    Files,
}

type Run = Box<dyn Fn(&Ctx, Value) -> Res + Send + Sync>;

pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub effect: Effect,
    pub schema: Arc<Map<String, Value>>,
    run: Run,
}

fn tool<A: DeserializeOwned + JsonSchema + 'static>(
    name: &'static str,
    title: &'static str,
    effect: Effect,
    description: &'static str,
    f: fn(&Ctx, A) -> Res,
) -> Tool {
    let g = SchemaSettings::draft2020_12()
        .with(|s| {
            s.inline_subschemas = true;
            s.meta_schema = None;
        })
        .into_generator();
    let mut schema = match serde_json::to_value(g.into_root_schema_for::<A>()) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    };
    schema.remove("title");
    schema.remove("description");
    schema.insert("additionalProperties".into(), Value::Bool(false));
    schema
        .entry("properties")
        .or_insert_with(|| Value::Object(Map::new()));
    let known: Vec<String> = schema["properties"]
        .as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    Tool {
        name,
        title,
        description,
        effect,
        schema: Arc::new(schema),
        run: Box::new(move |c, v| {
            // Un nombre mal escrito no debe pasar inadvertido.
            if let Some(k) = v
                .as_object()
                .and_then(|m| m.keys().find(|k| !known.contains(k)))
            {
                let valid = if known.is_empty() {
                    "This tool takes no arguments.".to_owned()
                } else {
                    format!("Valid arguments: {}.", known.join(", "))
                };
                return Err(format!("Unknown argument \"{k}\". {valid}"));
            }
            let a = serde_json::from_value(v).map_err(|e| format!("Invalid arguments: {e}"))?;
            f(c, a)
        }),
    }
}

/// Herramientas en el orden en que se anuncian.
pub fn catalog() -> &'static [Tool] {
    static ALL: OnceLock<Vec<Tool>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut v = project::tools();
        v.extend(batch::tools());
        v.extend(lookup::tools());
        v.extend(system::tools());
        v.extend(equilibrium::tools());
        v.extend(titration::tools());
        v.extend(kinetics::tools());
        v.extend(thermo::tools());
        v.extend(calc::tools());
        v.extend(view::tools());
        v.extend(data::tools());
        v
    })
}

/// Ejecuta una herramienta y la anota en el registro de la ventana.
pub fn call(c: &Ctx, t: &Tool, args: Value) -> Res {
    let start = Instant::now();
    let (before, step) = {
        let s = c.hub.session.lock();
        (s.doc().clone(), s.last_step())
    };
    // Un fallo interno no debe cerrar el servidor ni la ventana.
    let mut r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (t.run)(c, args)))
        .unwrap_or_else(|_| Err("Internal error while running the tool.".into()));
    if let Ok(o) = &mut r {
        complete(&mut o.value);
    }
    if let Err(e) = &mut r {
        // Puede repetir un argumento de varios megas.
        if e.len() > MAX_ERROR {
            *e = short(e, MAX_ERROR / 4) + "…";
        }
    }
    let detail = match &r {
        Ok(o) => &o.detail,
        Err(e) => e,
    };
    let detail = short(detail, 500);
    if r.is_ok() {
        let s = c.hub.session.lock();
        if !Arc::ptr_eq(s.doc(), &before) {
            let sep = if detail.is_empty() { "" } else { " · " };
            // Solo se ofrece deshacer un paso de esta llamada.
            let own = t.name == "redo" || s.can_undo().is_some_and(|m| m.code == "mcp");
            let step = s.last_step().filter(|x| own && Some(*x) > step);
            drop(s);
            c.hub.ask(Request::Notice {
                text: format!("{}{sep}{}", t.name, short(&detail, 80)),
                step,
            });
        }
    }
    c.hub.record(LogEntry {
        time: utc(),
        tool: t.name.into(),
        detail,
        ok: r.is_ok(),
        ms: start.elapsed().as_millis() as u64,
    });
    (c.hub.repaint)();
    r
}

fn short(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Toda respuesta lleva estado, avisos y constantes, aunque no calcule nada.
fn complete(v: &mut Value) {
    if let Value::Object(m) = v {
        m.entry("status").or_insert_with(|| "not_applicable".into());
        m.entry("warnings").or_insert_with(|| json!([]));
        m.entry("notes").or_insert_with(|| json!([]));
        m.entry("constants").or_insert_with(|| json!([]));
    }
}

/// Hora UTC, `HH:MM:SS`.
fn utc() -> String {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("{:02}:{:02}:{:02}", s / 3600 % 24, s / 60 % 60, s % 60)
}

// Los comentarios `///` de los tipos de argumentos llegan al cliente en el
// esquema: van en inglés.

#[derive(Deserialize, JsonSchema)]
struct NoArgs {}

// Número o palabra, como un pH fijo o `"balance"`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
enum Level {
    Value(f64),
    Word(String),
}

// Sustancia con su concentración.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Amount {
    /// Exact name of a reagent, master species or species, such as "CH3COOH", "Ca+2" or "PO4-3".
    name: String,
    /// Total concentration in mol/L (used as mol per kg of water).
    concentration_mol_l: f64,
}

fn en(m: &Msg) -> String {
    m.text(Lang::En).to_owned()
}

fn fail(m: Msg) -> String {
    en(&m)
}

/// Copia del documento sobre la que trabaja una herramienta.
fn current(c: &Ctx) -> Arc<Document> {
    c.hub.session.lock().doc().clone()
}

/// Órdenes que llevan de un documento a otro.
fn changes(a: &Document, b: &Document) -> Vec<Command> {
    let mut v = Vec::new();
    if a.title != b.title {
        v.push(Command::Title(b.title.clone()));
    }
    if a.notes != b.notes {
        v.push(Command::Notes(b.notes.clone()));
    }
    if a.system != b.system {
        v.push(Command::System(b.system.clone()));
    }
    if a.diagrams != b.diagrams {
        v.push(Command::Diagrams(b.diagrams.clone()));
    }
    if a.titration != b.titration {
        v.push(Command::Titration(b.titration.clone()));
    }
    if a.kinetics != b.kinetics {
        v.push(Command::Kinetics(b.kinetics.clone()));
    }
    if a.thermo != b.thermo {
        v.push(Command::Thermo(b.thermo.clone()));
    }
    if a.calc != b.calc {
        v.push(Command::Calc(b.calc.clone()));
    }
    for m in Module::ALL {
        if a.view(m) != b.view(m) {
            v.push(Command::View(m, b.view(m)));
        }
    }
    if a.module != b.module {
        v.push(Command::Module(b.module));
    }
    v
}

/// Algo de lo que depende una orden ha cambiado entre `a` y `now`.
fn outdated(c: &Command, a: &Document, now: &Document) -> bool {
    let solution = a.system != now.system;
    match c {
        Command::Title(_) => a.title != now.title,
        Command::Notes(_) => a.notes != now.notes,
        Command::System(_) => solution,
        Command::Diagrams(_) => solution || a.diagrams != now.diagrams,
        Command::Titration(_) => solution || a.titration != now.titration,
        Command::Kinetics(_) => a.kinetics != now.kinetics,
        Command::Thermo(_) => a.thermo != now.thermo,
        Command::Calc(_) => a.calc != now.calc,
        _ => false,
    }
}

const CONFLICT: &str = "The user changed the project while the tool was working. Nothing was \
                        changed: read it again with get_project and repeat the call.";

/// Lleva los cambios a la sesión en un solo paso de deshacer. Solo se tocan
/// las partes que cambia la herramienta, y nunca encima de algo más reciente.
fn commit(c: &Ctx, tool: &str, a: &Document, b: &Document) -> Result<(), String> {
    b.validate().map_err(fail)?;
    if c.ctl.is_cancelled() {
        return Err(stopped(&c.ctl));
    }
    let list = changes(a, b);
    if !list.is_empty() {
        let mut s = c.hub.session.lock();
        if s.id() != c.session || list.iter().any(|x| outdated(x, a, s.doc())) {
            return Err(CONFLICT.into());
        }
        s.seal();
        s.execute(Command::Batch(list), label(tool));
        s.seal();
    }
    Ok(())
}

/// Etiqueta de un cambio en el historial.
fn label(tool: &str) -> Msg {
    let t = format!("MCP: {tool}");
    Msg::new("mcp", t.clone(), t)
}

fn stopped(ctl: &Control) -> String {
    if ctl.is_late() {
        format!(
            "The calculation took longer than {} s and was stopped. Nothing was changed. Ask for \
             fewer points or a lower resolution.",
            TIMEOUT.as_secs()
        )
    } else {
        "The calculation was cancelled. Nothing was changed.".into()
    }
}

fn run(c: &Ctx, jobs: Vec<Job>) -> Result<Results, String> {
    let ctl = c.ctl.limited(TIMEOUT);
    let mut r = Results::new();
    for j in jobs {
        let o = c.hub.cached(&j).unwrap_or_else(|| {
            let o = Arc::new(j.run(&|| ctl.is_cancelled()));
            c.hub.store(j.clone(), o.clone());
            o
        });
        if o.is_cancelled() {
            return Err(stopped(&ctl));
        }
        r.insert(j.slot(), o);
    }
    Ok(r)
}

/// Resultados de un módulo.
fn solve(c: &Ctx, d: &Document, m: Module) -> Result<Results, String> {
    run(c, Job::of(d, m))
}

/// Solo uno de los resultados de un módulo.
fn solve_one(c: &Ctx, d: &Document, m: Module, slot: Slot) -> Result<Results, String> {
    let list = Job::of(d, m).into_iter().filter(|j| j.slot() == slot);
    run(c, list.collect())
}

fn is_solved(r: &Results) -> bool {
    r.values().all(|o| o.status() != Status::NoSolution)
}

/// Calcula sobre la copia y dice si hay resultado. Con él, y con la respuesta ya
/// escrita, la herramienta lleva el cambio a la ventana con `commit`; sin
/// solución, el proyecto queda como estaba y la respuesta lo dice.
fn propose(c: &Ctx, b: &Document, slot: Slot) -> Result<(Results, bool), String> {
    b.validate().map_err(fail)?;
    let r = solve_one(c, b, b.module, slot)?;
    let good = is_solved(&r);
    Ok((r, good))
}

/// Respuesta de una herramienta que ya ha cambiado lo que se ve: si el cálculo
/// no termina, el cambio sigue hecho y se dice.
fn changed(c: &Ctx, data: impl FnOnce(&Document) -> Value) -> Value {
    let d = current(c);
    match solve(c, &d, d.module) {
        Ok(r) => answer(&r, data(&d)),
        Err(_) => {
            let mut v = answer(&Results::new(), data(&d));
            v["status"] = "warnings".into();
            v["warnings"] = json!([{
                "code": "not_calculated",
                "text": "The change was made, but the calculation of the module in view was \
                         cancelled or took too long, so there are no results.",
            }]);
            v
        }
    }
}

/// Estado del módulo que se ve en la ventana.
fn visible(c: &Ctx) -> Result<(Arc<Document>, Results), String> {
    let d = current(c);
    let r = solve(c, &d, d.module)?;
    Ok((d, r))
}

/// Estado de unos resultados, para el registro.
fn word(r: &Results) -> &'static str {
    match jobs::status(r) {
        Some(Status::Verified) => "verified",
        Some(Status::Warnings) => "warnings",
        Some(Status::NoSolution) => "no_solution",
        None => "not_applicable",
    }
}

fn module_name(m: Module) -> Value {
    serde_json::to_value(m).unwrap_or_default()
}

// Pestaña de la ventana.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum ModuleArg {
    Equilibrium,
    Diagrams,
    Titration,
    Kinetics,
    Thermo,
    Calc,
}

impl From<ModuleArg> for Module {
    fn from(m: ModuleArg) -> Module {
        match m {
            ModuleArg::Equilibrium => Module::Equilibrium,
            ModuleArg::Diagrams => Module::Diagrams,
            ModuleArg::Titration => Module::Titration,
            ModuleArg::Kinetics => Module::Kinetics,
            ModuleArg::Thermo => Module::Thermo,
            ModuleArg::Calc => Module::Calc,
        }
    }
}
