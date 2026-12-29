//! Disolución que comparten equilibrio, diagramas y valoraciones.

use super::{show::num, *};
use labaxis_solve::{
    activity::Activity,
    build::Problem,
    system::{Custom, Gas, Input, Pe, Ph, Solids, System},
};

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "define_system",
            "Define the solution",
            Effect::Edit,
            "Describe a new solution, replacing the current one, and solve it. Equilibrium, \
             diagrams and titrations all use it. Anything left out takes its default: pH from the \
             charge balance, no redox, no gases, no solids allowed to form (they are still \
             reported when supersaturated), 25 °C and Davies activities. Custom reactions are \
             removed unless keep_custom_reactions is true. Example: {\"substances\": [{\"name\": \
             \"CH3COOH\", \"concentration_mol_l\": 0.1}]}.",
            define,
        ),
        tool(
            "update_system",
            "Change the solution",
            Effect::Edit,
            "Change part of the current solution and solve it again. Substances are added or get a \
             new concentration; the other lists replace the current ones. What is not mentioned \
             stays the same.",
            update,
        ),
        tool(
            "add_custom_reaction",
            "Add a reaction",
            Effect::Edit,
            "Add a species or solid that is not in the database, or replace one of the user's own, \
             with its formation constant at 25 °C and zero ionic strength. The source of the \
             constant is mandatory and appears in every result that uses it. Never invent \
             constants. Example: {\"name\": \"Cu(NH3)4+2\", \"reaction\": \"Cu+2 + 4 NH3 = \
             Cu(NH3)4+2\", \"log_k\": 12.0, \"source\": \"...\"}.",
            custom,
        ),
    ]
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Model {
    Ideal,
    Limiting,
    Extended,
    Davies,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
enum Solid {
    Word(String),
    List(Vec<String>),
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GasArg {
    /// Name in the database, such as "CO2(g)".
    name: String,
    /// Partial pressure in bar: kept constant, or initial if a gas volume is given.
    pressure_bar: f64,
    /// Litres of gas per kg of water for a closed system; omit it for an open one.
    volume_l_per_kg: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Fixed {
    /// Master species whose activity is imposed.
    name: String,
    log_activity: f64,
}

// Partes de una disolución que se pueden dar.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
struct Patch {
    /// Substances dissolved and their total concentrations.
    substances: Option<Vec<Amount>>,
    /// "balance" (from the charge balance) or a fixed pH from -3 to 17.
    ph: Option<Level>,
    /// "off", "balance" (from the electron balance) or a fixed pe.
    pe: Option<Level>,
    /// Elements whose oxidation states are at equilibrium with each other, such as ["Fe"]. The
    /// others are not mixed.
    coupled_elements: Option<Vec<String>>,
    /// Activities imposed on some species.
    fixed_activities: Option<Vec<Fixed>>,
    gases: Option<Vec<GasArg>>,
    /// Solids allowed to precipitate: "none", "all" or a list of names.
    solids: Option<Solid>,
    /// From 0 to 100 °C.
    temperature_c: Option<f64>,
    activity_model: Option<Model>,
    /// "calculated" or a fixed ionic strength in mol/kg.
    ionic_strength: Option<Level>,
    /// Species of the database to leave out.
    excluded_species: Option<Vec<String>>,
}

fn word(l: &Level, field: &str, valid: &[&str]) -> Result<String, String> {
    let Level::Word(w) = l else {
        return Err(format!("{field} must be {}.", valid.join(" or ")));
    };
    let w = w.trim().to_lowercase();
    if valid.contains(&w.as_str()) {
        Ok(w)
    } else {
        let list: Vec<String> = valid.iter().map(|v| format!("\"{v}\"")).collect();
        Err(format!("{field} must be a number, {}.", list.join(" or ")))
    }
}

impl Patch {
    fn apply(self, s: &mut System) -> Result<(), String> {
        for a in self.substances.iter().flatten() {
            let name = a.name.trim();
            match s.inputs.iter_mut().find(|i| i.name == name) {
                Some(i) => i.total = a.concentration_mol_l,
                None => s.inputs.push(Input {
                    name: name.into(),
                    total: a.concentration_mol_l,
                }),
            }
        }
        match self.ph {
            Some(Level::Value(x)) => s.ph = Ph::Fixed(x),
            Some(l) => {
                word(&l, "ph", &["balance"])?;
                s.ph = Ph::Balance;
            }
            None => {}
        }
        match self.pe {
            Some(Level::Value(x)) => s.pe = Pe::Fixed(x),
            Some(l) => {
                let w = word(&l, "pe", &["off", "balance"])?;
                s.pe = if w == "off" { Pe::Off } else { Pe::Balance };
            }
            None => {}
        }
        if let Some(v) = self.coupled_elements {
            s.coupled = v;
        }
        if let Some(v) = self.fixed_activities {
            let of = |f: Fixed| Input {
                name: f.name,
                total: f.log_activity,
            };
            s.fixed = v.into_iter().map(of).collect();
        }
        if let Some(v) = self.gases {
            let of = |g: GasArg| Gas {
                name: g.name,
                pressure: g.pressure_bar,
                volume: g.volume_l_per_kg,
            };
            s.gases = v.into_iter().map(of).collect();
        }
        match self.solids {
            Some(Solid::Word(w)) => {
                s.solids = match word(&Level::Word(w), "solids", &["none", "all"])?.as_str() {
                    "all" => Solids::All,
                    _ => Solids::None,
                }
            }
            Some(Solid::List(v)) => s.solids = Solids::List(v),
            None => {}
        }
        if let Some(t) = self.temperature_c {
            s.celsius = t;
        }
        match self.activity_model {
            Some(Model::Ideal) => s.activity = Activity::Ideal,
            Some(Model::Limiting) => s.activity = Activity::Limiting,
            Some(Model::Extended) => s.activity = Activity::Extended,
            Some(Model::Davies) => s.activity = Activity::Davies,
            None => {}
        }
        match self.ionic_strength {
            Some(Level::Value(x)) => s.ionic = Some(x),
            Some(l) => {
                word(&l, "ionic_strength", &["calculated"])?;
                s.ionic = None;
            }
            None => {}
        }
        if let Some(v) = self.excluded_species {
            s.excluded = v;
        }
        Ok(())
    }
}

/// La disolución con los mismos nombres que aceptan las herramientas.
pub(super) fn describe(s: &System) -> Value {
    json!({
        "substances": s.inputs.iter()
            .map(|i| json!({ "name": i.name, "concentration_mol_l": i.total })).collect::<Vec<_>>(),
        "ph": match s.ph {
            Ph::Balance => json!("balance"),
            Ph::Fixed(x) => json!(x),
        },
        "pe": match s.pe {
            Pe::Off => json!("off"),
            Pe::Balance => json!("balance"),
            Pe::Fixed(x) => json!(x),
        },
        "coupled_elements": s.coupled,
        "fixed_activities": s.fixed.iter()
            .map(|i| json!({ "name": i.name, "log_activity": i.total })).collect::<Vec<_>>(),
        "gases": s.gases.iter()
            .map(|g| json!({ "name": g.name, "pressure_bar": g.pressure,
                             "volume_l_per_kg": g.volume })).collect::<Vec<_>>(),
        "solids": match &s.solids {
            Solids::None => json!("none"),
            Solids::All => json!("all"),
            Solids::List(v) => json!(v),
        },
        "temperature_c": s.celsius,
        "activity_model": serde_json::to_value(s.activity).unwrap_or_default(),
        "ionic_strength": s.ionic.map_or(json!("calculated"), num),
        "excluded_species": s.excluded,
        "custom_reactions": s.custom.iter()
            .map(|c| json!({ "name": c.name, "reaction": c.reaction, "log_k": c.log_k,
                             "delta_h_kj_mol": c.delta_h, "solid": c.solid, "source": c.source }))
            .collect::<Vec<_>>(),
    })
}

/// Comprueba la disolución, la deja en la ventana y la resuelve. Se guarda
/// aunque no converja, para poder corregirla con update_system.
fn settle(c: &Ctx, tool: &str, s: System, title: Option<String>) -> Res {
    if let Err(e) = Problem::build(&s) {
        let mut t = en(&e);
        if e.code == "unknown" {
            t.push_str(" Use search_species to find the exact name.");
        }
        return Err(format!("{t} Nothing was changed."));
    }
    let a = current(c);
    let mut b = (*a).clone();
    b.system = s;
    b.module = Module::Equilibrium;
    if let Some(t) = title {
        b.title = t;
        // Las notas de un ejemplo no describen la disolución nueva.
        let from_example = |e: &labaxis_core::examples::Example| e.about.contains(&&*a.notes);
        if labaxis_core::examples::all().iter().any(from_example) {
            b.notes.clear();
        }
    }
    let r = solve_one(c, &b, b.module, Slot::Equilibrium)?;
    commit(c, tool, &a, &b)?;
    let mut data = equilibrium::brief(&r, 10);
    data["system"] = describe(&b.system);
    let detail = equilibrium::line(&r);
    Ok(Out::new(answer(&r, data), detail))
}

#[derive(Deserialize, JsonSchema)]
struct DefineArgs {
    #[serde(flatten)]
    patch: Patch,
    /// Title of the project.
    title: Option<String>,
    /// Keep the user's own reactions of the current solution.
    #[serde(default)]
    keep_custom_reactions: bool,
}

fn define(c: &Ctx, a: DefineArgs) -> Res {
    if a.patch.substances.is_none() && a.patch.gases.is_none() {
        return Err("Give at least the substances, or an empty list for pure water.".into());
    }
    let mut s = System::default();
    if a.keep_custom_reactions {
        s.custom = current(c).system.custom.clone();
    }
    a.patch.apply(&mut s)?;
    settle(c, "define_system", s, a.title)
}

#[derive(Deserialize, JsonSchema)]
struct UpdateArgs {
    #[serde(flatten)]
    patch: Patch,
    /// Names of the substances to take out.
    #[serde(default)]
    remove_substances: Vec<String>,
    /// Names of the user's own species or solids to delete.
    #[serde(default)]
    remove_custom_reactions: Vec<String>,
}

fn update(c: &Ctx, a: UpdateArgs) -> Res {
    let mut s = current(c).system.clone();
    for n in &a.remove_substances {
        let before = s.inputs.len();
        s.inputs.retain(|i| i.name != n.trim());
        if s.inputs.len() == before {
            let list: Vec<&str> = s.inputs.iter().map(|i| i.name.as_str()).collect();
            return Err(format!(
                "\"{n}\" is not in the solution. It has: {}.",
                list.join(", ")
            ));
        }
    }
    for n in &a.remove_custom_reactions {
        let before = s.custom.len();
        s.custom.retain(|x| x.name != n.trim());
        if s.custom.len() == before {
            return Err(format!("There is no custom reaction named \"{n}\"."));
        }
    }
    a.patch.apply(&mut s)?;
    settle(c, "update_system", s, None)
}

#[derive(Deserialize, JsonSchema)]
struct CustomArgs {
    /// Species or solid that the reaction defines. It must appear in it with coefficient 1.
    name: String,
    /// Reaction written with the names of the database (acetate is "Acetate-"), such as "Cu+2 + 4 NH3 = Cu(NH3)4+2".
    reaction: String,
    /// log10 K of the reaction as written, at 25 °C and zero ionic strength.
    log_k: f64,
    /// Reaction enthalpy in kJ/mol, if known. Without it, results at other temperatures carry a
    /// warning.
    delta_h_kj_mol: Option<f64>,
    /// True if it is a solid phase.
    #[serde(default)]
    solid: bool,
    /// Where the constant comes from: publication, book or database.
    source: String,
}

fn custom(c: &Ctx, a: CustomArgs) -> Res {
    if a.source.trim().is_empty() {
        return Err("The source of the constant is mandatory.".into());
    }
    let mut s = current(c).system.clone();
    let new = Custom {
        name: a.name.trim().into(),
        reaction: a.reaction.trim().into(),
        log_k: a.log_k,
        delta_h: a.delta_h_kj_mol,
        solid: a.solid,
        source: a.source.trim().into(),
    };
    match s.custom.iter_mut().find(|x| x.name == new.name) {
        Some(x) => *x = new,
        None => s.custom.push(new),
    }
    settle(c, "add_custom_reaction", s, None)
}
