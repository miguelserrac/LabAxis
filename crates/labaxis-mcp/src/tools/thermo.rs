//! Termoquímica: magnitudes de reacción y K(T).

use super::{
    equilibrium::merge,
    show::{num, opt, summary, unsolved},
    *,
};
use labaxis_core::{document::ThermoKind, Outcome};
use labaxis_solve::thermo::Values;

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "reaction_thermo",
            "Reaction thermochemistry",
            Effect::Edit,
            "Standard enthalpy, entropy, Gibbs energy, heat capacity and log K of a balanced \
             reaction at 25 °C and 1 bar, from the NBS tables (NIST) and, when possible, also from \
             the constants of the equilibrium database. Write the states: \"CaCO3(s, calcite) = \
             CaO(s) + CO2(g)\", \"H+ + OH- = H2O(l)\". search_species lists the substances of the \
             NBS tables.",
            reaction,
        ),
        tool(
            "vant_hoff",
            "Van 't Hoff",
            Effect::Edit,
            "log K against temperature. Give log_k and delta_h_kj_mol to draw the curve, with an \
             optional constant delta_cp; or give data as [temperature in °C, log K] pairs to fit \
             the reaction enthalpy and entropy.",
            vant_hoff,
        ),
    ]
}

#[derive(Deserialize, JsonSchema)]
struct ReactionArgs {
    /// Balanced reaction with the state of each substance; by default, the one in the project.
    equation: Option<String>,
}

fn values(v: &Option<Values>) -> Value {
    v.as_ref().map_or(Value::Null, |v| {
        json!({
            "delta_h_kj_mol": opt(v.dh),
            "delta_s_j_mol_k": opt(v.ds),
            "delta_g_kj_mol": opt(v.dg),
            "delta_cp_j_mol_k": opt(v.dcp),
            "log_k": opt(v.log_k),
        })
    })
}

fn reaction(c: &Ctx, a: ReactionArgs) -> Res {
    let old = current(c);
    let mut b = (*old).clone();
    b.module = Module::Thermo;
    b.thermo.kind = ThermoKind::Reaction;
    if let Some(e) = a.equation {
        b.thermo.equation = e.trim().into();
    }
    if b.thermo.equation.is_empty() {
        return Err("Give the reaction, such as \"H+ + OH- = H2O(l)\".".into());
    }
    let (r, good) = propose(c, &b, Slot::Reaction)?;
    let found = match r.get(&Slot::Reaction).map(|o| &**o) {
        Some(Outcome::Reaction(x)) => x.value.as_ref(),
        _ => None,
    };
    let (true, Some(x)) = (good, found) else {
        return Ok(unsolved(&r));
    };
    let terms: Vec<Value> = x
        .terms
        .iter()
        .map(|t| {
            json!({
                "coefficient": num(t.coeff),
                "formula": t.formula,
                "state": t.state,
                "name": t.name,
                "delta_f_h_kj_mol": opt(t.delta_h),
                "delta_f_g_kj_mol": opt(t.delta_g),
                "s_j_mol_k": opt(t.entropy),
                "cp_j_mol_k": opt(t.cp),
                "published_erratum_applied": t.erratum,
            })
        })
        .collect();
    let mut v = json!({
        "equation": x.equation,
        "temperature_c": 25.0,
        "nbs_tables": values(&x.nbs),
        "equilibrium_database": values(&x.base),
        "substances": terms,
    });
    if x.nbs.is_some() {
        v["nbs_source"] = NBS.into();
    }
    commit(c, "reaction_thermo", &old, &b)?;
    Ok(Out::new(answer(&r, v), x.equation.clone()))
}

pub(super) const NBS: &str =
    "NBS Tables of Chemical Thermodynamic Properties, digitized with errata by NIST: \
     https://data.nist.gov/od/id/mds2-2124";

#[derive(Deserialize, JsonSchema)]
struct HoffArgs {
    /// log10 K at the reference temperature.
    log_k: Option<f64>,
    /// Reference temperature in °C; 25 unless changed.
    reference_c: Option<f64>,
    /// Reaction enthalpy in kJ/mol at the reference temperature.
    delta_h_kj_mol: Option<f64>,
    /// Reaction heat capacity in J/(mol K), taken as constant; 0 by default.
    delta_cp_j_mol_k: Option<f64>,
    /// Start of the temperature range in °C.
    from_c: Option<f64>,
    /// End of the temperature range in °C.
    to_c: Option<f64>,
    /// Measured pairs [temperature in °C, log10 K] to fit. It cannot be mixed with the values of
    /// a curve.
    data: Option<Vec<[f64; 2]>>,
    /// Also fit the heat capacity; it needs at least four temperatures.
    fit_delta_cp: Option<bool>,
    #[serde(flatten)]
    page: Page,
}

fn vant_hoff(c: &Ctx, a: HoffArgs) -> Res {
    let old = current(c);
    let mut b = (*old).clone();
    b.module = Module::Thermo;
    let curve = [
        a.log_k,
        a.reference_c,
        a.delta_h_kj_mol,
        a.delta_cp_j_mol_k,
        a.from_c,
        a.to_c,
    ];
    let curve = curve.iter().any(Option::is_some);
    let fit_it = a.data.is_some() || a.fit_delta_cp.is_some();
    if curve && fit_it {
        return Err("Give either the values of a curve or data to fit, not both.".into());
    }
    let t = &mut b.thermo;
    if fit_it || (!curve && t.kind == ThermoKind::Fit) {
        t.kind = ThermoKind::Fit;
        if let Some(d) = a.data {
            t.data = d;
        }
        if let Some(x) = a.fit_delta_cp {
            t.with_dcp = x;
        }
        if t.data.is_empty() {
            return Err("There are no data to fit: pass data or use import_data.".into());
        }
    } else {
        t.kind = ThermoKind::Curve;
        let v = &mut t.curve;
        v.log_k = a.log_k.unwrap_or(v.log_k);
        v.reference = a.reference_c.unwrap_or(v.reference);
        v.dh = a.delta_h_kj_mol.unwrap_or(v.dh);
        v.dcp = a.delta_cp_j_mol_k.unwrap_or(v.dcp);
        v.from = a.from_c.unwrap_or(v.from);
        v.to = a.to_c.unwrap_or(v.to);
    }
    if b.thermo != old.thermo {
        b.views.remove(&Module::Thermo);
    }
    if b.thermo.kind == ThermoKind::Fit {
        let (r, good) = propose(c, &b, Slot::ThermoFit)?;
        let (true, Some(f)) = (good, fit::value(&r, Slot::ThermoFit)) else {
            return Ok(unsolved(&r));
        };
        let v = fit::describe(&b, &r, f, &a.page)?;
        commit(c, "vant_hoff", &old, &b)?;
        return Ok(Out::new(answer(&r, v), fit::line(f)));
    }
    let (r, good) = propose(c, &b, Slot::Temperatures)?;
    let (true, Some(t)) = (good, show::find(&b, &r, "temperatures")) else {
        return Ok(unsolved(&r));
    };
    let k = &b.thermo.curve;
    let mut v = json!({
        "log_k": num(k.log_k),
        "reference_c": num(k.reference),
        "delta_h_kj_mol": num(k.dh),
        "delta_cp_j_mol_k": num(k.dcp),
    });
    let wide = labaxis_core::table::Table {
        melt: Some((1, String::new(), String::new())),
        ..t.clone()
    };
    merge(&mut v, summary(&wide));
    v["points"] = page(&t, &a.page)?;
    commit(c, "vant_hoff", &old, &b)?;
    Ok(Out::new(
        answer(&r, v),
        format!("{} to {} °C", num(k.from), num(k.to)),
    ))
}
