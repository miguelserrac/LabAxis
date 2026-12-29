//! Resultados en JSON: estado, constantes, resúmenes y páginas.

use super::*;
use labaxis_core::table::{self, Cell, Table};
use labaxis_data::{base, cite, Kind, Review};
use labaxis_solve::build::Constant;

/// Constantes que acompañan a una respuesta; las demás, en get_provenance.
const MAX_CONSTANTS: usize = 40;
/// Series que se resumen y que salen en las filas si no se piden otras.
const MAX_SUMMARY: usize = 12;
const MAX_COLUMNS: usize = 8;
pub(super) const NOT_RECORDED: &str = "not recorded";

/// Seis cifras significativas: de sobra para leer y corto de transmitir.
pub(super) fn num(x: f64) -> Value {
    if x == 0.0 || !x.is_finite() {
        return if x == 0.0 { json!(0.0) } else { Value::Null };
    }
    json!(format!("{x:.5e}").parse::<f64>().unwrap_or(x))
}

pub(super) fn opt(x: Option<f64>) -> Value {
    x.map_or(Value::Null, num)
}

pub(super) fn recorded(x: Option<f64>) -> Value {
    x.map_or_else(|| NOT_RECORDED.into(), num)
}

fn text_or(s: &str, other: &str) -> Value {
    if s.trim().is_empty() {
        other.into()
    } else {
        s.into()
    }
}

/// Fuente de una constante, con su cita.
pub(super) fn source(code: &str) -> String {
    cite(&base().source(code), Lang::En)
}

pub(super) fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Couple => "redox_couple",
        Kind::Aqueous => "aqueous",
        Kind::Gas => "gas",
        Kind::Solid => "solid",
    }
}

pub(super) fn constant(c: &Constant) -> Value {
    let mut v = json!({
        "name": c.name,
        "kind": kind(c.kind),
        "reaction": c.reaction,
        "log_k_25c_i0": num(c.log_k),
        "log_k_used": num(c.log_k_t),
        "delta_h_kj_mol": recorded(c.delta_h),
        "source": table::cite_of(c, &c.source, Lang::En),
        "id": text_or(&c.id, NOT_RECORDED),
        "database": if c.review == Review::User { "user" } else { &c.database },
        "review": table::review_name(c.review, Lang::En),
    });
    if c.uncorrected {
        v["temperature_correction"] = "none: its enthalpy is not recorded".into();
    }
    if !c.correction.is_empty() {
        v["correction"] = table::cite_of(c, &c.correction, Lang::En).into();
    }
    v
}

fn messages(list: &[Msg]) -> Value {
    list.iter()
        .map(|m| json!({ "code": m.code, "text": en(m) }))
        .collect()
}

/// Estado, avisos y constantes delante de los datos propios de la herramienta.
pub(super) fn answer(r: &Results, data: Value) -> Value {
    let (warnings, notes) = jobs::messages(r);
    let used = jobs::constants(r);
    let mut v = json!({
        "status": word(r),
        "warnings": messages(&warnings),
        "notes": messages(&notes),
    });
    if let (Value::Object(v), Value::Object(d)) = (&mut v, data) {
        v.extend(d);
    }
    put_constants(&mut v, &used);
    v
}

pub(super) fn put_constants(v: &mut Value, used: &[Constant]) {
    v["constants"] = used.iter().take(MAX_CONSTANTS).map(constant).collect();
    if used.len() > MAX_CONSTANTS {
        v["constants_omitted"] = (used.len() - MAX_CONSTANTS).into();
        v["constants_hint"] =
            "Call get_provenance without a name to page through all of them.".into();
    }
}

/// Respuesta de una propuesta sin solución: nada cambia y no hay números.
pub(super) fn unsolved(r: &Results) -> Out {
    let v = answer(
        r,
        json!({ "applied": false, "message": "No solution: the project was not changed." }),
    );
    let why = jobs::messages(r).0;
    Out::new(v, why.first().map(en).unwrap_or_default())
}

// Página de una serie larga.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
pub(super) struct Page {
    /// First row to return, from 0. Repeat the call with next_offset to read on.
    #[serde(default)]
    pub offset: usize,
    /// Rows to return, 0 to 500; 20 by default.
    #[schemars(range(min = 0, max = 500))]
    pub limit: Option<usize>,
    /// Columns (species) to include in the rows. By default, the 8 with the largest values.
    pub series: Option<Vec<String>>,
}

fn cell(c: &Cell) -> Value {
    match c {
        Cell::Empty => Value::Null,
        Cell::Num(x) => num(*x),
        Cell::Text(s) => json!(s),
    }
}

fn number(c: &Cell) -> Option<f64> {
    match c {
        Cell::Num(x) => Some(*x),
        _ => None,
    }
}

/// Mayor valor de una columna.
fn top(t: &Table, j: usize) -> f64 {
    let v = t.rows.iter().filter_map(|r| number(&r[j]));
    v.fold(f64::NEG_INFINITY, f64::max)
}

/// Columnas de datos de mayor a menor valor máximo.
fn ranked(t: &Table) -> Vec<usize> {
    let first = t.melt.as_ref().map_or(t.columns.len(), |m| m.0);
    let mut v: Vec<(f64, usize)> = (first..t.columns.len()).map(|j| (top(t, j), j)).collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

/// Filas pedidas de una tabla, con la siguiente posición si quedan más.
pub(super) fn page(t: &Table, p: &Page) -> Result<Value, String> {
    let limit = p.limit.unwrap_or(20);
    if limit > 500 {
        return Err("limit must be between 0 and 500.".into());
    }
    let fixed = t.melt.as_ref().map_or(t.columns.len(), |m| m.0);
    let mut columns: Vec<usize> = (0..fixed).collect();
    let all = ranked(t);
    match &p.series {
        Some(names) if fixed < t.columns.len() => {
            for n in names {
                let j = (fixed..t.columns.len()).find(|j| t.columns[*j] == *n);
                let j = j.ok_or_else(|| {
                    format!(
                        "There is no series \"{n}\". Available: {}.",
                        t.columns[fixed..].join(", ")
                    )
                })?;
                if !columns.contains(&j) {
                    columns.push(j);
                }
            }
        }
        _ => {
            let mut v: Vec<usize> = all.iter().copied().take(MAX_COLUMNS).collect();
            v.sort_unstable();
            columns.extend(v);
        }
    }
    let rows: Vec<Value> = t
        .rows
        .iter()
        .skip(p.offset)
        .take(limit)
        .map(|r| columns.iter().map(|j| cell(&r[*j])).collect())
        .collect();
    let next = p.offset + rows.len();
    let total = t.rows.len();
    Ok(json!({
        "columns": columns.iter().map(|j| &t.columns[*j]).collect::<Vec<_>>(),
        "rows": rows,
        "offset": p.offset,
        "total_rows": total,
        "next_offset": (next < total && next > p.offset).then_some(next),
    }))
}

/// Extremos de cada serie principal y los nombres de las demás.
pub(super) fn summary(t: &Table) -> Value {
    let all = ranked(t);
    let list: Vec<Value> = all
        .iter()
        .take(MAX_SUMMARY)
        .filter_map(|&j| {
            let v: Vec<(f64, f64)> = t
                .rows
                .iter()
                .filter_map(|r| Some((number(&r[0])?, number(&r[j])?)))
                .collect();
            let (first, last) = (v.first()?, v.last()?);
            let max = v.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
            let min = v.iter().min_by(|a, b| a.1.total_cmp(&b.1))?;
            Some(json!({
                "name": t.columns[j],
                "first": num(first.1),
                "last": num(last.1),
                "min": num(min.1),
                "max": num(max.1),
                "x_at_max": num(max.0),
            }))
        })
        .collect();
    let rest: Vec<&String> = all
        .iter()
        .skip(MAX_SUMMARY)
        .map(|j| &t.columns[*j])
        .collect();
    let mut v = json!({ "series": list });
    if !rest.is_empty() {
        v["other_series"] = json!(rest);
    }
    v
}

/// Tabla de un resultado por su identificador.
pub(super) fn find(d: &Document, r: &Results, id: &str) -> Option<Table> {
    let mut l = table::tables(d, r, Lang::En).into_iter();
    l.find(|t| t.id == id)
}

/// Nombre en inglés de una especie, si lo tiene.
pub(super) fn title(name: &str) -> &'static str {
    base().name(name, Lang::En)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn citations_are_in_english() {
        let codes = [
            "NIST46.2",
            "NIST46.3",
            "NIST46.4",
            "SCD2.62",
            "SCD3.02",
            "NIST2.1.1",
            "MTQ3.11",
            "Bard85",
            "Ba1987",
            "DHa1993",
            "Nord90",
            "PNL89",
            "LMa1987",
            "",
        ];
        let used: std::collections::BTreeSet<&str> = base()
            .reactions
            .iter()
            .flat_map(|r| [&r.source_k, &r.source_h])
            .map(|s| s.split(' ').next().unwrap_or(""))
            .collect();
        let why = labaxis_data::excluded();
        let texts = codes.into_iter().chain(used).map(source);
        for t in texts.chain(why.iter().map(|e| cite(e.2, Lang::En))) {
            let spanish = |w: &&str| format!(" {t} ").contains(*w);
            assert!(!t.contains(['á', 'é', 'í', 'ó', 'ú', 'ñ']), "{t}");
            assert!(
                ![" de ", " y ", " la ", " en ", " el "].iter().any(spanish),
                "{t}"
            );
        }
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!(num(1.234_567_89), json!(1.23457));
        assert_eq!(num(-0.0), json!(0.0));
        assert_eq!(num(f64::NAN), Value::Null);
        assert_eq!(recorded(None), json!("not recorded"));
    }
}
