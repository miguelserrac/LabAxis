//! Varias llamadas en un solo paso de deshacer.

use super::*;
use labaxis_core::Session;

pub fn tools() -> Vec<Tool> {
    vec![tool(
        "batch",
        "Run several tools",
        Effect::Edit,
        "Run several tools in order as a single undo step. If one fails, or has no solution, \
         nothing changes. Not allowed inside: batch, undo, redo, capture_view and the tools that \
         open, save or export files. Example: [{\"tool\": \"define_system\", \"arguments\": \
         {\"substances\": [{\"name\": \"CH3COOH\", \"concentration_mol_l\": 0.1}]}}, {\"tool\": \
         \"simulate_titration\", \"arguments\": {\"titrant\": [{\"name\": \"NaOH\", \
         \"concentration_mol_l\": 0.1}]}}].",
        batch,
    )]
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Call {
    /// Name of the tool.
    tool: String,
    /// Its arguments, as when it is called on its own.
    #[serde(default)]
    #[schemars(schema_with = "any_object")]
    arguments: Map<String, Value>,
}

fn any_object(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({ "type": "object" })
}

#[derive(Deserialize, JsonSchema)]
struct BatchArgs {
    /// One to thirty calls.
    #[schemars(length(min = 1, max = 30))]
    calls: Vec<Call>,
}

fn batch(c: &Ctx, a: BatchArgs) -> Res {
    if !(1..=30).contains(&a.calls.len()) {
        return Err("calls must have 1 to 30 entries.".into());
    }
    let mut tools = Vec::new();
    for (k, call) in a.calls.iter().enumerate() {
        let t = catalog()
            .iter()
            .find(|t| t.name == call.tool)
            .ok_or_else(|| format!("Call {}: unknown tool \"{}\".", k + 1, call.tool))?;
        let banned = ["batch", "undo", "redo", "capture_view"].contains(&t.name);
        if banned || t.effect == Effect::Files {
            return Err(format!(
                "Call {}: {} cannot run inside a batch.",
                k + 1,
                t.name
            ));
        }
        tools.push(t);
    }
    // Trabaja sobre una copia y solo al final toca la sesión de verdad.
    let old = current(c);
    let hub = Hub::new(Arc::new(|| {}));
    *hub.session.lock() = Session::new((*old).clone());
    // El límite de tiempo es para el conjunto.
    let ctl = c.ctl.limited(TIMEOUT);
    let inner = Ctx::new(Arc::new(hub), c.host.clone(), c.folders.clone(), ctl);
    let mut results: Vec<Value> = Vec::new();
    for (k, (t, call)) in tools.iter().zip(&a.calls).enumerate() {
        let wrong = |e: &str| format!("Call {} ({}): {e} Nothing was changed.", k + 1, t.name);
        if inner.ctl.is_cancelled() {
            return Err(stopped(&inner.ctl));
        }
        let o = (t.run)(&inner, Value::Object(call.arguments.clone())).map_err(|e| wrong(&e))?;
        let mut v = o.value;
        if v["status"] == "no_solution" {
            let why = v["warnings"][0]["text"].as_str().unwrap_or_default();
            return Err(wrong(&format!("no solution. {why}")));
        }
        complete(&mut v);
        results.push(v);
    }
    let new = current(&inner);
    commit(c, "batch", &old, &new)?;
    // Lo ya calculado sirve para la ventana.
    for j in Module::ALL.into_iter().flat_map(|m| Job::of(&new, m)) {
        if let Some(o) = inner.hub.cached(&j) {
            c.hub.store(j, o);
        }
    }
    let worst = if results.iter().any(|v| v["status"] == "warnings") {
        "warnings"
    } else if results.iter().any(|v| v["status"] == "verified") {
        "verified"
    } else {
        "not_applicable"
    };
    let names: Vec<&str> = tools.iter().map(|t| t.name).collect();
    Ok(Out::new(
        json!({ "status": worst, "results": results }),
        names.join(", "),
    ))
}
