//! Importación y exportación de archivos.

use super::{
    view::{LangArg, ShotArgs},
    *,
};
use crate::paths;
use labaxis_core::{document::ThermoKind, import, project, table};

/// Tamaño máximo de un CSV.
const MAX_CSV: u64 = 8 << 20;

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "import_data",
            "Import measured data",
            Effect::Edit,
            "Read measured data from a CSV file or from text and put them in the project, replacing \
             the ones of the same kind. Separator and decimal comma are detected. titration: volume \
             in mL and signal. kinetics: time in s and one column per species, or time, species and \
             concentration, with optional experiment and temperature columns. vant_hoff: \
             temperature in °C and log10 K.",
            import_data,
        ),
        tool(
            "export_data",
            "Export data",
            Effect::Files,
            "Write the results of a module to a file: .csv (UTF-8, comma, decimal point, one value \
             per row) with one table, or .json with all the tables, the status, the warnings and \
             the constants.",
            export_data,
        ),
        tool(
            "export_plot",
            "Export the plot",
            Effect::Files,
            "Write the plot of a module to a .png or .svg file.",
            export_plot,
        ),
        tool(
            "export_report",
            "Export a report",
            Effect::Files,
            "Write an .html report of a module, without scripts: inputs, results, plot, warnings, \
             constants and sources.",
            export_report,
        ),
    ]
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum DataKind {
    Titration,
    Kinetics,
    VantHoff,
}

#[derive(Deserialize, JsonSchema)]
struct ImportArgs {
    kind: DataKind,
    /// Absolute local path of a .csv, .tsv or .txt file.
    path: Option<String>,
    /// CSV text, instead of a file.
    text: Option<String>,
}

fn import_data(c: &Ctx, a: ImportArgs) -> Res {
    let (text, from) = match (&a.path, a.text) {
        (Some(p), None) => {
            let p = paths::check(p, &["csv", "tsv", "txt"], &c.folders)?;
            let t = project::read_text(&p, MAX_CSV).map_err(fail)?;
            (t, super::project::show(&p))
        }
        (None, Some(t)) => (t, "text".into()),
        _ => return Err("Give either path or text.".into()),
    };
    let old = current(c);
    let mut b = (*old).clone();
    let span = |v: &mut dyn Iterator<Item = f64>| {
        let (a, b) = v.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
            (a.min(x), b.max(x))
        });
        json!([show::num(a), show::num(b)])
    };
    let v = match a.kind {
        DataKind::Titration => {
            let (x, y) = import::titration(&text).map_err(fail)?;
            let v = json!({
                "points": x.len(),
                "volume_ml": span(&mut x.iter().copied()),
                "signal": span(&mut y.iter().copied()),
            });
            (b.titration.data.v, b.titration.data.y) = (x, y);
            b.module = Module::Titration;
            v
        }
        DataKind::Kinetics => {
            let list = import::kinetics(&text).map_err(fail)?;
            let v = json!({ "experiments": list.iter().map(|e| json!({
                "name": e.name,
                "temperature_c": e.celsius,
                "points": e.t.len(),
                "time_s": span(&mut e.t.iter().copied()),
                "species": e.series.iter().map(|s| &s.species).collect::<Vec<_>>(),
            })).collect::<Vec<_>>() });
            b.kinetics.data = list;
            b.module = Module::Kinetics;
            v
        }
        DataKind::VantHoff => {
            let p = import::pairs(&text).map_err(fail)?;
            let v = json!({
                "points": p.len(),
                "temperature_c": span(&mut p.iter().map(|p| p[0])),
                "log_k": span(&mut p.iter().map(|p| p[1])),
            });
            b.thermo.data = p;
            b.thermo.kind = ThermoKind::Fit;
            b.module = Module::Thermo;
            v
        }
    };
    b.views.remove(&b.module);
    commit(c, "import_data", &old, &b)?;
    let mut v = v;
    v["next_step"] = match a.kind {
        DataKind::Titration => "Choose what to fit with fit_titration.",
        DataKind::Kinetics => "Choose what to fit with fit_kinetics.",
        DataKind::VantHoff => "Get the fit with vant_hoff.",
    }
    .into();
    Ok(Out::new(v, from))
}

/// Módulo que se exporta, con sus resultados.
fn results(c: &Ctx, m: Option<ModuleArg>) -> Result<(Arc<Document>, Module, Results), String> {
    let d = current(c);
    let m = m.map_or(d.module, Module::from);
    let r = solve(c, &d, m)?;
    Ok((d, m, r))
}

fn write(p: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    project::write_atomic(p, bytes).map_err(fail)
}

fn has(p: &std::path::Path, ext: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn done(p: &std::path::Path, m: Module, r: &Results, bytes: usize, more: Value) -> Out {
    let mut v = json!({ "path": p, "bytes": bytes, "module": module_name(m) });
    equilibrium::merge(&mut v, more);
    Out::new(answer(r, v), super::project::show(p))
}

#[derive(Deserialize, JsonSchema)]
struct ExportDataArgs {
    /// Absolute local path ending in .csv or .json.
    path: String,
    /// By default, the module in the window.
    module: Option<ModuleArg>,
    /// Table for a .csv, by its id. By default, the main one. The answer lists the others;
    /// "constants" is always available when there are constants.
    table: Option<String>,
    /// Language of the column names; English by default.
    language: Option<LangArg>,
    #[serde(default)]
    overwrite: bool,
}

fn export_data(c: &Ctx, a: ExportDataArgs) -> Res {
    let p = paths::check_new(&a.path, &["csv", "json"], &c.folders, a.overwrite)?;
    let (d, m, r) = results(c, a.module)?;
    let l = a.language.map_or(Lang::En, Lang::from);
    if has(&p, "json") {
        if a.table.is_some() {
            return Err("table is only for .csv files; a .json has all of them.".into());
        }
        let text = table::json(&d, m, &r, l);
        write(&p, text.as_bytes())?;
        return Ok(done(&p, m, &r, text.len(), json!({})));
    }
    let mut list = table::tables(&d, &r, l);
    let used = jobs::constants(&r);
    if !used.is_empty() {
        list.push(table::constants(&used, l));
    }
    let ids: Vec<&str> = list.iter().map(|t| t.id).collect();
    let t = match &a.table {
        Some(id) => list.iter().find(|t| t.id == id.trim()),
        None => list.first(),
    };
    let t = t.ok_or_else(|| match &a.table {
        Some(id) if !ids.is_empty() => {
            format!("There is no table \"{id}\". Available: {}.", ids.join(", "))
        }
        _ => "This module has no results to export.".to_owned(),
    })?;
    let text = t.csv();
    write(&p, text.as_bytes())?;
    let more = json!({ "table": t.id, "tables": ids, "rows": t.long().rows.len() });
    Ok(done(&p, m, &r, text.len(), more))
}

#[derive(Deserialize, JsonSchema)]
struct ExportPlotArgs {
    /// Absolute local path ending in .png or .svg.
    path: String,
    /// By default, the module in the window.
    module: Option<ModuleArg>,
    #[serde(flatten)]
    shot: ShotArgs,
    #[serde(default)]
    overwrite: bool,
}

fn export_plot(c: &Ctx, a: ExportPlotArgs) -> Res {
    let p = paths::check_new(&a.path, &["png", "svg"], &c.folders, a.overwrite)?;
    let shot = a.shot.build()?;
    let (d, m, r) = results(c, a.module)?;
    if has(&p, "svg") {
        let text = c.host.svg(&d, m, &r, &shot)?;
        write(&p, text.as_bytes())?;
        return Ok(done(&p, m, &r, text.len(), json!({})));
    }
    let (png, size) = c.host.png(&d, m, &r, &shot)?;
    write(&p, &png)?;
    let more = json!({ "width": size[0], "height": size[1] });
    Ok(done(&p, m, &r, png.len(), more))
}

#[derive(Deserialize, JsonSchema)]
struct ExportReportArgs {
    /// Absolute local path ending in .html.
    path: String,
    /// By default, the module in the window.
    module: Option<ModuleArg>,
    /// By default, the language of the window.
    language: Option<LangArg>,
    #[serde(default)]
    overwrite: bool,
}

fn export_report(c: &Ctx, a: ExportReportArgs) -> Res {
    let p = paths::check_new(&a.path, &["html"], &c.folders, a.overwrite)?;
    let (d, m, r) = results(c, a.module)?;
    let text = c.host.report(&d, m, &r, a.language.map(Lang::from));
    write(&p, text.as_bytes())?;
    Ok(done(&p, m, &r, text.len(), json!({})))
}
