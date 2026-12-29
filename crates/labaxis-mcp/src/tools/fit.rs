//! Presentación común de los ajustes.

use super::{show::num, *};
use labaxis_core::Outcome;
use labaxis_solve::fitting::FitReport;

pub(super) fn value(r: &Results, slot: Slot) -> Option<&FitReport> {
    match &**r.get(&slot)? {
        Outcome::Fit(c) => c.value.as_ref(),
        _ => None,
    }
}

/// Parámetros con su error, correlación y una página de residuos.
pub(super) fn describe(
    d: &Document,
    r: &Results,
    f: &FitReport,
    p: &Page,
) -> Result<Value, String> {
    let list: Vec<Value> = f
        .params
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "unit": p.unit,
                "value": num(p.value),
                "standard_error": num(p.error),
                "ci95": [num(p.low), num(p.high)],
                "start_value": num(p.start),
            })
        })
        .collect();
    let rows = |m: &[Vec<f64>]| -> Value {
        m.iter()
            .map(|r| r.iter().map(|x| num(*x)).collect::<Vec<_>>())
            .collect()
    };
    let mut v = json!({
        "parameters": list,
        "correlation_matrix": rows(&f.correlation),
        "r_squared": num(f.r2),
        "residual_standard_deviation": num(f.sigma),
        "sum_of_squares": num(f.sse),
        "degrees_of_freedom": f.dof,
        "iterations": f.iterations,
    });
    if let Some(t) = show::find(d, r, "residuals") {
        v["residuals"] = page(&t, p)?;
    }
    Ok(v)
}

pub(super) fn line(f: &FitReport) -> String {
    let one = |p: &labaxis_solve::fitting::Estimate| {
        format!("{} = {}", p.name, labaxis_chem::num::sig(p.value, 4))
    };
    f.params.iter().map(one).collect::<Vec<_>>().join(", ")
}
