//! Protocolo de extremo a extremo: HTTP, puente stdio, herramientas, seguridad
//! y límites.

use labaxis_core::{
    examples,
    jobs::{self, Results, Slot},
    project, table, Command, Document, Lang, Module, Msg, Outcome, Session,
};
use labaxis_mcp::{
    tools::{self, Ctx, Effect},
    Control, Host, Hub, McpConfig, McpServer, Request, ServerState, Shot,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, Stdio},
    sync::{mpsc, Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// Aplicación mínima: no dibuja, pero deja ver lo que se le pide.
struct Plain;

impl Host for Plain {
    fn png(
        &self,
        d: &Document,
        m: Module,
        r: &Results,
        s: &Shot,
    ) -> Result<(Vec<u8>, [u32; 2]), String> {
        assert!(!r.is_empty(), "sin resultados de {m:?}");
        let k = |n: u32| (n as f32 * s.scale) as u32;
        let text = format!("png {m:?} {:?}", d.diagrams.kind);
        Ok((text.into_bytes(), s.size.map(k)))
    }
    fn svg(&self, _: &Document, m: Module, _: &Results, _: &Shot) -> Result<String, String> {
        match m {
            Module::Calc => Err("This module has no plot.".into()),
            _ => Ok("<svg/>".into()),
        }
    }
    fn report(&self, _: &Document, m: Module, _: &Results, l: Option<Lang>) -> String {
        format!("<html>{m:?} {l:?}</html>")
    }
    fn lang(&self) -> Lang {
        Lang::En
    }
}

struct Rig {
    hub: Arc<Hub>,
    server: McpServer,
    agent: ureq::Agent,
    called: Mutex<BTreeSet<String>>,
}

fn start(cfg: McpConfig) -> Rig {
    let hub = Arc::new(Hub::new(Arc::new(|| {})));
    let cfg = McpConfig { port: 0, ..cfg };
    let server = McpServer::start(&cfg, hub.clone(), Arc::new(Plain)).unwrap();
    rig(server, hub)
}

fn rig(server: McpServer, hub: Arc<Hub>) -> Rig {
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .http_status_as_error(false)
        .build()
        .into();
    Rig {
        hub,
        server,
        agent,
        called: Mutex::default(),
    }
}

impl Rig {
    fn post(&self, body: &str, headers: &[(&str, &str)]) -> (u16, String) {
        let mut r = self
            .agent
            .post(format!("http://{}/mcp", self.server.addr()))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");
        for (k, v) in headers {
            r = r.header(*k, *v);
        }
        let mut r = r.send(body).unwrap();
        let text = r.body_mut().read_to_string().unwrap_or_default();
        (r.status().as_u16(), text)
    }

    fn rpc(&self, method: &str, params: Value) -> Value {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let (code, text) = self.post(&body.to_string(), &[]);
        assert_eq!(code, 200, "{text}");
        serde_json::from_str(&text).unwrap()
    }

    fn call(&self, tool: &str, args: Value) -> Result<Value, String> {
        let v = self.rpc("tools/call", json!({ "name": tool, "arguments": args }));
        let r = &v["result"];
        assert!(r.is_object(), "{v}");
        if r["isError"] == true {
            return Err(r["content"][0]["text"].as_str().unwrap().to_owned());
        }
        let v = r["structuredContent"].clone();
        for k in ["warnings", "notes", "constants"] {
            assert!(v[k].is_array(), "{tool}: {k}");
        }
        assert!(v["status"].is_string(), "{tool}");
        let text = v.to_string();
        assert!(
            !text.contains(['á', 'é', 'í', 'ó', 'ú', 'ñ']),
            "{tool}: {text}"
        );
        self.called.lock().unwrap().insert(tool.to_owned());
        Ok(v)
    }

    fn ok(&self, tool: &str, args: Value) -> Value {
        self.call(tool, args)
            .unwrap_or_else(|e| panic!("{tool}: {e}"))
    }

    fn bad(&self, tool: &str, args: Value) -> String {
        match self.call(tool, args) {
            Err(e) => e,
            Ok(v) => panic!("{tool}: {v}"),
        }
    }

    fn doc(&self) -> Arc<Document> {
        self.hub.session.lock().doc().clone()
    }

    fn results(&self) -> Results {
        let d = self.doc();
        self.hub.solve(&d, d.module, &|| false)
    }
}

fn close(v: &Value, x: f64, tol: f64) {
    let y = v.as_f64().unwrap_or(f64::NAN);
    assert!((y - x).abs() <= tol, "{v} != {x}");
}

fn len(v: &Value) -> usize {
    v.as_array().unwrap_or_else(|| panic!("{v}")).len()
}

fn acetic() -> Value {
    json!({ "substances": [{ "name": "CH3COOH", "concentration_mol_l": 0.1 }] })
}

fn soda() -> Value {
    json!([{ "name": "NaOH", "concentration_mol_l": 0.1 }])
}

const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

fn hello() -> Value {
    json!({
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": { "name": "test", "version": "1" },
    })
}

/// Catálogo acordado.
const NAMES: [&str; 36] = [
    "get_project",
    "new_project",
    "open_project",
    "save_project",
    "load_example",
    "batch",
    "undo",
    "redo",
    "search_species",
    "get_reaction",
    "get_provenance",
    "define_system",
    "update_system",
    "add_custom_reaction",
    "solve_equilibrium",
    "speciation_diagram",
    "pourbaix_diagram",
    "simulate_titration",
    "fit_titration",
    "define_kinetics",
    "simulate_kinetics",
    "fit_kinetics",
    "reaction_thermo",
    "vant_hoff",
    "molar_mass",
    "balance_equation",
    "reaction_yield",
    "prepare_solution",
    "dilution",
    "show_plot",
    "set_axes",
    "capture_view",
    "import_data",
    "export_data",
    "export_plot",
    "export_report",
];

#[test]
fn handshake_and_catalog() {
    let r = start(McpConfig::default());
    let v = r.rpc("initialize", hello());
    assert_eq!(v["result"]["serverInfo"]["name"], "labaxis");
    assert_eq!(v["result"]["protocolVersion"], "2025-06-18");
    let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    assert_eq!(r.post(note, &[]).0, 202);
    let v = r.rpc("tools/list", json!({}));
    let tools = v["result"]["tools"].as_array().unwrap();
    let names: BTreeSet<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(tools.len(), 36);
    assert_eq!(names, NAMES.into_iter().collect());
    let of = |n: &str| tools.iter().find(|t| t["name"] == n).unwrap();
    assert_eq!(of("get_project")["annotations"]["readOnlyHint"], true);
    assert_eq!(of("define_system")["annotations"]["readOnlyHint"], false);
    assert_eq!(of("save_project")["annotations"]["destructiveHint"], true);
    assert_eq!(of("dilution")["inputSchema"]["additionalProperties"], false);
    // Los clientes leen los esquemas en inglés.
    let spanish = |c: char| "áéíóúñÁÉÍÓÚÑ¿¡".contains(c);
    let text = v["result"].to_string();
    for w in [" de ", " la ", " una ", " con ", " que "] {
        assert!(!text.contains(w), "{w}: {text}");
    }
    assert!(!text.contains(spanish), "{text}");
    let v = r.rpc("tools/call", json!({ "name": "nope", "arguments": {} }));
    assert!(v["error"]["message"].as_str().unwrap().contains("nope"));
    assert_ne!(r.post("{", &[]).0, 200);
}

#[test]
fn only_local_and_authorized_requests() {
    let r = start(McpConfig {
        token: "secreto".into(),
        ..Default::default()
    });
    let key = ("Authorization", "Bearer secreto");
    assert_eq!(r.post(PING, &[]).0, 401);
    assert_eq!(r.post(PING, &[("Authorization", "Bearer otro")]).0, 401);
    assert_eq!(r.post(PING, &[key]).0, 200);
    let origin = |o| r.post(PING, &[key, ("Origin", o)]).0;
    assert_eq!(origin("https://evil.example"), 403);
    assert_eq!(origin("null"), 403);
    assert_eq!(origin("http://localhost:3000"), 200);
    assert_eq!(r.post(PING, &[key, ("Host", "evil.example")]).0, 403);
    let big = format!("{{\"x\":\"{}\"}}", "a".repeat(5 << 20));
    // El servidor puede cortar la conexión antes de recibirlo entero.
    let sent = r
        .agent
        .post(format!("http://{}/mcp", r.server.addr()))
        .header("Authorization", "Bearer secreto")
        .send(&big);
    assert!(sent.map_or(true, |s| s.status().as_u16() == 413));
    assert_eq!(r.post(PING, &[key]).0, 200);
}

/// Usa todas las herramientas. Falla si queda alguna del catálogo sin probar.
#[test]
fn every_tool_runs() {
    let dir = tempfile::tempdir().unwrap();
    let path = |n: &str| dir.path().join(n).to_str().unwrap().to_owned();
    let r = start(McpConfig::default());

    let v = r.ok("load_example", json!({}));
    assert_eq!(len(&v["examples"]), examples::all().len());
    let v = r.ok("load_example", json!({ "id": "calcite_air" }));
    assert_eq!(v["module"], "equilibrium");
    let v = r.ok("new_project", json!({}));
    assert!(v["file"].is_null());

    let v = r.ok("search_species", json!({ "query": "acetic" }));
    assert_eq!(v["reagents"][0]["name"], "CH3COOH", "{v}");
    assert_eq!(v["status"], "not_applicable");
    let v = r.ok("search_species", json!({ "query": "calcite" }));
    assert_eq!(v["species"][0]["name"], "Calcite");
    let v = r.ok(
        "get_reaction",
        json!({ "name": "Calcite", "temperature_c": 40 }),
    );
    let c = &v["constants"][0];
    assert_eq!(c["kind"], "solid");
    close(
        &c["log_k_25c_i0"],
        labaxis_data::base().phase("Calcite").unwrap().log_k,
        1e-6,
    );
    assert!(v["log_k_at_temperature"].is_f64(), "{v}");
    let v = r.ok("get_provenance", json!({ "name": "Calcite" }));
    assert_eq!(v["database"]["sha256"].as_str().unwrap().len(), 64);

    let v = r.ok("define_system", acetic());
    assert!((2.8..3.0).contains(&v["ph"].as_f64().unwrap()), "{v}");
    assert_ne!(v["status"], "no_solution");
    assert!(len(&v["constants"]) > 0);
    let v = r.ok(
        "update_system",
        json!({ "substances": [{ "name": "CH3COONa", "concentration_mol_l": 0.1 }] }),
    );
    assert_eq!(len(&v["system"]["substances"]), 2);
    assert!((4.4..4.8).contains(&v["ph"].as_f64().unwrap()), "{v}");
    let v = r.ok("solve_equilibrium", json!({ "limit": 2 }));
    assert_eq!((len(&v["species"]), &v["next_offset"]), (2, &json!(2)));
    let v = r.ok("get_provenance", json!({ "limit": 1 }));
    assert_eq!(len(&v["constants"]), 1);
    assert_eq!(v["next_offset"], 1);
    let v = r.ok(
        "add_custom_reaction",
        json!({ "name": "Na(CH3COO)2-", "reaction": "Na+ + 2 Acetate- = Na(CH3COO)2-",
                "log_k": 0.1, "source": "Test value" }),
    );
    let own = v["constants"].as_array().unwrap();
    let own = own.iter().find(|c| c["review"] == "user-defined");
    let own = own.unwrap_or_else(|| panic!("{v:#}"));
    assert_eq!(own["source"], "Test value");
    assert_eq!(own["delta_h_kj_mol"], "not recorded");
    r.ok(
        "update_system",
        json!({ "remove_custom_reactions": ["Na(CH3COO)2-"] }),
    );

    // El ejemplo que da la propia descripción.
    let copper = json!({ "name": "Cu(NH3)4+2", "reaction": "Cu+2 + 4 NH3 = Cu(NH3)4+2",
                         "log_k": 12, "source": "Test value" });
    r.ok("add_custom_reaction", copper);
    let v = r.ok(
        "update_system",
        json!({ "ph": 9, "substances": [{ "name": "CuCl2", "concentration_mol_l": 0.001 },
                                        { "name": "NH3", "concentration_mol_l": 0.5 }] }),
    );
    assert!(v["species"].to_string().contains("Cu(NH3)4+2"), "{v}");
    r.ok(
        "update_system",
        json!({ "remove_custom_reactions": ["Cu(NH3)4+2"], "ph": "balance",
                "remove_substances": ["CuCl2", "NH3"] }),
    );

    let v = r.ok("undo", json!({}));
    assert_eq!(v["steps"], json!(["MCP: update_system"]));
    let v = r.ok("redo", json!({}));
    assert_eq!(v["can_redo"], false);

    let v = r.ok("speciation_diagram", json!({ "points": 40 }));
    assert!(len(&v["series"]) >= 2, "{v}");
    assert_eq!(v["points"]["offset"], 0);
    r.ok("load_example", {
        json!({ "id": "iron_pourbaix", "discard_changes": true })
    });
    let v = r.ok(
        "pourbaix_diagram",
        json!({ "resolution": 64, "limit": 5, "ph": [0, 14] }),
    );
    assert!(len(&v["regions"]) >= 3, "{v}");
    assert_eq!(len(&v["boundaries"]["rows"]), 5);

    r.ok("define_system", acetic());
    let v = r.ok(
        "simulate_titration",
        json!({ "titrant": soda(), "sample_volume_ml": 25, "end_volume_ml": 40,
                "indicator": "phenol", "panel": "gran", "signal": "ph" }),
    );
    close(&v["equivalence_points"][0]["volume_ml"], 25.0, 0.02);
    r.ok(
        "load_example",
        json!({ "id": "titration_fit", "discard_changes": true }),
    );
    let v = r.ok("fit_titration", json!({}));
    assert!(len(&v["parameters"]) == 2, "{v}");
    assert!(len(&v["constants"]) > 0);

    let v = r.ok(
        "define_kinetics",
        json!({
            "reactions": ["A -> B ; k1"],
            "constants": [{ "name": "k1", "value": 0.05 }],
            "initial": [{ "name": "A", "concentration_mol_l": 1 }],
            "end_time_s": 100, "limit": 0,
        }),
    );
    let a = v["series"].as_array().unwrap();
    let a = a.iter().find(|s| s["name"] == "A").unwrap();
    close(&a["last"], (-5.0_f64).exp(), 1e-6);
    r.ok("simulate_kinetics", json!({ "temperature_c": 30 }));
    let t: Vec<f64> = (0..=10).map(|i| 5.0 * f64::from(i)).collect();
    let y: Vec<f64> = t.iter().map(|t| (-0.08 * t).exp()).collect();
    let v = r.ok(
        "fit_kinetics",
        json!({
            "experiments": [{ "times_s": t,
                              "series": [{ "species": "A", "concentrations_mol_l": y }] }],
            "parameters": [{ "kind": "rate_constant", "name": "k1" }],
            "accept": true,
        }),
    );
    close(&v["parameters"][0]["value"], 0.08, 1e-6);
    let v = r.ok("simulate_kinetics", json!({}));
    close(&v["rate_constants"][0]["value"], 0.08, 1e-6);

    let v = r.ok(
        "reaction_thermo",
        json!({ "equation": "H+ + OH- = H2O(l)" }),
    );
    close(&v["nbs_tables"]["log_k"], 14.0, 0.05);
    let v = r.ok(
        "vant_hoff",
        json!({ "log_k": 0, "delta_h_kj_mol": 50, "from_c": 25, "to_c": 50 }),
    );
    let k = v["series"].as_array().unwrap();
    let k = k.iter().find(|s| s["name"] == "log_K").unwrap();
    // Integral de van 't Hoff con entalpía constante.
    let want = -50_000.0 / (8.314_462_618 * 10.0_f64.ln()) * (1.0 / 323.15 - 1.0 / 298.15);
    close(&k["last"], want, 1e-4);

    let v = r.ok("molar_mass", json!({ "formula": "CuSO4·5H2O" }));
    close(&v["molar_mass_g_mol"], 249.68, 0.02);
    let v = r.ok(
        "balance_equation",
        json!({ "equation": "Fe + O2 -> Fe2O3" }),
    );
    assert!(v["equation"].as_str().unwrap().contains("4 Fe"), "{v}");
    let v = r.ok(
        "reaction_yield",
        json!({ "equation": "N2 + H2 -> NH3", "obtained_g": 10,
                "amounts": [{ "name": "N2", "grams": 28 }, { "name": "H2", "moles": 2 }] }),
    );
    assert_eq!(v["limiting_reactant"], "H2");
    let v = r.ok(
        "prepare_solution",
        json!({ "formula": "NaCl", "concentration_mol_l": 0.1, "volume_ml": 250 }),
    );
    close(&v["values"][0]["value"], 1.461, 0.001);
    let v = r.ok(
        "dilution",
        json!({ "stock_mol_l": 1, "target_mol_l": 0.1, "volume_ml": 100 }),
    );
    close(&v["values"][0]["value"], 10.0, 1e-9);
    let v = r.ok(
        "dilution",
        json!({ "stock_mol_l": 1, "factor": 10, "steps": 3, "volume_ml": 10 }),
    );
    assert_eq!(len(&v["values"]), 3);

    let v = r.ok("show_plot", json!({ "plot": "pourbaix" }));
    assert_eq!(v["module"], "diagrams");
    let v = r.ok("show_plot", json!({ "module": "kinetics" }));
    let names: Vec<&Value> = v["plots"][0]["series"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["name"])
        .collect();
    assert!(names.contains(&&json!("A:fit")), "{v}");
    let v = r.ok("set_axes", json!({ "x": [0, 20], "hidden_series": ["A"] }));
    assert_eq!(v["plots"][0]["x"]["range"], json!([0.0, 20.0]));
    assert_eq!(r.doc().view(Module::Kinetics).hidden, ["A:data", "A:fit"]);
    r.ok("set_axes", json!({ "reset": true }));
    assert!(r.doc().views.is_empty());
    let v = r.ok("capture_view", json!({ "scale": 2 }));
    assert_eq!((&v["width"], &v["height"]), (&json!(2000), &json!(1280)));

    r.ok(
        "import_data",
        json!({ "kind": "vant_hoff", "text": "T;logK\n10;1,2\n20;1,0\n30;0,81\n40;0,63" }),
    );
    let v = r.ok("vant_hoff", json!({}));
    assert_eq!(len(&v["parameters"]), 2, "{v}");
    let v = r.ok("export_data", json!({ "path": path("t.csv") }));
    assert!(v["rows"].as_u64().unwrap() > 0);
    r.ok("export_plot", json!({ "path": path("t.svg") }));
    r.ok("export_report", json!({ "path": path("t.html") }));
    r.ok("save_project", json!({ "path": path("t.labaxis") }));
    let v = r.ok("open_project", json!({ "path": path("t.labaxis") }));
    assert_eq!(v["module"], "thermo");
    let v = r.ok("get_project", json!({}));
    assert_eq!(v["thermo"]["measured_points"], 4);
    r.ok(
        "batch",
        json!({ "calls": [{ "tool": "molar_mass", "arguments": { "formula": "H2O" } }] }),
    );

    let called = r.called.lock().unwrap().clone();
    let missing: Vec<&str> = tools::catalog()
        .iter()
        .map(|t| t.name)
        .filter(|n| !called.contains(*n))
        .collect();
    assert!(missing.is_empty(), "sin probar: {missing:?}");
}

/// El recorrido completo de un cliente, con lo que recibe y lo que ve el usuario.
#[test]
fn from_a_search_to_a_picture() {
    let r = start(McpConfig::default());
    r.ok("load_example", json!({ "id": "acetic_acid" }));
    let v = r.ok("search_species", json!({ "query": "phosphate" }));
    let names = v["reagents"].to_string();
    assert!(names.contains("KH2PO4") && names.contains("Na2HPO4"), "{v}");
    let v = r.ok(
        "define_system",
        json!({ "substances": [
            { "name": "KH2PO4", "concentration_mol_l": 0.025 },
            { "name": "Na2HPO4", "concentration_mol_l": 0.025 },
        ], "title": "Buffer" }),
    );
    let ph = v["ph"].as_f64().unwrap();
    assert!((6.7..7.0).contains(&ph), "{v}");
    assert_eq!(r.doc().title, "Buffer");
    assert_eq!(r.doc().notes, "");
    let v = r.ok("solve_equilibrium", json!({}));
    close(&v["ph"], ph, 1e-12);
    let v = r.ok(
        "speciation_diagram",
        json!({ "quantity": "fraction", "target": "PO4-3", "variable": "ph",
                "from": 0, "to": 14, "limit": 3 }),
    );
    assert_eq!(v["points"]["next_offset"], 3);
    r.ok(
        "show_plot",
        json!({ "module": "diagrams", "plot": "curves" }),
    );
    assert_eq!(r.doc().module, Module::Diagrams);
    let v = r.rpc(
        "tools/call",
        json!({ "name": "capture_view", "arguments": {} }),
    );
    let image = &v["result"]["content"][0];
    assert_eq!(image["type"], "image");
    assert_eq!(image["mimeType"], "image/png");
    use base64::Engine as _;
    let png = base64::engine::general_purpose::STANDARD
        .decode(image["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(png, b"png Diagrams Curves");
    // Todo queda en el registro y la ventana recibe avisos.
    let log = r.hub.log.lock();
    assert_eq!(log.len(), 7);
    assert!(log.iter().all(|e| e.ok));
    let asked = r.hub.requests.lock();
    assert!(asked
        .iter()
        .any(|q| matches!(q, Request::Notice { text, step: Some(_) } if text.starts_with("define_system"))));
}

/// Lo que recibe el cliente es lo mismo que calcula el motor para la ventana.
#[test]
fn answers_match_the_engine() {
    let r = start(McpConfig::default());
    let near = |v: &Value, x: f64| close(v, x, 1e-5 * x.abs() + 1e-300);
    for id in ["phosphate_buffer", "calcite_air"] {
        r.ok("load_example", json!({ "id": id, "discard_changes": true }));
        let v = r.ok("solve_equilibrium", json!({ "limit": 200 }));
        let all = r.results();
        let Outcome::Equilibrium(c) = &*all[&Slot::Equilibrium] else {
            panic!()
        };
        let e = c.value.as_ref().unwrap();
        near(&v["ph"], e.ph);
        near(&v["ionic_strength_mol_kg"], e.ionic);
        for s in v["species"].as_array().unwrap() {
            let own = e.species.iter().find(|x| x.name == s["name"]).unwrap();
            near(&s["molality_mol_kg"], own.molality);
        }
        let quiet = c.warnings.is_empty();
        assert_eq!(v["status"], if quiet { "verified" } else { "warnings" });
        assert_eq!(len(&v["warnings"]), c.warnings.len());
        let used = jobs::constants(&all);
        let total = len(&v["constants"]) + v["constants_omitted"].as_u64().unwrap_or(0) as usize;
        assert_eq!(total, used.len());
    }
    // Una serie completa, leída por páginas, es la tabla que se exporta.
    r.ok(
        "load_example",
        json!({ "id": "acetic_titration", "discard_changes": true }),
    );
    let (mut rows, mut next) = (Vec::new(), json!(0));
    while !next.is_null() {
        let v = r.ok(
            "simulate_titration",
            json!({ "offset": next, "limit": 100 }),
        );
        rows.extend(v["curve"]["rows"].as_array().unwrap().clone());
        next = v["curve"]["next_offset"].clone();
    }
    let d = r.doc();
    let list = table::tables(&d, &r.results(), Lang::En);
    let t = list.iter().find(|t| t.id == "curve").unwrap();
    assert_eq!(rows.len(), t.rows.len());
    for (a, b) in rows.iter().zip(&t.rows) {
        let table::Cell::Num(x) = b[1] else { panic!() };
        near(&a[1], x);
    }
}

#[test]
fn changes_are_single_undo_steps() {
    let r = start(McpConfig::default());
    r.ok("define_system", acetic());
    let steps = [
        ("update_system", json!({ "temperature_c": 30 })),
        (
            "add_custom_reaction",
            json!({ "name": "X+", "reaction": "H+ + H(Acetate) = X+", "log_k": -3, "source": "s" }),
        ),
        ("speciation_diagram", json!({ "quantity": "log_c" })),
        ("simulate_titration", json!({ "titrant": soda() })),
        (
            "define_kinetics",
            json!({ "reactions": ["A <-> B ; kf, kr"],
                    "constants": [{ "name": "kf", "value": 1 }, { "name": "kr", "value": 2 }],
                    "initial": [{ "name": "A", "concentration_mol_l": 1 }] }),
        ),
        ("simulate_kinetics", json!({ "end_time_s": 3 })),
        (
            "reaction_thermo",
            json!({ "equation": "CaCO3(s, calcite) = CaO(s) + CO2(g)" }),
        ),
        ("vant_hoff", json!({ "log_k": 1, "delta_h_kj_mol": 2 })),
        ("molar_mass", json!({ "formula": "NaCl" })),
        ("load_example", {
            json!({ "id": "enzyme", "discard_changes": true })
        }),
        ("new_project", json!({ "discard_changes": true })),
    ];
    // El módulo visible no entra en el historial.
    let bare = |r: &Rig| Document {
        module: Module::default(),
        views: Default::default(),
        ..(*r.doc()).clone()
    };
    for (tool, args) in steps {
        let before = bare(&r);
        r.ok(tool, args);
        let after = bare(&r);
        assert_ne!(before, after, "{tool}");
        let u = r.ok("undo", json!({}));
        assert_eq!(u["steps"], json!([format!("MCP: {tool}")]));
        assert_eq!(before, bare(&r), "{tool}");
        r.ok("redo", json!({}));
        assert_eq!(after, bare(&r), "{tool}");
    }
    assert!(r.bad("redo", json!({})).contains("nothing"));
    let log = r.hub.log.lock();
    assert!(log.iter().any(|e| e.tool == "molar_mass" && e.ok));
    assert!(log.iter().any(|e| e.tool == "redo" && !e.ok));
}

/// Las consultas no cambian nada, ni siquiera el módulo visible.
#[test]
fn queries_leave_the_project_alone() {
    let r = start(McpConfig::default());
    r.ok("define_system", acetic());
    let doc = r.doc();
    for (tool, args) in [
        ("get_project", json!({})),
        ("search_species", json!({ "query": "Fe" })),
        ("get_reaction", json!({ "name": "CO2(g)" })),
        ("get_provenance", json!({})),
        ("capture_view", json!({ "module": "diagrams" })),
    ] {
        let t = tools::catalog().iter().find(|t| t.name == tool).unwrap();
        assert_eq!(t.effect, Effect::Read);
        r.ok(tool, args);
    }
    assert!(Arc::ptr_eq(&doc, &r.doc()));
    let read = tools::catalog()
        .iter()
        .filter(|t| t.effect == Effect::Read)
        .count();
    assert_eq!(read, 5);
}

#[test]
fn mistakes_change_nothing_and_are_explained() {
    let r = start(McpConfig::default());
    r.ok("define_system", acetic());
    let doc = r.doc();
    let sub = |n: &str, c: f64| json!({ "substances": [{ "name": n, "concentration_mol_l": c }] });
    let kin = |more: Value| {
        let mut v = json!({ "reactions": ["A -> B ; k1"],
            "constants": [{ "name": "k1", "value": 1 }],
            "initial": [{ "name": "A", "concentration_mol_l": 1 }] });
        v.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        v
    };
    let cases = [
        ("define_system", json!({ "sustances": [] }), "sustances"),
        ("define_system", json!({}), "substances"),
        ("define_system", sub("Unobtainium", 1.0), "search_species"),
        ("define_system", sub("NaCl", -1.0), ""),
        ("update_system", json!({ "ph": "acid" }), "\"balance\""),
        ("update_system", json!({ "solids": "some" }), "\"all\""),
        ("update_system", json!({ "temperature_c": 400 }), ""),
        (
            "update_system",
            json!({ "remove_substances": ["HCl"] }),
            "CH3COOH",
        ),
        (
            "update_system",
            json!({ "gases": [{ "name": "CO2(g)", "pressure": 1 }] }),
            "pressure",
        ),
        (
            "add_custom_reaction",
            json!({ "name": "X+", "reaction": "H+ + H(Acetate) = X+", "log_k": 1 }),
            "source",
        ),
        (
            "add_custom_reaction",
            json!({ "name": "X+", "reaction": "H+ + H(Acetate) = X+", "log_k": 1, "source": " " }),
            "source",
        ),
        (
            "add_custom_reaction",
            json!({ "name": "X+2", "reaction": "H+ + H(Acetate) = X+2", "log_k": 1, "source": "s" }),
            "",
        ),
        (
            "speciation_diagram",
            json!({ "target": "Fe+3" }),
            "Acetate-",
        ),
        (
            "speciation_diagram",
            json!({ "variable": "p_free" }),
            "variable_species",
        ),
        ("speciation_diagram", json!({ "points": 5 }), "20"),
        (
            "simulate_titration",
            json!({ "titrant": soda(), "indicator": "ink" }),
            "Phenolphthalein",
        ),
        (
            "simulate_titration",
            json!({ "signal": "p_free" }),
            "signal_species",
        ),
        (
            "fit_titration",
            json!({ "titrant": soda(), "volumes_ml": [1, 2], "readings": [3] }),
            "same length",
        ),
        (
            "define_kinetics",
            kin(json!({ "reactions": ["A - B"] })),
            "",
        ),
        (
            "define_kinetics",
            kin(json!({ "initial": [{ "name": "Z", "concentration_mol_l": 1 }] })),
            "\"Z\"",
        ),
        (
            "define_kinetics",
            kin(json!({ "constants": [{ "name": "k1", "value": 1, "arrhenius_a": 2 }] })),
            "arrhenius_a",
        ),
        (
            "vant_hoff",
            json!({ "log_k": 1, "data": [[1, 2]] }),
            "not both",
        ),
        (
            "dilution",
            json!({ "stock_mol_l": 1, "volume_ml": 1 }),
            "factor",
        ),
        (
            "reaction_yield",
            json!({ "equation": "H2 + O2 -> H2O", "amounts": [{ "name": "N2", "moles": 1 }] }),
            "not a reactant",
        ),
        ("get_reaction", json!({ "name": "Calcit" }), "Calcite"),
        ("load_example", json!({ "id": "x" }), "acetic_acid"),
        ("set_axes", json!({ "x": [3, 1] }), "minimum"),
        ("set_axes", json!({ "hidden_series": ["zz"] }), "zz"),
        (
            "show_plot",
            json!({ "module": "calc", "plot": "curves" }),
            "diagrams",
        ),
        ("capture_view", json!({ "width": 90000 }), "2000"),
        ("import_data", json!({ "kind": "titration" }), "text"),
        (
            "import_data",
            json!({ "kind": "titration", "text": "a,b" }),
            "",
        ),
        ("undo", json!({ "steps": 0 }), "100"),
    ];
    for (tool, args, want) in cases {
        let e = r.bad(tool, args.clone());
        assert!(e.contains(want) && e.len() > 10, "{tool} {args}: {e}");
        assert!(!e.contains(['á', 'é', 'í', 'ó', 'ú', 'ñ']), "{e}");
        assert_eq!(doc, r.doc(), "{tool} {args}");
    }
}

/// Un ligando que no está en la base necesita su concentración.
#[test]
fn new_components_are_announced() {
    let r = start(McpConfig::default());
    r.ok(
        "define_system",
        json!({ "substances": [{ "name": "CuCl2", "concentration_mol_l": 0.001 }], "ph": 5 }),
    );
    let v = r.ok(
        "add_custom_reaction",
        json!({ "name": "CuLig+", "reaction": "Cu+2 + Lig- = CuLig+", "log_k": 6, "source": "s" }),
    );
    assert_eq!(v["status"], "warnings");
    assert!(v["warnings"].to_string().contains("Lig-"), "{v}");
    let v = r.ok(
        "update_system",
        json!({ "substances": [{ "name": "Lig-", "concentration_mol_l": 0.002 }] }),
    );
    assert!(!v["warnings"].to_string().contains("Lig-"), "{v}");
    assert!(v["species"].to_string().contains("CuLig+"), "{v}");
}

/// Sin solución no hay ningún número: solo el motivo.
#[test]
fn failures_carry_no_numbers() {
    let r = start(McpConfig::default());
    r.ok("define_system", acetic());
    let doc = r.doc();
    for (tool, args) in [
        ("molar_mass", json!({ "formula": "Xx2" })),
        ("balance_equation", json!({ "equation": "Fe -> Cu" })),
        ("reaction_thermo", json!({ "equation": "H2(g) = O2(g)" })),
        ("reaction_thermo", json!({ "equation": "Foo(s) = O2(g)" })),
        ("pourbaix_diagram", json!({ "element": "Fe" })),
        ("vant_hoff", json!({ "data": [[25, 1]] })),
        (
            "dilution",
            json!({ "stock_mol_l": 1, "target_mol_l": 2, "volume_ml": 10 }),
        ),
    ] {
        let v = r.ok(tool, args.clone());
        assert_eq!(v["status"], "no_solution", "{tool} {args}: {v}");
        assert_eq!(v["applied"], false);
        assert!(len(&v["warnings"]) > 0, "{v}");
        let keys: BTreeSet<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 6, "{v}");
        assert_eq!(doc, r.doc(), "{tool}");
    }
}

#[test]
fn a_batch_is_one_undo_step() {
    let r = start(McpConfig::default());
    let before = r.doc();
    let v = r.ok(
        "batch",
        json!({ "calls": [
            { "tool": "define_system", "arguments": acetic() },
            { "tool": "simulate_titration", "arguments": { "titrant": soda() } },
            { "tool": "speciation_diagram" },
            { "tool": "get_reaction", "arguments": { "name": "Calcite" } },
        ] }),
    );
    assert_eq!(len(&v["results"]), 4);
    assert_eq!(r.doc().module, Module::Diagrams);
    assert_eq!(r.doc().system.inputs[0].name, "CH3COOH");
    let u = r.ok("undo", json!({}));
    assert_eq!(u["steps"], json!(["MCP: batch"]));
    assert_eq!(u["can_undo"], false);
    assert_eq!(before.system, r.doc().system);
    assert_eq!(before.titration, r.doc().titration);
    // Un fallo a mitad no deja nada hecho, tampoco si es por falta de solución.
    let now = r.doc();
    for last in [
        json!({ "tool": "molar_mass", "arguments": { "formula": "Xx" } }),
        json!({ "tool": "update_system", "arguments": { "ph": "x" } }),
    ] {
        let e = r.bad(
            "batch",
            json!({ "calls": [{ "tool": "define_system", "arguments": acetic() }, last] }),
        );
        assert!(
            e.starts_with("Call 2") && e.contains("Nothing was changed"),
            "{e}"
        );
        assert!(Arc::ptr_eq(&now, &r.doc()));
    }
    for t in [
        "batch",
        "undo",
        "save_project",
        "open_project",
        "capture_view",
        "nope",
    ] {
        let e = r.bad("batch", json!({ "calls": [{ "tool": t }] }));
        assert!(e.starts_with("Call 1"), "{e}");
    }
}

#[test]
fn files_are_protected() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let r = start(McpConfig {
        folders: vec![a.clone()],
        ..Default::default()
    });
    let text = |p: &Path, n: &str| p.join(n).to_str().unwrap().to_owned();
    let to = |n: &str| json!({ "path": text(&a, n) });
    r.ok("define_system", acetic());
    assert!(r.bad("save_project", json!({})).contains("path"));
    r.ok("save_project", to("uno.labaxis"));
    r.ok("save_project", json!({}));
    assert!(!r.hub.session.lock().is_dirty());

    // Nada se pierde sin pedirlo.
    r.ok("update_system", json!({ "temperature_c": 40 }));
    for (tool, args) in [
        ("open_project", to("uno.labaxis")),
        ("new_project", json!({})),
        ("load_example", json!({ "id": "lime" })),
    ] {
        assert!(r.bad(tool, args).contains("unsaved"), "{tool}");
        assert_eq!(r.doc().system.celsius, 40.0);
    }
    let v = r.ok(
        "open_project",
        json!({ "path": text(&a, "uno.labaxis"), "discard_changes": true }),
    );
    assert!(v["file"].as_str().unwrap().ends_with("uno.labaxis"));
    assert_eq!(r.doc().system.celsius, 25.0);
    // Deshacer no puede traer otro contenido al archivo recién abierto.
    r.bad("undo", json!({}));
    r.ok("load_example", json!({ "id": "lime" }));
    r.ok("undo", json!({}));
    assert!(r.bad("save_project", json!({})).contains("path"));

    // Reglas comunes de las exportaciones.
    r.ok("export_data", to("m.csv"));
    assert!(r.bad("export_data", to("m.csv")).contains("overwrite"));
    r.ok(
        "export_data",
        json!({ "path": text(&a, "m.csv"), "overwrite": true, "table": "constants" }),
    );
    assert!(r
        .bad(
            "export_data",
            json!({ "path": text(&a, "n.csv"), "table": "zz" })
        )
        .contains("species"));
    for (tool, ext) in [
        ("export_data", "json"),
        ("export_plot", "png"),
        ("export_plot", "svg"),
        ("export_report", "html"),
        ("save_project", "labaxis"),
    ] {
        let n = format!("f.{ext}");
        assert!(r
            .bad(tool, json!({ "path": text(&b, &n) }))
            .contains("outside"));
        assert!(r
            .bad(tool, json!({ "path": format!("//srv/x/{n}") }))
            .contains("etwork"));
        assert!(r.bad(tool, to(&format!("../b/{n}"))).contains(".."));
        assert!(r.bad(tool, to("f.exe")).contains(ext), "{tool}");
        r.ok(tool, to(&n));
        assert!(r.bad(tool, to("m.csv")).len() > 5);
    }
    assert!(std::fs::read(a.join("f.png")).unwrap().starts_with(b"png"));
    assert!(r.bad("export_plot", to("f.png")).contains("overwrite"));
    let v: Value = serde_json::from_slice(&std::fs::read(a.join("f.json")).unwrap()).unwrap();
    assert!(v.is_object());
    let csv = std::fs::read_to_string(a.join("m.csv")).unwrap();
    assert!(csv.lines().count() > 1);
    assert_eq!(std::fs::read_dir(&b).unwrap().count(), 0);

    // Leer también exige una carpeta permitida.
    std::fs::write(b.join("d.csv"), "V,pH\n0,3\n1,4\n2,5").unwrap();
    std::fs::write(a.join("d.csv"), "V,pH\n0,3\n1,4\n2,5").unwrap();
    let import = |p: &Path| json!({ "kind": "titration", "path": text(p, "d.csv") });
    assert!(r.bad("import_data", import(&b)).contains("outside"));
    assert_eq!(r.ok("import_data", import(&a))["points"], 3);
    let saved = project::load(&a.join("uno.labaxis")).unwrap();
    assert_eq!(saved.system.inputs[0].name, "CH3COOH");
}

/// Cálculo que tarda bastante más que la prueba.
fn heavy() -> Value {
    json!({ "resolution": 1024, "ph": [-3, 17], "eh_v": [-2, 2] })
}

fn iron(r: &Rig) {
    r.ok(
        "define_system",
        json!({
            "substances": [
                { "name": "FeSO4", "concentration_mol_l": 0.01 },
                { "name": "CuSO4", "concentration_mol_l": 0.01 },
                { "name": "Na2CO3", "concentration_mol_l": 0.01 },
                { "name": "KH2PO4", "concentration_mol_l": 0.01 },
            ],
            "ph": 7, "solids": "all",
        }),
    );
}

/// Llamada sin tiempo para un cálculo largo.
fn briefly(r: &Rig) -> Ctx {
    let ctl = Control::default().limited(Duration::from_millis(50));
    Ctx::new(r.hub.clone(), Arc::new(Plain), Vec::new(), ctl)
}

fn find(tool: &str) -> &'static tools::Tool {
    tools::catalog().iter().find(|t| t.name == tool).unwrap()
}

#[test]
fn a_change_without_its_calculation_is_told() {
    let r = start(McpConfig::default());
    iron(&r);
    let mut d = (*r.doc()).clone();
    d.module = Module::Diagrams;
    d.diagrams.kind = labaxis_core::document::DiagramKind::Pourbaix;
    d.diagrams.pourbaix.element = "Fe".into();
    d.diagrams.pourbaix.resolution = 1024;
    d.diagrams.pourbaix.ph = [-3.0, 17.0];
    let m = Msg::new("x", "x", "x");
    let set = Command::Document(Box::new(d));
    r.hub.session.lock().execute(set, m.clone());
    let notes = Command::Notes("x".into());
    r.hub.session.lock().execute(notes, m);
    let v = tools::call(&briefly(&r), find("undo"), json!({}))
        .unwrap()
        .value;
    assert_eq!(v["status"], "warnings");
    assert_eq!(v["warnings"][0]["code"], "not_calculated");
    assert_eq!(r.doc().notes, "");
}

#[test]
fn newer_changes_win() {
    let r = start(McpConfig::default());
    iron(&r);
    // El usuario cambia el diagrama mientras se calcula.
    let c = Ctx::new(
        r.hub.clone(),
        Arc::new(Plain),
        Vec::new(),
        Control::default(),
    );
    let args = json!({ "element": "Fe", "resolution": 256 });
    std::thread::scope(|s| {
        let job = s.spawn(|| tools::call(&c, find("pourbaix_diagram"), args.clone()));
        let mut points = 100;
        while !job.is_finished() {
            points += 1;
            let mut g = r.doc().diagrams.clone();
            g.curves.points = points;
            let m = Msg::new("x", "x", "x");
            r.hub.session.lock().execute(Command::Diagrams(g), m);
            std::thread::sleep(Duration::from_millis(1));
        }
        let done = job.join().unwrap();
        assert!(done.unwrap_err().contains("The user changed"));
    });
    assert!(r.doc().diagrams.curves.points > 100);
    assert_eq!(r.doc().diagrams.kind, Default::default());
    // O abre otro proyecto con lo mismo.
    let c = Ctx::new(
        r.hub.clone(),
        Arc::new(Plain),
        Vec::new(),
        Control::default(),
    );
    let same = (*r.doc()).clone();
    *r.hub.session.lock() = Session::new(same);
    let e = tools::call(&c, find("update_system"), json!({ "ph": 3 })).unwrap_err();
    assert!(e.contains("The user changed"), "{e}");
}

#[test]
fn long_arguments_stay_bounded() {
    let r = start(McpConfig::default());
    r.ok("define_system", acetic());
    let v = r.ok(
        "speciation_diagram",
        json!({ "quantity": "log_c", "series": vec!["H+"; 5000] }),
    );
    assert_eq!(len(&v["points"]["columns"]), 2);
    let e = r.bad("get_reaction", json!({ "name": "x".repeat(1_000_000) }));
    assert!(e.len() < 20_000);
    assert!(r.hub.log.lock().iter().all(|e| e.detail.len() < 2100));
    let doc = r.doc();
    let mut a = acetic();
    a["title"] = "x".repeat(300).into();
    assert!(r.bad("define_system", a).contains("too long"));
    // Los errores de la página no dejan el cambio hecho.
    for (tool, args) in [
        (
            "speciation_diagram",
            json!({ "quantity": "fraction", "series": ["XX"] }),
        ),
        ("speciation_diagram", json!({ "points": 50, "limit": 501 })),
        (
            "simulate_titration",
            json!({ "titrant": soda(), "limit": 501 }),
        ),
        ("vant_hoff", json!({ "log_k": 3, "limit": 501 })),
        (
            "define_kinetics",
            json!({ "reactions": ["A -> B ; k"], "constants": [{ "name": "k", "value": 1 }],
                    "initial": [{ "name": "A", "concentration_mol_l": 1 }], "series": ["ZZ"] }),
        ),
    ] {
        r.bad(tool, args);
        assert!(Arc::ptr_eq(&doc, &r.doc()), "{tool}");
    }
}

#[test]
fn a_file_changed_by_another_is_not_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.labaxis");
    let r = start(McpConfig::default());
    r.ok("define_system", acetic());
    r.ok("save_project", json!({ "path": p }));
    r.ok("save_project", json!({}));
    let other = Document {
        title: "other".into(),
        ..Default::default()
    };
    project::save(&p, &other).unwrap();
    assert!(r.bad("save_project", json!({})).contains("overwrite"));
    assert_eq!(project::load(&p).unwrap(), other);
    r.ok("save_project", json!({ "overwrite": true }));
    assert_eq!(project::load(&p).unwrap().system.inputs.len(), 1);
}

#[test]
fn long_calculations_stop() {
    let r = start(McpConfig::default());
    iron(&r);
    let doc = r.doc();
    // Un aviso de cancelación detiene el cálculo del mismo cliente.
    let t = Instant::now();
    std::thread::scope(|s| {
        let job = s.spawn(|| r.bad("pourbaix_diagram", heavy()));
        std::thread::sleep(Duration::from_millis(200));
        let note = json!({
            "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 1 },
        });
        assert_eq!(r.post(&note.to_string(), &[]).0, 202);
        let e = job.join().unwrap();
        assert!(e.contains("cancelled"), "{e}");
    });
    assert!(t.elapsed() < Duration::from_secs(10));
    assert!(Arc::ptr_eq(&doc, &r.doc()));
    // Al agotarse el tiempo tampoco cambia nada.
    let c = briefly(&r);
    let tool = find("pourbaix_diagram");
    let e = tools::call(&c, tool, heavy()).unwrap_err();
    assert!(e.contains("longer"), "{e}");
    assert!(Arc::ptr_eq(&doc, &r.doc()));
}

/// Puerto libre fuera del intervalo del que el sistema reparte los demás: si
/// no, otra prueba puede quedarse con el que se acaba de soltar.
fn free_port(from: u16) -> u16 {
    (from..from + 2000)
        .find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
        .unwrap()
}

/// Al crear un proceso, su copia tiene un instante los puertos abiertos de
/// este: mientras se comprueba que uno queda libre no se crea ninguno.
static SPAWN: Mutex<()> = Mutex::new(());

fn spawn(c: &mut std::process::Command) -> Child {
    let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
    c.spawn().unwrap()
}

#[test]
fn stopping_releases_the_port() {
    let _one = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
    let port = free_port(20_000);
    let cfg = McpConfig {
        port,
        ..Default::default()
    };
    let hub = Arc::new(Hub::new(Arc::new(|| {})));
    let r = rig(
        McpServer::start(&cfg, hub.clone(), Arc::new(Plain)).unwrap(),
        hub.clone(),
    );
    assert_eq!(r.post(PING, &[]).0, 200);
    drop(r);
    let again = McpServer::start(&cfg, hub.clone(), Arc::new(Plain)).unwrap();
    let busy = McpServer::start(&cfg, hub, Arc::new(Plain)).err();
    assert_eq!(busy, Some(ServerState::PortTaken(port)));
    drop(again);
}

struct Bridge {
    child: Child,
    input: Option<ChildStdin>,
    lines: mpsc::Receiver<Value>,
}

fn bridge(port: u16, token: &str) -> Bridge {
    let dir = std::env::temp_dir().join("labaxis-sin-ajustes");
    let mut child = spawn(
        std::process::Command::new(env!("CARGO_BIN_EXE_labaxis-mcp"))
            .args(["--port", &port.to_string()])
            .env("LABAXIS_MCP_TOKEN", token)
            .env("LABAXIS_CONFIG_DIR", dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped()),
    );
    let out = child.stdout.take().unwrap();
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            let _ = tx.send(serde_json::from_str(&l).unwrap());
        }
    });
    Bridge {
        input: child.stdin.take(),
        child,
        lines,
    }
}

impl Bridge {
    fn send(&mut self, v: Value) {
        writeln!(self.input.as_mut().unwrap(), "{v}").unwrap();
    }
    fn ask(&mut self, id: i32, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
    }
    fn read(&self) -> Value {
        self.lines.recv_timeout(Duration::from_secs(30)).unwrap()
    }
    fn finish(mut self) {
        drop(self.input.take());
        assert!(self.child.wait().unwrap().success());
        assert!(self.lines.recv_timeout(Duration::from_millis(200)).is_err());
    }
}

#[test]
fn stdio_bridge() {
    let r = start(McpConfig {
        token: "s".into(),
        ..Default::default()
    });
    let mut b = bridge(r.server.addr().port(), "s");
    b.ask(1, "initialize", hello());
    b.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    b.ask(2, "tools/list", json!({}));
    let system = json!({
        "substances": [
            { "name": "FeSO4", "concentration_mol_l": 0.01 },
            { "name": "CuSO4", "concentration_mol_l": 0.01 },
            { "name": "Na2CO3", "concentration_mol_l": 0.01 },
        ],
        "ph": 7, "solids": "all",
    });
    b.ask(
        3,
        "tools/call",
        json!({ "name": "define_system", "arguments": system }),
    );
    assert_eq!(b.read()["result"]["serverInfo"]["name"], "labaxis");
    assert_eq!(len(&b.read()["result"]["tools"]), 36);
    let v = b.read();
    assert_eq!(v["result"]["isError"], false, "{v}");
    assert_eq!(r.doc().system.inputs.len(), 3);
    // Una versión reciente del protocolo declara sus datos en cada petición.
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": { "name": "t", "version": "1" },
    });
    b.ask(
        4,
        "tools/call",
        json!({ "name": "get_project", "arguments": {}, "_meta": meta }),
    );
    let v = b.read();
    assert_eq!(v["result"]["isError"], false, "{v}");
    // Cancelar deja pasar la siguiente petición y no contesta a la anulada.
    let t = Instant::now();
    b.ask(
        5,
        "tools/call",
        json!({ "name": "pourbaix_diagram", "arguments": heavy() }),
    );
    b.ask(6, "ping", json!({}));
    std::thread::sleep(Duration::from_millis(200));
    b.send(json!({
        "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 5 },
    }));
    assert_eq!(b.read()["id"], 6);
    assert!(t.elapsed() < Duration::from_secs(10));
    b.finish();
}

#[test]
fn bridge_works_with_the_window_closed() {
    let port = free_port(30_000);
    let mut b = bridge(port, "");
    b.ask(1, "initialize", hello());
    b.ask(2, "tools/list", json!({}));
    b.ask(
        3,
        "tools/call",
        json!({ "name": "get_project", "arguments": {} }),
    );
    b.ask(4, "resources/list", json!({}));
    assert_eq!(b.read()["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(len(&b.read()["result"]["tools"]), 36);
    let v = b.read();
    assert_eq!(v["result"]["isError"], true);
    let text = v["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Open the LabAxis window"), "{text}");
    assert!(b.read()["error"].is_object());
    writeln!(b.input.as_mut().unwrap(), "no es json").unwrap();
    assert_eq!(b.read()["error"]["code"], -32700);
    b.finish();
    let run = |a: &str| {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_labaxis-mcp"));
        c.arg(a).stdout(Stdio::piped()).stderr(Stdio::piped());
        spawn(&mut c).wait_with_output().unwrap()
    };
    let want = concat!("labaxis-mcp ", env!("CARGO_PKG_VERSION"));
    let text = |v: Vec<u8>| String::from_utf8(v).unwrap();
    assert_eq!(text(run("--version").stdout).trim(), want);
    assert!(text(run("--help").stdout).contains("LABAXIS_MCP_PORT"));
    assert_eq!(run("--nada").status.code(), Some(2));
}
