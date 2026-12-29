//! Equilibrio, diagramas de especies y de Pourbaix.

use super::{
    show::{num, opt, summary, title, unsolved},
    *,
};
use labaxis_core::document::DiagramKind;
use labaxis_solve::{
    build::Problem,
    diagram::{component_of, Diagram, Quantity, Variable},
    pourbaix::Pourbaix,
    system::Ph,
};

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "solve_equilibrium",
            "Solve the equilibrium",
            Effect::Edit,
            "Solve the current solution and show it in the window: pH, pe, ionic strength, species \
             with their molalities and activity coefficients, solids and gases with saturation \
             indices, and balances. Change the solution with define_system or update_system.",
            solve_now,
        ),
        tool(
            "speciation_diagram",
            "Speciation diagram",
            Effect::Edit,
            "Draw how the solution changes along an axis: fractions of a component (alpha), log \
             concentrations, solubility of a solid in excess, or buffer capacity. Arguments that \
             are left out keep the values of the current diagram. The answer summarises every \
             curve and gives one page of points.",
            diagram,
        ),
        tool(
            "pourbaix_diagram",
            "Pourbaix diagram",
            Effect::Edit,
            "Draw the pH-potential predominance diagram of an element of the current solution, with \
             its solids, ligands and the stability limits of water. The solids that may appear are \
             the ones allowed in the solution: set solids to \"all\" to see them. Arguments left \
             out keep the current values.",
            pourbaix,
        ),
    ]
}

/// Resultado del equilibrio; `None` sin solución.
fn value(r: &Results) -> Option<&labaxis_solve::report::Equilibrium> {
    match &**r.get(&Slot::Equilibrium)? {
        labaxis_core::Outcome::Equilibrium(c) => c.value.as_ref(),
        _ => None,
    }
}

/// Una línea para el registro.
pub(super) fn line(r: &Results) -> String {
    value(r).map_or_else(
        || super::word(r).to_owned(),
        |e| format!("pH {}", labaxis_chem::num::fixed(e.ph, 2)),
    )
}

/// Cifras principales y las `n` especies más abundantes.
pub(super) fn brief(r: &Results, n: usize) -> Value {
    page_of(r, 0, n)
}

fn page_of(r: &Results, offset: usize, limit: usize) -> Value {
    let Some(e) = value(r) else {
        return json!({});
    };
    let mut species: Vec<_> = e.species.iter().filter(|s| s.name != "e-").collect();
    species.sort_by(|a, b| b.molality.total_cmp(&a.molality));
    let rows: Vec<Value> = species
        .iter()
        .skip(offset)
        .take(limit)
        .map(|s| {
            json!({
                "name": s.name,
                "formula": labaxis_data::base().display(&s.name),
                "title": title(&s.name),
                "molality_mol_kg": num(s.molality),
                "log_activity": num(s.log_activity),
                "activity_coefficient": num(s.gamma),
            })
        })
        .collect();
    let next = offset + rows.len();
    let solids = e.phases.iter().filter(|p| !p.gas);
    let mut others: Vec<_> = solids.clone().filter(|p| p.moles.is_none()).collect();
    others.sort_by(|a, b| b.saturation.total_cmp(&a.saturation));
    json!({
        "ph": num(e.ph),
        "pe": opt(e.pe),
        "eh_v": opt(e.eh),
        "ionic_strength_mol_kg": num(e.ionic),
        "water_activity": num(e.water_activity),
        "charge_eq_kg": num(e.charge),
        "species": rows,
        "species_total": species.len(),
        "next_offset": (next < species.len()).then_some(next),
        "precipitated": solids.filter(|p| p.moles.is_some())
            .map(|p| json!({ "name": p.name, "formula": p.formula, "mol_kg": opt(p.moles),
                             "saturation_index": num(p.saturation) }))
            .collect::<Vec<_>>(),
        "saturation_indices": others.iter().take(12)
            .map(|p| json!({ "name": p.name, "formula": p.formula,
                             "saturation_index": num(p.saturation) }))
            .collect::<Vec<_>>(),
        "gases": e.phases.iter().filter(|p| p.gas)
            .map(|p| json!({ "name": p.name, "log_pressure_bar": num(p.saturation),
                             "mol_kg": opt(p.moles) }))
            .collect::<Vec<_>>(),
        "balances": e.components.iter()
            .map(|x| json!({ "component": x.name, "total_mol_kg": num(x.total),
                             "dissolved_mol_kg": num(x.dissolved) }))
            .collect::<Vec<_>>(),
        "checks": {
            "mass_balance_relative_error": num(e.mass_error),
            "charge_balance_relative_error": num(e.charge_error),
        },
    })
}

#[derive(Deserialize, JsonSchema)]
struct SolveArgs {
    /// First species to return, from 0, sorted by concentration.
    #[serde(default)]
    offset: usize,
    /// Species to return, 1 to 200; 30 by default.
    #[schemars(range(min = 1, max = 200))]
    limit: Option<usize>,
}

fn solve_now(c: &Ctx, a: SolveArgs) -> Res {
    let limit = a.limit.unwrap_or(30);
    if !(1..=200).contains(&limit) {
        return Err("limit must be between 1 and 200.".into());
    }
    let old = current(c);
    let mut d = (*old).clone();
    d.module = Module::Equilibrium;
    let r = solve_one(c, &d, d.module, Slot::Equilibrium)?;
    commit(c, "solve_equilibrium", &old, &d)?;
    Ok(Out::new(answer(&r, page_of(&r, a.offset, limit)), line(&r)))
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum QuantityArg {
    /// Fraction of each species of a component.
    Fraction,
    /// log10 of the molality of every species.
    LogC,
    /// log10 of the total dissolved in the presence of a solid in excess.
    Solubility,
    /// Buffer capacity in mol/kg per pH unit, against pH.
    BufferCapacity,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum AxisArg {
    Ph,
    Pe,
    /// -log10 of the free activity of a component, such as pCl.
    PFree,
    /// log10 of the total concentration of a substance of the solution.
    LogTotal,
    /// Temperature in °C.
    Temperature,
}

#[derive(Deserialize, JsonSchema)]
struct DiagramArgs {
    quantity: Option<QuantityArg>,
    /// Component whose species are drawn, such as "PO4-3", or the solid in solubility diagrams.
    target: Option<String>,
    /// Horizontal axis.
    variable: Option<AxisArg>,
    /// Component for p_free, or substance for log_total.
    variable_species: Option<String>,
    /// Start of the axis.
    from: Option<f64>,
    /// End of the axis.
    to: Option<f64>,
    /// Points before refinement, 20 to 600.
    #[schemars(range(min = 20, max = 600))]
    points: Option<usize>,
    #[serde(flatten)]
    page: Page,
}

/// Aplica los argumentos sobre el diagrama actual.
fn setup(d: &mut Diagram, a: &DiagramArgs) -> Result<(), String> {
    if let Some(q) = a.quantity {
        d.quantity = match q {
            QuantityArg::Fraction => Quantity::Fraction,
            QuantityArg::LogC => Quantity::LogC,
            QuantityArg::Solubility => Quantity::Solubility,
            QuantityArg::BufferCapacity => Quantity::Buffer,
        };
        // La capacidad tampón solo tiene sentido frente al pH.
        if d.quantity == Quantity::Buffer && a.variable.is_none() && d.variable != Variable::Ph {
            d.variable = Variable::Ph;
            (d.from, d.to) = (0.0, 14.0);
        }
    }
    if let Some(v) = a.variable {
        let named = || {
            a.variable_species
                .as_ref()
                .map(|s| s.trim().to_owned())
                .ok_or("variable_species is needed with p_free and log_total.")
        };
        let new = match v {
            AxisArg::Ph => Variable::Ph,
            AxisArg::Pe => Variable::Pe,
            AxisArg::PFree => Variable::Free(named()?),
            AxisArg::LogTotal => Variable::LogTotal(named()?),
            AxisArg::Temperature => Variable::Celsius,
        };
        if std::mem::discriminant(&new) != std::mem::discriminant(&d.variable) {
            (d.from, d.to) = match new {
                Variable::Ph | Variable::Free(_) => (0.0, 14.0),
                Variable::Pe => (-10.0, 20.0),
                Variable::LogTotal(_) => (-6.0, 0.0),
                Variable::Celsius => (0.0, 100.0),
            };
        }
        d.variable = new;
    } else if a.variable_species.is_some() {
        return Err("variable_species needs variable to be p_free or log_total.".into());
    }
    if let Some(x) = a.from {
        d.from = x;
    }
    if let Some(x) = a.to {
        d.to = x;
    }
    if let Some(n) = a.points {
        if !(20..=600).contains(&n) {
            return Err("points must be between 20 and 600.".into());
        }
        d.points = n;
    }
    if let Some(t) = &a.target {
        d.target = t.trim().to_owned();
    }
    Ok(())
}

/// Sustituye el objetivo por el componente que de verdad se dibuja, y rechaza
/// uno que no esté en la disolución.
fn check_target(b: &mut Document, given: bool) -> Result<(), String> {
    let mut s = b.system.clone();
    let d = &mut b.diagrams.curves;
    let extra = match &d.variable {
        Variable::Free(n) => vec![n.clone()],
        Variable::Ph => {
            s.ph = Ph::Fixed(7.0);
            Vec::new()
        }
        _ => Vec::new(),
    };
    let p = Problem::with_components(&s, &extra).map_err(fail)?;
    match d.quantity {
        Quantity::Fraction => {
            let main = |j: &usize| *j != p.hydrogen && Some(*j) != p.electron;
            let j = component_of(&p, &d.target);
            if j.is_none() && given {
                let list = (0..p.components.len()).filter(main);
                let list: Vec<&str> = list.map(|j| p.components[j].name.as_str()).collect();
                return Err(format!(
                    "\"{}\" is not a component of the solution. Components: {}.",
                    d.target,
                    list.join(", ")
                ));
            }
            if let Some(j) = j.or_else(|| (0..p.components.len()).find(main)) {
                d.target.clone_from(&p.components[j].name);
            }
        }
        Quantity::Solubility => {
            let solids = p.phases.iter().filter(|f| !f.gas);
            let list: Vec<&str> = solids.map(|f| f.name.as_str()).collect();
            if !list.contains(&d.target.as_str()) {
                return Err(format!(
                    "target must be a solid that can form in this solution: {}.",
                    list.join(", ")
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

/// El diagrama con los nombres que aceptan las herramientas.
pub(super) fn describe_curves(d: &Diagram) -> Value {
    let (variable, species) = match &d.variable {
        Variable::Ph => ("ph", None),
        Variable::Pe => ("pe", None),
        Variable::Free(n) => ("p_free", Some(n)),
        Variable::LogTotal(n) => ("log_total", Some(n)),
        Variable::Celsius => ("temperature", None),
    };
    json!({
        "quantity": match d.quantity {
            Quantity::Fraction => "fraction",
            Quantity::LogC => "log_c",
            Quantity::Solubility => "solubility",
            Quantity::Buffer => "buffer_capacity",
        },
        "target": d.target,
        "variable": variable,
        "variable_species": species,
        "from": d.from,
        "to": d.to,
        "points": d.points,
    })
}

pub(super) fn describe_pourbaix(d: &Pourbaix) -> Value {
    json!({ "element": d.element, "ph": d.ph, "eh_v": d.eh, "resolution": d.resolution })
}

fn diagram(c: &Ctx, a: DiagramArgs) -> Res {
    let old = current(c);
    let mut b = (*old).clone();
    b.module = Module::Diagrams;
    b.diagrams.kind = DiagramKind::Curves;
    setup(&mut b.diagrams.curves, &a)?;
    check_target(&mut b, a.target.is_some())?;
    let q = b.diagrams.curves.clone();
    if q != old.diagrams.curves || old.diagrams.kind != b.diagrams.kind {
        // El encuadre anterior era de otra gráfica.
        b.views.remove(&Module::Diagrams);
    }
    let (r, good) = propose(c, &b, Slot::Curves)?;
    if !good {
        return Ok(unsolved(&r));
    }
    let t = show::find(&b, &r, "diagram").ok_or("There is nothing to draw.")?;
    let mut v = json!({ "diagram": describe_curves(&q), "gaps": 0 });
    if let Some(labaxis_core::Outcome::Curves(x)) = r.get(&Slot::Curves).map(|o| &**o) {
        v["gaps"] = x.value.as_ref().map_or(0, |x| x.gaps).into();
    }
    merge(&mut v, summary(&t));
    v["points"] = page(&t, &a.page)?;
    let n = t.columns.len() - 1;
    commit(c, "speciation_diagram", &old, &b)?;
    Ok(Out::new(
        answer(&r, v),
        format!("{} · {n} series", t.columns[0]),
    ))
}

pub(super) fn merge(a: &mut Value, b: Value) {
    if let (Value::Object(a), Value::Object(b)) = (a, b) {
        a.extend(b);
    }
}

#[derive(Deserialize, JsonSchema)]
struct PourbaixArgs {
    /// Symbol of an element of the solution with several oxidation states, such as "Fe".
    element: Option<String>,
    /// pH range, within -3 and 17.
    ph: Option<[f64; 2]>,
    /// Potential range in V against the standard hydrogen electrode.
    eh_v: Option<[f64; 2]>,
    /// Cells per side at the finest level: 64, 128, 256, 512 or 1024.
    resolution: Option<usize>,
    /// First point of the boundaries to return, from 0.
    #[serde(default)]
    offset: usize,
    /// Boundary points to return, 0 to 500; 0 by default. The regions are always complete.
    #[schemars(range(min = 0, max = 500))]
    limit: Option<usize>,
}

fn pourbaix(c: &Ctx, a: PourbaixArgs) -> Res {
    let old = current(c);
    let mut b = (*old).clone();
    b.module = Module::Diagrams;
    b.diagrams.kind = DiagramKind::Pourbaix;
    let q = &mut b.diagrams.pourbaix;
    if let Some(e) = a.element {
        q.element = e.trim().into();
    }
    if let Some(x) = a.ph {
        q.ph = x;
    }
    if let Some(x) = a.eh_v {
        q.eh = x;
    }
    if let Some(n) = a.resolution {
        if !(64..=1024).contains(&n) || !n.is_power_of_two() {
            return Err("resolution must be 64, 128, 256, 512 or 1024.".into());
        }
        q.resolution = n;
    }
    let q = q.clone();
    if q != old.diagrams.pourbaix || old.diagrams.kind != b.diagrams.kind {
        b.views.remove(&Module::Diagrams);
    }
    let (r, good) = propose(c, &b, Slot::Pourbaix)?;
    let map = match r.get(&Slot::Pourbaix).map(|o| &**o) {
        Some(labaxis_core::Outcome::Pourbaix(x)) => x.value.as_ref(),
        _ => None,
    };
    let (true, Some(m)) = (good, map) else {
        return Ok(unsolved(&r));
    };
    let regions: Vec<Value> = m
        .regions
        .iter()
        .map(|z| {
            json!({
                "species": z.name,
                "title": title(&z.name),
                "state": if z.solid { "solid" } else { "aqueous" },
                "area_fraction": num(z.area),
                "inside_point": { "ph": num(z.at[0]), "eh_v": num(z.at[1]) },
            })
        })
        .collect();
    let line =
        |l: [[f64; 2]; 2]| -> Value { l.iter().map(|p| json!([num(p[0]), num(p[1])])).collect() };
    let n = regions.len();
    let mut v = json!({
        "diagram": describe_pourbaix(&q),
        "regions": regions,
        "water_limits_ph_eh": { "oxygen": line(m.water[0]), "hydrogen": line(m.water[1]) },
        "equilibria_solved": m.solved,
    });
    if let Some(t) = show::find(&b, &r, "boundaries") {
        let p = Page {
            offset: a.offset,
            limit: Some(a.limit.unwrap_or(0)),
            series: None,
        };
        v["boundaries"] = page(&t, &p)?;
    }
    commit(c, "pourbaix_diagram", &old, &b)?;
    Ok(Out::new(
        answer(&r, v),
        format!("{} · {n} regions", q.element),
    ))
}
