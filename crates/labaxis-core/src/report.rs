//! Informe en HTML, sin guiones ni recursos externos.

use crate::{
    calc::CalcResult,
    document::{CalcKind, DiagramKind, Document, Module, ThermoKind},
    jobs::{self, Outcome, Results},
    plot::figure,
    scene::{self, Style},
    svg::{self, escape},
    table::{self, constants, status_name, tables, Table},
};
use labaxis_chem::{num, pretty, Lang};
use labaxis_data::{base, BASE_VERSION};
use labaxis_solve::{
    activity::Activity,
    report::Status,
    system::{Pe, Ph, Solids, System},
    titration::Signal,
};
use std::fmt::Write;

/// Filas de una tabla que entran en el informe.
const MAX_ROWS: usize = 60;

pub fn activity_name(a: Activity, l: Lang) -> &'static str {
    match a {
        Activity::Ideal => l.t("Ideal (sin correcciones)", "Ideal (no corrections)"),
        Activity::Limiting => l.t("Debye-Hückel, ley límite", "Debye-Hückel limiting law"),
        Activity::Extended => l.t("Debye-Hückel extendida", "Extended Debye-Hückel"),
        Activity::Davies => "Davies",
    }
}

fn system(s: &System, l: Lang) -> Vec<(String, String)> {
    let mut v = Vec::new();
    let mut add = |k: &str, t: String| v.push((k.to_owned(), t));
    let list: Vec<String> = s
        .inputs
        .iter()
        .map(|i| {
            let n = if base().master(&i.name).is_some() {
                base().display(&i.name)
            } else {
                pretty(&i.name)
            };
            format!("{n} {} mol/L", num::exact(i.total))
        })
        .collect();
    add(
        l.t("Sustancias", "Substances"),
        if list.is_empty() {
            l.t("agua pura", "pure water").into()
        } else {
            list.join("; ")
        },
    );
    add(
        "pH",
        match s.ph {
            Ph::Balance => l.t("por balance de carga", "from charge balance").into(),
            Ph::Fixed(x) => format!("{} {}", l.t("fijo en", "fixed at"), num::exact(x)),
        },
    );
    match s.pe {
        Pe::Off => {}
        Pe::Balance => add(
            "pe",
            l.t("por balance de electrones", "from electron balance")
                .into(),
        ),
        Pe::Fixed(x) => add(
            "pe",
            format!("{} {}", l.t("fijo en", "fixed at"), num::exact(x)),
        ),
    }
    if !s.coupled.is_empty() {
        add(
            l.t("Redox en equilibrio", "Redox at equilibrium"),
            s.coupled.join(", "),
        );
    }
    for g in &s.gases {
        let kind = match g.volume {
            None => l.t("sistema abierto", "open system").to_owned(),
            Some(v) => format!("{} L", num::exact(v)),
        };
        add(
            &base().display(&g.name),
            format!("{} bar, {kind}", num::exact(g.pressure)),
        );
    }
    add(
        l.t("Sólidos permitidos", "Allowed solids"),
        match &s.solids {
            Solids::None => l.t("ninguno", "none").into(),
            Solids::All => l.t("todos", "all").into(),
            Solids::List(v) => v.join(", "),
        },
    );
    add(
        l.t("Temperatura", "Temperature"),
        format!("{} °C", num::exact(s.celsius)),
    );
    add(
        l.t("Actividad", "Activity"),
        activity_name(s.activity, l).into(),
    );
    if let Some(i) = s.ionic {
        add(
            l.t("Fuerza iónica impuesta", "Imposed ionic strength"),
            format!("{} mol/kg", num::exact(i)),
        );
    }
    if !s.excluded.is_empty() {
        add(
            l.t("Especies excluidas", "Excluded species"),
            s.excluded.join(", "),
        );
    }
    for c in &s.custom {
        add(
            l.t("Constante propia", "Own constant"),
            format!(
                "{} · log K = {} · {}",
                c.reaction,
                num::exact(c.log_k),
                c.source
            ),
        );
    }
    v
}

/// Datos de partida de un módulo, en pares de nombre y valor.
pub fn inputs(d: &Document, m: Module, l: Lang) -> Vec<(String, String)> {
    let mut v = Vec::new();
    if matches!(
        m,
        Module::Equilibrium | Module::Diagrams | Module::Titration
    ) {
        v = system(&d.system, l);
    }
    let mut add = |k: &str, t: String| v.push((k.to_owned(), t));
    match m {
        Module::Equilibrium => {}
        Module::Diagrams => match d.diagrams.kind {
            DiagramKind::Curves => {
                let q = &d.diagrams.curves;
                let a = crate::plot::variable_axis(&q.variable, [q.from, q.to], l);
                add(
                    &a.short,
                    format!("{} – {}", num::exact(q.from), num::exact(q.to)),
                );
            }
            DiagramKind::Pourbaix => {
                let q = &d.diagrams.pourbaix;
                add(l.t("Elemento", "Element"), q.element.clone());
            }
        },
        Module::Titration => {
            let t = &d.titration.setup;
            add(
                l.t("Volumen de muestra", "Sample volume"),
                format!("{} mL", num::exact(t.volume)),
            );
            let list: Vec<String> = t
                .titrant
                .iter()
                .map(|i| format!("{} {} mol/L", pretty(&i.name), num::exact(i.total)))
                .collect();
            add(l.t("Valorante", "Titrant"), list.join("; "));
            add(
                l.t("Señal", "Signal"),
                match &t.signal {
                    Signal::Ph => "pH".into(),
                    Signal::Potential => "Eh".into(),
                    Signal::Free(n) => format!("p{}", base().display(n)),
                },
            );
        }
        Module::Kinetics => {
            let k = &d.kinetics.setup;
            for line in k.reactions.lines().filter(|l| !l.trim().is_empty()) {
                add(l.t("Reacción", "Reaction"), line.trim().into());
            }
            let list: Vec<String> = k
                .initial
                .iter()
                .map(|i| format!("[{}]₀ = {} mol/L", i.name, num::exact(i.total)))
                .collect();
            add(
                l.t("Concentraciones iniciales", "Initial concentrations"),
                list.join("; "),
            );
            add(
                l.t("Temperatura", "Temperature"),
                format!("{} °C", num::exact(k.celsius)),
            );
        }
        Module::Thermo => match d.thermo.kind {
            ThermoKind::Reaction => add(l.t("Reacción", "Reaction"), d.thermo.equation.clone()),
            ThermoKind::Curve => {
                let c = &d.thermo.curve;
                add(
                    "log K",
                    format!("{} ({} °C)", num::exact(c.log_k), num::exact(c.reference)),
                );
                add("ΔH°", format!("{} kJ/mol", num::exact(c.dh)));
                add("ΔCp", format!("{} J/(mol·K)", num::exact(c.dcp)));
            }
            ThermoKind::Fit => add(
                l.t("Datos", "Data"),
                format!("{} log K(T)", d.thermo.data.len()),
            ),
        },
        Module::Calc => match d.calc.kind {
            CalcKind::MolarMass => add(l.t("Fórmula", "Formula"), d.calc.formula.clone()),
            CalcKind::Balance | CalcKind::Yield => {
                add(l.t("Ecuación", "Equation"), d.calc.equation.clone())
            }
            _ => {}
        },
    }
    v
}

/// Qué significa cada estado.
pub fn status_help(s: Status, l: Lang) -> &'static str {
    match s {
        Status::Verified => l.t(
            "El resultado ha superado las comprobaciones numéricas (balances y convergencia). No significa que las constantes sean exactas.",
            "The result passed the numerical checks (balances and convergence). It does not mean that the constants are exact.",
        ),
        Status::Warnings => l.t(
            "El cálculo ha terminado, pero hay avisos que pueden cambiar cómo se interpreta. Léelos antes de usar los números.",
            "The calculation finished, but there are warnings that may change its interpretation. Read them before using the numbers.",
        ),
        Status::NoSolution => l.t(
            "No se muestra ningún número porque no se ha encontrado un resultado que cumpla las comprobaciones.",
            "No number is shown because no result satisfying the checks was found.",
        ),
    }
}

fn html_table(o: &mut String, t: &Table, l: Lang) {
    let _ = write!(
        o,
        "<h3>{}</h3><div class=\"t\"><table><thead><tr>",
        escape(&t.name)
    );
    for c in &t.columns {
        let _ = write!(o, "<th>{}</th>", escape(c));
    }
    o.push_str("</tr></thead><tbody>");
    // De una curva larga se imprimen filas repartidas por igual.
    let step = t.rows.len().div_ceil(MAX_ROWS).max(1);
    for r in t.rows.iter().step_by(step) {
        o.push_str("<tr>");
        for (j, c) in r.iter().enumerate() {
            let class = if matches!(c, table::Cell::Num(_)) {
                " class=\"n\""
            } else {
                ""
            };
            let _ = write!(o, "<td{class}>{}</td>", escape(&table::pretty_cell(j, c)));
        }
        o.push_str("</tr>");
    }
    o.push_str("</tbody></table></div>");
    if step > 1 {
        let _ = write!(
            o,
            "<p class=\"w\">{}</p>",
            l.t(
                &format!("Se muestra una de cada {step} filas; exporta los datos en CSV para tenerlas todas."),
                &format!("One in every {step} rows is shown; export the data as CSV to get them all."),
            )
        );
    }
}

const CSS: &str = "body{font:15px/1.5 'Segoe UI','Noto Sans','DejaVu Sans',sans-serif;color:#1b1f24;background:#fff;max-width:960px;margin:32px auto;padding:0 20px}\
h1{font-size:26px;margin:0 0 4px}h2{font-size:18px;margin:28px 0 8px;border-bottom:1px solid #d9dee4;padding-bottom:4px}h3{font-size:15px;margin:18px 0 6px}\
.w{color:#5b6470;font-size:13px}.s{display:inline-block;padding:2px 10px;border-radius:5px;font-weight:600;border:1px solid}\
.verified{color:#17663a;border-color:#17663a}.warnings{color:#8a5300;border-color:#8a5300}.no_solution{color:#b3261e;border-color:#b3261e}\
table{border-collapse:collapse;font-size:13px}th,td{border:1px solid #d9dee4;padding:3px 8px;text-align:left;vertical-align:top}th{background:#f3f5f7}\
td.n{text-align:right;font-variant-numeric:tabular-nums}.t{overflow-x:auto}dt{font-weight:600}dl{display:grid;grid-template-columns:max-content 1fr;gap:2px 16px}dd{margin:0}\
svg{max-width:100%;height:auto}@media print{body{margin:0;max-width:none}h2{break-after:avoid}tr{break-inside:avoid}}";

/// `when` es la fecha que se imprime; vacía si no se quiere.
pub fn html(
    d: &Document,
    m: Module,
    r: &Results,
    l: Lang,
    when: &str,
    measure: &dyn Fn(&str, f32) -> f32,
) -> String {
    let title = if d.title.trim().is_empty() {
        m.name(l).to_owned()
    } else {
        d.title.trim().to_owned()
    };
    let status = jobs::status(r).unwrap_or(Status::NoSolution);
    let class = match status {
        Status::Verified => "verified",
        Status::Warnings => "warnings",
        Status::NoSolution => "no_solution",
    };
    let mut o = format!(
        "<!DOCTYPE html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\"><title>{t} · LabAxis</title><style>{CSS}</style></head><body><h1>{t}</h1><p class=\"w\">LabAxis {} · {}{}{}</p>",
        l.t("es", "en"),
        env!("CARGO_PKG_VERSION"),
        m.name(l),
        if when.is_empty() { "" } else { " · " },
        escape(when),
        t = escape(&title),
    );
    let _ = write!(
        o,
        "<p><span class=\"s {class}\">{}</span></p><p class=\"w\">{}</p>",
        status_name(status, l),
        status_help(status, l)
    );
    if !d.notes.trim().is_empty() {
        let _ = write!(o, "<p>{}</p>", escape(d.notes.trim()).replace('\n', "<br>"));
    }
    let (warnings, notes) = jobs::messages(r);
    for (list, name) in [
        (&warnings, l.t("Avisos", "Warnings")),
        (&notes, l.t("Notas", "Notes")),
    ] {
        if !list.is_empty() {
            let _ = write!(o, "<h2>{name}</h2><ul>");
            for w in list {
                let _ = write!(o, "<li>{}</li>", escape(w.text(l)));
            }
            o.push_str("</ul>");
        }
    }
    let given = inputs(d, m, l);
    if !given.is_empty() {
        let _ = write!(o, "<h2>{}</h2><dl>", l.t("Datos de partida", "Input data"));
        for (k, v) in given {
            let _ = write!(o, "<dt>{}</dt><dd>{}</dd>", escape(&k), escape(&v));
        }
        o.push_str("</dl>");
    }
    if let Some(f) = figure(d, m, r, l) {
        let style = Style {
            dark: false,
            transparent: false,
            lang: l,
            titles: true,
        };
        let h = if f.plots.len() > 1 { 640.0 } else { 520.0 };
        let s = scene::build(&f, &d.view(m), [900.0, h], style, measure);
        let _ = write!(
            o,
            "<h2>{}</h2>{}",
            l.t("Gráfica", "Plot"),
            svg::write(&s, &title)
        );
    }
    let _ = write!(o, "<h2>{}</h2>", l.t("Resultados", "Results"));
    summary(&mut o, r, l);
    for t in tables(d, r, l) {
        html_table(&mut o, &t, l);
    }
    let used = jobs::constants(r);
    if !used.is_empty() {
        let _ = write!(
            o,
            "<h2>{}</h2>",
            l.t("Constantes y fuentes", "Constants and sources")
        );
        let _ = write!(
            o,
            "<p class=\"w\">{BASE_VERSION} · SHA-256 {}. {}</p>",
            labaxis_data::hash_of("minteq"),
            l.t(
                "Las constantes son de reacciones a fuerza iónica cero. Donde la fuente no da un dato se escribe «no registrado».",
                "Constants are for reactions at zero ionic strength. Where the source gives no value, \"not recorded\" is written.",
            )
        );
        html_table(&mut o, &constants(&used, l), l);
        let mut codes: Vec<&str> = used
            .iter()
            .flat_map(|c| [c.source.as_str(), c.source_h.as_str()])
            .filter(|s| !s.is_empty())
            .collect();
        codes.sort_unstable();
        codes.dedup();
        o.push_str("<ul class=\"w\">");
        for c in codes {
            let s = base().source(c);
            if s != c {
                let _ = write!(o, "<li><b>{}</b>: {}</li>", escape(c), escape(&s));
            }
        }
        o.push_str("</ul>");
    }
    o.push_str("</body></html>\n");
    o
}

/// Cifras principales del resultado, en pares de nombre y valor.
pub fn highlights(o: &Outcome, l: Lang) -> Vec<(String, String)> {
    let mut v = Vec::new();
    let mut add = |k: &str, t: String| v.push((k.to_owned(), t));
    match o {
        Outcome::Equilibrium(c) => {
            if let Some(e) = &c.value {
                add("pH", num::fixed(e.ph, 3));
                if let (Some(pe), Some(eh)) = (e.pe, e.eh) {
                    add("pe", num::fixed(pe, 3));
                    add("Eh", format!("{} V", num::fixed(eh, 3)));
                }
                add(
                    l.t("Fuerza iónica", "Ionic strength"),
                    format!("{} mol/kg", num::sig(e.ionic, 4)),
                );
                add(
                    l.t("Actividad del agua", "Water activity"),
                    num::fixed(e.water_activity, 4),
                );
                add(
                    l.t("Error de balance de masa", "Mass balance error"),
                    num::sig(e.mass_error, 2),
                );
                add(
                    l.t("Error de balance de carga", "Charge balance error"),
                    num::sig(e.charge_error, 2),
                );
            }
        }
        Outcome::Titration(c) => {
            if let Some(c) = &c.value {
                for (i, e) in c.equivalence.iter().enumerate() {
                    let n = if c.equivalence.len() > 1 {
                        format!(" {}", i + 1)
                    } else {
                        String::new()
                    };
                    add(
                        &format!("{}{n}", l.t("Equivalencia", "Equivalence")),
                        format!(
                            "{} mL · pH {}",
                            num::fixed(e.volume, 3),
                            num::fixed(e.ph, 2)
                        ),
                    );
                }
            }
        }
        Outcome::Course(c) => {
            if let Some(c) = &c.value {
                for (n, k, u) in &c.constants {
                    add(n, format!("{} {u}", num::sig(*k, 4)));
                }
                add(
                    l.t("Método", "Method"),
                    if c.implicit {
                        "Radau IIA"
                    } else {
                        "Dormand-Prince"
                    }
                    .into(),
                );
                add(
                    l.t("Desvío de lo que se conserva", "Drift of conserved sums"),
                    num::sig(c.drift, 2),
                );
            }
        }
        Outcome::Fit(f) => {
            if let Some(f) = &f.value {
                for p in &f.params {
                    let half = (p.high - p.low) / 2.0;
                    add(
                        &p.name,
                        format!(
                            "{} ± {} {}",
                            num::sig(p.value, 5),
                            num::sig(half, 2),
                            p.unit
                        ),
                    );
                }
                add("R²", num::fixed(f.r2, 5));
                add(
                    l.t("Desviación de los residuos", "Residual standard deviation"),
                    num::sig(f.sigma, 3),
                );
            }
        }
        Outcome::Calc(c) => match &c.value {
            Some(CalcResult::Mass(m)) => add(
                l.t("Masa molar", "Molar mass"),
                format!("{} g/mol", num::fixed(m.molar_mass, 3)),
            ),
            Some(CalcResult::Balanced(e)) => add(
                l.t("Ecuación ajustada", "Balanced equation"),
                labaxis_chem::balance::Equation::parse(e)
                    .map_or_else(|_| e.clone(), |e| e.pretty()),
            ),
            Some(CalcResult::Yield(y)) => {
                if let Some(p) = y.rows.iter().find(|r| r.limiting) {
                    add(
                        l.t("Reactivo limitante", "Limiting reactant"),
                        pretty(&p.name),
                    );
                }
                if let Some(p) = y.percent {
                    add(
                        l.t("Rendimiento", "Yield"),
                        format!("{} %", num::fixed(p, 1)),
                    );
                }
            }
            Some(CalcResult::Sheet(s)) => {
                for (n, v, u) in &s.values {
                    add(n.text(l), format!("{} {u}", num::sig(*v, 5)));
                }
            }
            None => {}
        },
        Outcome::Curves(_)
        | Outcome::Pourbaix(_)
        | Outcome::Reaction(_)
        | Outcome::Temperatures(_) => {}
    }
    v
}

fn summary(o: &mut String, r: &Results, l: Lang) {
    for x in r.values() {
        let v = highlights(x, l);
        if !v.is_empty() {
            o.push_str("<dl>");
            for (k, t) in v {
                let _ = write!(o, "<dt>{}</dt><dd>{}</dd>", escape(&k), escape(&t));
            }
            o.push_str("</dl>");
        }
        if let Outcome::Calc(c) = &**x {
            if let Some(CalcResult::Sheet(s)) = &c.value {
                let _ = write!(o, "<h3>{}</h3><ol>", escape(s.title.text(l)));
                for p in &s.steps {
                    let _ = write!(o, "<li>{}</li>", escape(p.text(l)));
                }
                o.push_str("</ol>");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{examples, jobs::run_all, scene::estimate};

    #[test]
    fn reports_have_no_scripts_and_carry_their_sources() {
        for e in examples::all() {
            let mut d = e.build(Lang::Es);
            d.notes = "<script>alert(1)</script>".into();
            let r = run_all(&d, d.module, &|| false);
            for l in [Lang::Es, Lang::En] {
                let h = html(&d, d.module, &r, l, "2026-01-01", &estimate);
                assert!(
                    !h.contains("<script") && !h.contains("http-equiv=\"refresh"),
                    "{}",
                    e.id
                );
                assert!(!h.contains("NaN"), "{}", e.id);
                assert!(h.contains(status_name(jobs::status(&r).unwrap(), l)));
                if !jobs::constants(&r).is_empty() {
                    assert!(h.contains("SHA-256"));
                }
            }
        }
    }
}
