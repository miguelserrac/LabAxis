//! Consultas a la base. Ninguna cambia el proyecto.

use super::{
    show::{constant, kind, num, opt, recorded, source, title, NOT_RECORDED},
    *,
};
use labaxis_data::{
    base, cite, excluded, fold, hash_of, reagents, substances, Kind, Reaction, BASE_NAME,
    BASE_VERSION,
};
use labaxis_solve::build::constant_at;

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "search_species",
            "Search the database",
            Effect::Read,
            "Find the exact names of species, solids, gases and common reagents by formula or name, \
             in English or Spanish, and the substances of the NBS thermochemical tables. The names \
             in \"species\" and \"reagents\" are the ones that define_system accepts.",
            search,
        ),
        tool(
            "get_reaction",
            "Get a reaction",
            Effect::Read,
            "Reaction that defines a species, solid or gas, with its log K, enthalpy, original \
             conditions and source. Data that the source does not give appear as \"not recorded\".",
            reaction,
        ),
        tool(
            "get_provenance",
            "Where the data come from",
            Effect::Read,
            "Full record of a constant: reaction, log K, enthalpy, original temperature and ionic \
             strength, reference, database version, file hash, licence and review level. Without a \
             name, it pages through all the constants used by what the window shows, with the \
             citations of their sources.",
            provenance,
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct SearchArgs {
    /// Formula or name: "acetic", "CO3", "calcite", "Fe".
    query: String,
    /// Results of each kind, 1 to 100; 20 by default.
    #[schemars(range(min = 1, max = 100))]
    limit: Option<usize>,
}

fn search(c: &Ctx, a: SearchArgs) -> Res {
    let _ = c;
    let limit = a.limit.unwrap_or(20);
    if !(1..=100).contains(&limit) {
        return Err("limit must be between 1 and 100.".into());
    }
    let q = fold(a.query.trim());
    if q.is_empty() {
        return Err("query is empty.".into());
    }
    let hits = base().search(&a.query, limit);
    let species: Vec<Value> = hits
        .iter()
        .map(|h| {
            json!({ "name": h.name, "kind": h.kind, "formula": h.display, "title": title(&h.name) })
        })
        .collect();
    let mut found: Vec<_> = reagents()
        .iter()
        .filter(|r| [r.formula, r.en, r.es].iter().any(|s| fold(s).contains(&q)))
        .collect();
    found.sort_by_key(|r| (fold(r.formula) != q, r.formula.len()));
    let reagents: Vec<Value> = found
        .iter()
        .take(limit)
        .map(|r| {
            json!({ "name": r.formula, "title": r.en,
                    "components": r.components.iter()
                        .map(|(s, n)| json!({ "species": s, "coefficient": n })).collect::<Vec<_>>() })
        })
        .collect();
    let mut table: Vec<_> = substances()
        .iter()
        .filter(|s| fold(s.formula).contains(&q) || fold(s.name).contains(&q))
        .collect();
    table.sort_by_key(|s| (fold(s.formula) != q, s.formula.len()));
    let nbs: Vec<Value> = table
        .iter()
        .take(limit.min(20))
        .map(|s| json!({ "formula": s.formula, "state": s.state, "name": s.name }))
        .collect();
    let detail = format!("{}: {}", a.query.trim(), species.len());
    Ok(Out::new(
        json!({ "species": species, "reagents": reagents, "nbs_tables": nbs }),
        detail,
    ))
}

/// Ficha de una entrada de la base.
fn record(r: &Reaction) -> Value {
    json!({
        "name": r.name,
        "title": title(&r.name),
        "kind": kind(r.kind),
        "formula": if r.formula.is_empty() { base().display(&r.name) } else { r.formula.clone() },
        "reaction": r.text,
        "log_k_25c_i0": num(r.log_k),
        "delta_h_kj_mol": recorded(r.delta_h),
        "has_analytical_expression": r.analytic.is_some(),
        "original_temperature_c": recorded(r.celsius),
        "original_ionic_strength_mol_l": recorded(r.ionic),
        "source": source(&r.source_k),
        "source_delta_h": if r.delta_h.is_some() { json!(source(&r.source_h)) } else { NOT_RECORDED.into() },
        "id": if r.id.is_empty() { json!(NOT_RECORDED) } else { json!(r.id) },
        "database": BASE_NAME,
        "review": if r.correction.is_empty() { "unreviewed" } else { "corrected, with citation" },
        "correction": (!r.correction.is_empty()).then(|| cite(&r.correction, Lang::En)),
        "database_line": r.line,
    })
}

enum Found {
    Base(&'static Reaction),
    Master,
    Own(Value),
}

/// Busca un nombre en el proyecto y en la base.
fn find(c: &Ctx, name: &str) -> Result<Found, String> {
    let d = current(c);
    if let Some(x) = d.system.custom.iter().find(|x| x.name == name) {
        return Ok(Found::Own(json!({
            "name": x.name,
            "kind": if x.solid { "solid" } else { "aqueous" },
            "reaction": x.reaction,
            "log_k_25c_i0": num(x.log_k),
            "delta_h_kj_mol": recorded(x.delta_h),
            "source": x.source,
            "id": NOT_RECORDED,
            "database": "user",
            "review": "user-defined",
        })));
    }
    let b = base();
    if let Some(r) = b.species(name).or_else(|| b.phase(name)) {
        return Ok(Found::Base(r));
    }
    if b.master(name).is_some() {
        return Ok(Found::Master);
    }
    if let Some((_, line, why)) = excluded().iter().find(|e| e.0 == name) {
        return Err(format!(
            "\"{name}\" is in the source file (line {line}) but LabAxis does not use it: {}",
            cite(why, Lang::En)
        ));
    }
    let near: Vec<String> = b.search(name, 6).into_iter().map(|h| h.name).collect();
    Err(if near.is_empty() {
        format!("There is no \"{name}\" in the database.")
    } else {
        format!(
            "There is no \"{name}\" in the database. Similar names: {}.",
            near.join(", ")
        )
    })
}

#[derive(Deserialize, JsonSchema)]
struct ReactionArgs {
    /// Exact name, such as "CaCO3", "Calcite" or "CO2(g)".
    name: String,
    /// Also give log K at this temperature, from 0 to 100 °C.
    temperature_c: Option<f64>,
}

fn reaction(c: &Ctx, a: ReactionArgs) -> Res {
    let name = a.name.trim();
    if a.temperature_c.is_some_and(|t| !(0.0..=100.0).contains(&t)) {
        return Err("temperature_c must be between 0 and 100.".into());
    }
    let v = match find(c, name)? {
        Found::Master => json!({
            "name": name,
            "title": title(name),
            "kind": "master",
            "reaction": Value::Null,
            "note": "Master species: the balances are written with it, so it has no reaction.",
        }),
        Found::Own(v) => json!({ "constants": [v] }),
        Found::Base(r) => {
            let mut v = record(r);
            v["stoichiometry"] = r
                .stoichiometry
                .iter()
                .map(|(s, n)| json!({ "species": s, "coefficient": n }))
                .collect();
            if r.kind == Kind::Solid || r.kind == Kind::Gas {
                v["stoichiometry_meaning"] = "what it releases when it dissolves".into();
            }
            let mut out = json!({ "constants": [v] });
            if let Some(t) = a.temperature_c {
                let corrected = t == 25.0 || r.delta_h.is_some() || r.analytic.is_some();
                out["temperature_c"] = num(t);
                out["log_k_at_temperature"] = opt(corrected.then(|| constant_at(r, t)));
                if !corrected {
                    out["warnings"] = json!([{ "code": "constant_dh",
                        "text": "The enthalpy is not recorded, so log K is only known at 25 °C." }]);
                }
            }
            out
        }
    };
    Ok(Out::new(v, name))
}

#[derive(Deserialize, JsonSchema)]
struct ProvenanceArgs {
    /// Exact name of a species, solid or gas. Omit it for everything the window uses.
    name: Option<String>,
    /// First constant to return, from 0.
    #[serde(default)]
    offset: usize,
    /// Constants to return, 1 to 100; 40 by default.
    #[schemars(range(min = 1, max = 100))]
    limit: Option<usize>,
}

fn database() -> Value {
    json!({
        "name": BASE_NAME,
        "version": BASE_VERSION,
        "sha256": hash_of("minteq"),
        "licence": "U.S. Geological Survey, user rights notice of PHREEQC (public domain in the \
                    United States); the notice is included in the app",
        "reference_conditions": "25 °C, zero ionic strength",
        "other_data": {
            "atomic_weights": { "source": "CIAAW abridged standard atomic weights (2024)",
                                "sha256": hash_of("ciaaw") },
            "thermochemistry": { "source": super::thermo::NBS, "sha256": hash_of("nbs") },
        },
    })
}

fn provenance(c: &Ctx, a: ProvenanceArgs) -> Res {
    if let Some(n) = &a.name {
        let n = n.trim();
        let mut v = json!({ "database": database() });
        match find(c, n)? {
            Found::Master => {
                v["name"] = n.into();
                v["note"] = "Master species: it has no constant.".into();
            }
            Found::Own(x) => v["constants"] = json!([x]),
            Found::Base(r) => {
                v["constants"] = json!([record(r)]);
            }
        }
        return Ok(Out::new(v, n));
    }
    let limit = a.limit.unwrap_or(40);
    if !(1..=100).contains(&limit) {
        return Err("limit must be between 1 and 100.".into());
    }
    let (d, r) = visible(c)?;
    let used = jobs::constants(&r);
    let list: Vec<_> = used.iter().skip(a.offset).take(limit).collect();
    let next = a.offset + list.len();
    let v = json!({
        "status": word(&r),
        "module": module_name(d.module),
        "database": database(),
        "constants": list.iter().map(|c| {
            let mut v = constant(c);
            v["original_temperature_c"] = recorded(c.celsius);
            v["original_ionic_strength_mol_l"] = recorded(c.ionic);
            v["source_delta_h"] = if c.delta_h.is_some() { json!(labaxis_core::table::cite_of(c, &c.source_h, Lang::En)) }
                                  else { NOT_RECORDED.into() };
            v
        }).collect::<Vec<_>>(),
        "total": used.len(),
        "next_offset": (next < used.len()).then_some(next),
    });
    Ok(Out::new(v, format!("{} constants", used.len())))
}
