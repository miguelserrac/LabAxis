//! Resultados en tablas: la de la ventana, el CSV y el JSON salen de aquí.

use crate::{
    calc::CalcResult,
    document::{Document, Module},
    jobs::{self, Outcome, Results, Slot},
    plot, project,
};
use labaxis_chem::{num, pretty, Lang};
use labaxis_data::{base, cite, Kind, Review};
use labaxis_solve::{
    build::Constant,
    diagram::{Quantity, SeriesKind, Variable},
    fitting::FitReport,
    report::Status,
    thermo::Values,
    titration::Signal,
};
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Empty,
    Num(f64),
    Text(String),
}

impl From<f64> for Cell {
    fn from(x: f64) -> Cell {
        if x.is_finite() {
            Cell::Num(x)
        } else {
            Cell::Empty
        }
    }
}

impl From<Option<f64>> for Cell {
    fn from(x: Option<f64>) -> Cell {
        x.map_or(Cell::Empty, Cell::from)
    }
}

impl From<&str> for Cell {
    fn from(s: &str) -> Cell {
        Cell::Text(s.to_owned())
    }
}

impl From<String> for Cell {
    fn from(s: String) -> Cell {
        Cell::Text(s)
    }
}

impl Cell {
    /// Texto para la pantalla.
    pub fn text(&self) -> String {
        match self {
            Cell::Empty => "—".into(),
            Cell::Num(x) => num::sig(*x, 5),
            Cell::Text(s) => s.clone(),
        }
    }

    fn json(&self) -> Value {
        match self {
            Cell::Empty => Value::Null,
            Cell::Num(x) => json!(x),
            Cell::Text(s) => json!(s),
        }
    }

    fn csv(&self) -> String {
        match self {
            Cell::Empty => String::new(),
            Cell::Num(x) => num::exact(*x),
            Cell::Text(s) => quote(s),
        }
    }
}

fn quote(s: &str) -> String {
    // Una hoja de cálculo tomaría por fórmula un texto que empiece así.
    let formula = s.starts_with(['=', '+', '-', '@', '\t', '\r']) && num::parse(s).is_none();
    let guarded = if formula {
        format!("'{s}")
    } else {
        String::new()
    };
    let s = if formula { guarded.as_str() } else { s };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

/// Tabla con los datos de una serie en cada columna a partir de `keys`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// Nombre corto, válido como nombre de archivo.
    pub id: &'static str,
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    /// Columnas que se repiten al pasar a formato largo y nombres de las dos
    /// nuevas: la serie y su valor.
    pub melt: Option<(usize, String, String)>,
}

impl Table {
    fn new(id: &'static str, name: &str, columns: &[&str]) -> Table {
        Table {
            id,
            name: name.into(),
            columns: columns.iter().map(|c| (*c).to_owned()).collect(),
            ..Default::default()
        }
    }

    /// Una fila por valor: el formato que esperan los programas de estadística.
    pub fn long(&self) -> Table {
        let Some((keep, series, value)) = &self.melt else {
            return self.clone();
        };
        let mut columns = self.columns[..*keep].to_vec();
        columns.extend([series.clone(), value.clone()]);
        let mut rows = Vec::new();
        for (j, name) in self.columns.iter().enumerate().skip(*keep) {
            for r in &self.rows {
                if r[j] == Cell::Empty {
                    continue;
                }
                let mut row = r[..*keep].to_vec();
                row.extend([Cell::from(name.as_str()), r[j].clone()]);
                rows.push(row);
            }
        }
        Table {
            columns,
            rows,
            melt: None,
            ..self.clone()
        }
    }

    /// UTF-8, separado por comas, con punto decimal y fila de cabecera.
    pub fn csv(&self) -> String {
        let t = self.long();
        let head: Vec<String> = t.columns.iter().map(|c| quote(c)).collect();
        let mut o = head.join(",");
        o.push_str("\r\n");
        for r in &t.rows {
            let r: Vec<String> = r.iter().map(Cell::csv).collect();
            o.push_str(&r.join(","));
            o.push_str("\r\n");
        }
        o
    }

    pub fn json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "columns": self.columns,
            "rows": self.rows.iter().map(|r| r.iter().map(Cell::json).collect::<Vec<_>>()).collect::<Vec<_>>(),
        })
    }
}

pub fn status_name(s: Status, l: Lang) -> &'static str {
    match s {
        Status::Verified => l.t("Verificado", "Verified"),
        Status::Warnings => l.t("Con avisos", "With warnings"),
        Status::NoSolution => l.t("Sin solución", "No solution"),
    }
}

/// Texto de un dato que la fuente no da.
pub fn unrecorded(l: Lang) -> &'static str {
    l.t("no registrado", "not recorded")
}

fn or_unrecorded(s: &str, l: Lang) -> Cell {
    if s.trim().is_empty() {
        unrecorded(l).into()
    } else {
        s.into()
    }
}

pub fn review_name(r: Review, l: Lang) -> &'static str {
    match r {
        Review::Unreviewed => l.t("sin revisar", "unreviewed"),
        Review::Corrected => l.t("corregida, con cita", "corrected, with citation"),
        Review::User => l.t("propia del usuario", "user-defined"),
    }
}

/// Cita de una constante. Lo que ha escrito el usuario no se traduce.
pub fn cite_of(c: &Constant, s: &str, l: Lang) -> String {
    match c.database.as_str() {
        "usuario" => s.to_owned(),
        _ => cite(s, l),
    }
}

/// Fichas de las constantes usadas.
pub fn constants(list: &[Constant], l: Lang) -> Table {
    let mut t = Table::new(
        "constants",
        l.t("Constantes usadas", "Constants used"),
        &[
            l.t("especie", "species"),
            l.t("tipo", "kind"),
            l.t("reacción", "reaction"),
            "log_K_25C_I0",
            "log_K_T",
            "deltaH_kJ_mol",
            l.t("T_original_C", "original_T_C"),
            l.t("I_original_mol_L", "original_I_mol_L"),
            l.t("fuente_log_K", "source_log_K"),
            l.t("fuente_deltaH", "source_deltaH"),
            "id",
            l.t("base", "database"),
            l.t("revisión", "review"),
            l.t("corrección", "correction"),
        ],
    );
    for c in list {
        // Lo que ha escrito el usuario no se traduce.
        let cite = |s: &str| cite_of(c, s, l);
        let kind = match c.kind {
            Kind::Gas => l.t("gas", "gas"),
            Kind::Solid => l.t("sólido", "solid"),
            Kind::Couple => l.t("par redox", "redox couple"),
            Kind::Aqueous => l.t("disuelta", "aqueous"),
        };
        let database = match c.database.as_str() {
            "usuario" => l.t("propia", "user"),
            "ajuste" => l.t("ajuste", "fit"),
            d => d,
        };
        let or = |x: Option<f64>| x.map_or_else(|| unrecorded(l).into(), Cell::from);
        t.rows.push(vec![
            c.name.as_str().into(),
            kind.into(),
            c.reaction.as_str().into(),
            c.log_k.into(),
            if c.uncorrected {
                Cell::Empty
            } else {
                c.log_k_t.into()
            },
            or(c.delta_h),
            or(c.celsius),
            or(c.ionic),
            or_unrecorded(&cite(&c.source), l),
            if c.delta_h.is_some() {
                or_unrecorded(&cite(&c.source_h), l)
            } else {
                unrecorded(l).into()
            },
            or_unrecorded(&c.id, l),
            database.into(),
            review_name(c.review, l).into(),
            if c.correction.is_empty() {
                Cell::Empty
            } else {
                cite(&c.correction).into()
            },
        ]);
    }
    t
}

fn series<'a>(
    mut t: Table,
    x: &[f64],
    list: impl Iterator<Item = (String, &'a [f64])>,
    name: &str,
    value: &str,
) -> Table {
    t.melt = Some((t.columns.len(), name.into(), value.into()));
    t.rows = x.iter().map(|x| vec![Cell::from(*x)]).collect();
    for (n, y) in list {
        t.columns.push(n);
        for (r, y) in t.rows.iter_mut().zip(y) {
            r.push((*y).into());
        }
    }
    t
}

pub fn fit_table(f: &FitReport, l: Lang) -> Table {
    let mut t = Table::new(
        "fit",
        l.t("Parámetros ajustados", "Fitted parameters"),
        &[
            l.t("parámetro", "parameter"),
            l.t("unidad", "unit"),
            l.t("valor", "value"),
            l.t("error_estándar", "standard_error"),
            l.t("IC95_inferior", "CI95_low"),
            l.t("IC95_superior", "CI95_high"),
            l.t("valor_inicial", "start_value"),
        ],
    );
    for p in &f.params {
        t.rows.push(vec![
            p.name.as_str().into(),
            p.unit.as_str().into(),
            p.value.into(),
            p.error.into(),
            p.low.into(),
            p.high.into(),
            p.start.into(),
        ]);
    }
    t
}

fn fit_tables(f: &FitReport, x: &str, l: Lang) -> Vec<Table> {
    let mut c = Table::new(
        "correlation",
        l.t("Matriz de correlación", "Correlation matrix"),
        &[l.t("parámetro", "parameter")],
    );
    c.columns.extend(f.params.iter().map(|p| p.name.clone()));
    for (p, r) in f.params.iter().zip(&f.correlation) {
        let mut row = vec![Cell::from(p.name.as_str())];
        row.extend(r.iter().map(|v| Cell::from(*v)));
        c.rows.push(row);
    }
    let mut d = Table::new(
        "residuals",
        l.t("Datos y residuos", "Data and residuals"),
        &[
            l.t("serie", "series"),
            x,
            l.t("medido", "measured"),
            l.t("calculado", "calculated"),
            l.t("residuo", "residual"),
        ],
    );
    for s in &f.series {
        for i in 0..s.x.len() {
            d.rows.push(vec![
                s.name.as_str().into(),
                s.x[i].into(),
                s.observed[i].into(),
                s.calculated[i].into(),
                (s.observed[i] - s.calculated[i]).into(),
            ]);
        }
    }
    vec![fit_table(f, l), c, d]
}

fn signal_column(s: &Signal) -> String {
    match s {
        Signal::Ph => "pH".into(),
        Signal::Potential => "Eh_V".into(),
        Signal::Free(n) => format!("p({n})"),
    }
}

/// Tablas de un módulo; la primera es la principal.
pub fn tables(d: &Document, r: &Results, l: Lang) -> Vec<Table> {
    let mut out = Vec::new();
    for (slot, o) in r {
        match &**o {
            Outcome::Equilibrium(c) => {
                let Some(e) = &c.value else { continue };
                let mut t = Table::new(
                    "species",
                    l.t("Especies", "Species"),
                    &[
                        l.t("especie", "species"),
                        l.t("nombre", "name"),
                        l.t("molalidad_mol_kg", "molality_mol_kg"),
                        l.t("log_actividad", "log_activity"),
                        "gamma",
                    ],
                );
                let mut list: Vec<_> = e.species.iter().filter(|s| s.name != "e-").collect();
                list.sort_by(|a, b| b.molality.total_cmp(&a.molality));
                for s in list {
                    t.rows.push(vec![
                        s.name.as_str().into(),
                        base().name(&s.name, l).into(),
                        s.molality.into(),
                        s.log_activity.into(),
                        s.gamma.into(),
                    ]);
                }
                out.push(t);
                let mut t = Table::new(
                    "phases",
                    l.t("Sólidos y gases", "Solids and gases"),
                    &[
                        l.t("fase", "phase"),
                        l.t("fórmula", "formula"),
                        l.t("tipo", "kind"),
                        l.t("SI_o_log_p", "SI_or_log_p"),
                        l.t("mol_por_kg", "mol_per_kg"),
                    ],
                );
                let mut list: Vec<_> = e.phases.iter().collect();
                list.sort_by(|a, b| {
                    let k = |p: &&labaxis_solve::report::PhaseRow| (p.moles.is_none(), p.gas);
                    k(a).cmp(&k(b)).then(b.saturation.total_cmp(&a.saturation))
                });
                for p in list {
                    t.rows.push(vec![
                        p.name.as_str().into(),
                        p.formula.as_str().into(),
                        if p.gas {
                            "gas"
                        } else {
                            l.t("sólido", "solid")
                        }
                        .into(),
                        p.saturation.into(),
                        p.moles.into(),
                    ]);
                }
                out.push(t);
                let mut t = Table::new(
                    "components",
                    l.t("Balances", "Balances"),
                    &[
                        l.t("componente", "component"),
                        l.t("total_mol_kg", "total_mol_kg"),
                        l.t("disuelto_mol_kg", "dissolved_mol_kg"),
                    ],
                );
                for c in &e.components {
                    t.rows.push(vec![
                        c.name.as_str().into(),
                        c.total.into(),
                        c.dissolved.into(),
                    ]);
                }
                out.push(t);
            }
            Outcome::Curves(c) => {
                let Some(c) = &c.value else { continue };
                let q = &d.diagrams.curves;
                let x = match &q.variable {
                    Variable::Ph => "pH".into(),
                    Variable::Pe => "pe".into(),
                    Variable::Free(s) => format!("p({s})"),
                    Variable::LogTotal(s) => format!("log_c({s})"),
                    Variable::Celsius => "T_C".into(),
                };
                let y = match q.quantity {
                    Quantity::Fraction => l.t("alfa", "alpha"),
                    Quantity::LogC => "log_m",
                    Quantity::Solubility => "log_s",
                    Quantity::Buffer => "beta_mol_L",
                };
                let names = c.series.iter().map(|s| {
                    let n = match s.kind {
                        SeriesKind::Total => "total".into(),
                        SeriesKind::Solid => format!("{} (s)", s.name),
                        _ => s.name.clone(),
                    };
                    (n, &s.y[..])
                });
                let t = Table::new("diagram", l.t("Diagrama", "Diagram"), &[x.as_str()]);
                out.push(series(t, &c.x, names, l.t("especie", "species"), y));
            }
            Outcome::Pourbaix(c) => {
                let Some(m) = &c.value else { continue };
                let mut t = Table::new(
                    "regions",
                    l.t("Zonas de predominio", "Predominance regions"),
                    &[
                        l.t("especie", "species"),
                        l.t("estado", "state"),
                        l.t("fracción_del_área", "area_fraction"),
                        l.t("pH_del_centro", "centre_pH"),
                        l.t("Eh_del_centro_V", "centre_Eh_V"),
                    ],
                );
                for z in &m.regions {
                    t.rows.push(vec![
                        z.name.as_str().into(),
                        if z.solid {
                            l.t("sólido", "solid")
                        } else {
                            l.t("disuelta", "aqueous")
                        }
                        .into(),
                        z.area.into(),
                        z.at[0].into(),
                        z.at[1].into(),
                    ]);
                }
                out.push(t);
                let mut t = Table::new(
                    "boundaries",
                    l.t("Fronteras", "Boundaries"),
                    &[l.t("línea", "line"), "pH", "Eh_V"],
                );
                for (i, b) in m.boundaries.iter().enumerate() {
                    for p in b {
                        t.rows
                            .push(vec![(i as f64 + 1.0).into(), p[0].into(), p[1].into()]);
                    }
                }
                out.push(t);
            }
            Outcome::Titration(c) => {
                let Some(c) = &c.value else { continue };
                let y = signal_column(&d.titration.setup.signal);
                let mut t = Table::new(
                    "curve",
                    l.t("Curva", "Curve"),
                    &[l.t("volumen_mL", "volume_mL"), &y],
                );
                let own = y != "pH";
                let has_e = own && c.potential.iter().any(|e| e.is_finite()) && y != "Eh_V";
                if own {
                    t.columns.push("pH".into());
                }
                if has_e {
                    t.columns.push("Eh_V".into());
                }
                t.columns.push(l.t("derivada", "derivative").into());
                for i in 0..c.v.len() {
                    let mut r = vec![c.v[i].into(), c.signal[i].into()];
                    if own {
                        r.push(c.ph[i].into());
                    }
                    if has_e {
                        r.push(c.potential[i].into());
                    }
                    r.push(c.slope[i].into());
                    t.rows.push(r);
                }
                out.push(t);
                let mut t = Table::new(
                    "equivalence",
                    l.t("Puntos de equivalencia", "Equivalence points"),
                    &[
                        l.t("método", "method"),
                        l.t("volumen_mL", "volume_mL"),
                        &y,
                        "pH",
                    ],
                );
                for e in &c.equivalence {
                    t.rows.push(vec![
                        l.t("derivada", "derivative").into(),
                        e.volume.into(),
                        e.signal.into(),
                        e.ph.into(),
                    ]);
                }
                for g in c.gran.iter().filter(|g| g.volume.is_some()) {
                    t.rows.push(vec![
                        format!("Gran · {}", plot::gran_name(&g.kind, l)).into(),
                        g.volume.into(),
                        Cell::Empty,
                        Cell::Empty,
                    ]);
                }
                out.push(t);
                let t = Table::new(
                    "titration_species",
                    l.t("Especies", "Species"),
                    &[l.t("volumen_mL", "volume_mL")],
                );
                let list = c.species.iter().map(|(n, y)| (n.clone(), &y[..]));
                out.push(series(
                    t,
                    &c.v,
                    list,
                    l.t("especie", "species"),
                    l.t("molalidad_mol_kg", "molality_mol_kg"),
                ));
            }
            Outcome::Course(c) => {
                let Some(c) = &c.value else { continue };
                let t = Table::new(
                    "course",
                    l.t("Concentraciones", "Concentrations"),
                    &[l.t("tiempo_s", "time_s")],
                );
                let list = c.species.iter().zip(&c.c).map(|(n, y)| (n.clone(), &y[..]));
                out.push(series(
                    t,
                    &c.t,
                    list,
                    l.t("especie", "species"),
                    l.t("concentración_mol_L", "concentration_mol_L"),
                ));
                let mut t = Table::new(
                    "rates",
                    l.t("Constantes de velocidad", "Rate constants"),
                    &[
                        l.t("constante", "constant"),
                        l.t("valor", "value"),
                        l.t("unidad", "unit"),
                    ],
                );
                for (n, v, u) in &c.constants {
                    t.rows
                        .push(vec![n.as_str().into(), (*v).into(), u.as_str().into()]);
                }
                out.push(t);
            }
            Outcome::Fit(f) => {
                let Some(f) = &f.value else { continue };
                let x = match slot {
                    Slot::TitrationFit => l.t("volumen_mL", "volume_mL"),
                    Slot::KineticFit => l.t("tiempo_s", "time_s"),
                    _ => "T_C",
                };
                let mut v = fit_tables(f, x, l);
                // Lo ajustado interesa más que la curva de partida.
                v.append(&mut out);
                out = v;
            }
            Outcome::Reaction(c) => {
                let Some(v) = &c.value else { continue };
                let mut t = Table::new(
                    "reaction",
                    l.t(
                        "Magnitudes de reacción a 25 °C",
                        "Reaction quantities at 25 °C",
                    ),
                    &[
                        l.t("fuente", "source"),
                        "deltaH_kJ_mol",
                        "deltaS_J_mol_K",
                        "deltaG_kJ_mol",
                        "deltaCp_J_mol_K",
                        "log_K",
                    ],
                );
                let mut add = |n: &str, v: &Option<Values>| {
                    if let Some(v) = v {
                        t.rows.push(vec![
                            n.into(),
                            v.dh.into(),
                            v.ds.into(),
                            v.dg.into(),
                            v.dcp.into(),
                            v.log_k.into(),
                        ]);
                    }
                };
                add(l.t("Tablas NBS (NIST)", "NBS tables (NIST)"), &v.nbs);
                add(
                    l.t(
                        "Base de equilibrios MINTEQ v4",
                        "MINTEQ v4 equilibrium database",
                    ),
                    &v.base,
                );
                out.push(t);
                let mut t = Table::new(
                    "terms",
                    l.t("Sustancias (tablas NBS)", "Substances (NBS tables)"),
                    &[
                        l.t("coeficiente", "coefficient"),
                        l.t("fórmula", "formula"),
                        l.t("estado", "state"),
                        l.t("nombre", "name"),
                        "deltafH_kJ_mol",
                        "deltafG_kJ_mol",
                        "S_J_mol_K",
                        "Cp_J_mol_K",
                        l.t("con_errata", "erratum"),
                    ],
                );
                for s in &v.terms {
                    t.rows.push(vec![
                        s.coeff.into(),
                        s.formula.as_str().into(),
                        s.state.as_str().into(),
                        s.name.as_str().into(),
                        s.delta_h.into(),
                        s.delta_g.into(),
                        s.entropy.into(),
                        s.cp.into(),
                        if s.erratum { l.t("sí", "yes") } else { "no" }.into(),
                    ]);
                }
                if !t.rows.is_empty() {
                    out.push(t);
                }
            }
            Outcome::Temperatures(c) => {
                let Some(c) = &c.value else { continue };
                let mut t = Table::new(
                    "temperatures",
                    l.t("K frente a T", "K against T"),
                    &["T_C", "log_K", "deltaG_kJ_mol"],
                );
                for i in 0..c.celsius.len() {
                    t.rows
                        .push(vec![c.celsius[i].into(), c.log_k[i].into(), c.dg[i].into()]);
                }
                out.push(t);
            }
            Outcome::Calc(c) => {
                let Some(c) = &c.value else { continue };
                out.push(calc_table(c, l));
            }
        }
    }
    out
}

fn calc_table(c: &CalcResult, l: Lang) -> Table {
    match c {
        CalcResult::Mass(m) => {
            let mut t = Table::new(
                "molar_mass",
                l.t("Composición", "Composition"),
                &[
                    l.t("elemento", "element"),
                    l.t("átomos", "atoms"),
                    l.t("peso_atómico", "atomic_weight"),
                    l.t("porcentaje_en_masa", "mass_percent"),
                ],
            );
            for (e, n, w, x) in &m.elements {
                t.rows.push(vec![
                    e.as_str().into(),
                    (*n).into(),
                    (*w).into(),
                    (100.0 * x).into(),
                ]);
            }
            t
        }
        CalcResult::Balanced(e) => {
            let mut t = Table::new(
                "equation",
                l.t("Ecuación ajustada", "Balanced equation"),
                &[l.t("ecuación", "equation")],
            );
            t.rows.push(vec![e.as_str().into()]);
            t
        }
        CalcResult::Yield(y) => {
            let mut t = Table::new(
                "yield",
                l.t("Reactivos y productos", "Reactants and products"),
                &[
                    l.t("sustancia", "substance"),
                    l.t("coeficiente", "coefficient"),
                    l.t("papel", "role"),
                    l.t("masa_molar_g_mol", "molar_mass_g_mol"),
                    l.t("moles_iniciales", "initial_moles"),
                    l.t("moles_finales", "final_moles"),
                    l.t("gramos_finales", "final_grams"),
                ],
            );
            for p in &y.rows {
                let role = match (p.reactant, p.limiting) {
                    (_, true) => l.t("limitante", "limiting"),
                    (true, _) if p.initial.is_none() => l.t("en exceso", "in excess"),
                    (true, _) => l.t("reactivo", "reactant"),
                    _ => l.t("producto", "product"),
                };
                t.rows.push(vec![
                    p.name.as_str().into(),
                    p.coeff.into(),
                    role.into(),
                    p.molar_mass.into(),
                    p.initial.into(),
                    p.moles.into(),
                    p.grams.into(),
                ]);
            }
            t
        }
        CalcResult::Sheet(s) => {
            let mut t = Table::new(
                "solution",
                s.title.text(l),
                &[
                    l.t("magnitud", "quantity"),
                    l.t("valor", "value"),
                    l.t("unidad", "unit"),
                ],
            );
            for (n, v, u) in &s.values {
                t.rows
                    .push(vec![n.text(l).into(), (*v).into(), u.as_str().into()]);
            }
            t
        }
    }
}

/// Todo el resultado de un módulo en JSON.
pub fn json(d: &Document, m: Module, r: &Results, l: Lang) -> String {
    let (w, n) = jobs::messages(r);
    let text = |v: &[labaxis_chem::Msg]| -> Vec<Value> {
        v.iter()
            .map(|m| json!({ "code": m.code, "text": m.text(l) }))
            .collect()
    };
    let v = json!({
        "schema": "labaxis.results",
        "schema_version": 1,
        "app_version": env!("CARGO_PKG_VERSION"),
        "database": project::database(),
        "title": d.title,
        "module": m,
        "status": jobs::status(r),
        "warnings": text(&w),
        "notes": text(&n),
        "tables": tables(d, r, l).iter().map(Table::json).collect::<Vec<_>>(),
        "constants": constants(&jobs::constants(r), l).json(),
    });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// Celda para leerla: fórmulas con subíndices y coeficientes sin ceros de más.
pub fn pretty_cell(column: usize, name: &str, c: &Cell) -> String {
    let formula = ["fórmula", "formula"].contains(&name);
    match c {
        Cell::Text(s) if (column == 0 || formula) && !s.contains(char::is_whitespace) => {
            if base().species(s).is_some() || base().master(s).is_some() {
                base().display(s)
            } else {
                pretty(&s.replace('^', ""))
            }
        }
        Cell::Num(x) if ["coeficiente", "coefficient"].contains(&name) => num::exact(*x),
        c => c.text(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{examples, jobs::run_all};

    #[test]
    fn csv_is_long_and_regular() {
        for e in examples::all() {
            let d = e.build(Lang::Es);
            let r = run_all(&d, d.module, &|| false);
            let t = tables(&d, &r, Lang::Es);
            assert!(!t.is_empty(), "{}", e.id);
            for t in t {
                assert!(
                    t.rows.iter().all(|r| r.len() == t.columns.len()),
                    "{} {}",
                    e.id,
                    t.id
                );
                let c = t.csv();
                let odd = |x: &str| ["NaN", "inf", "-inf"].contains(&x);
                assert!(!c.split([',', '\r', '\n']).any(odd), "{} {}", e.id, t.id);
                assert!(t.long().columns.len() <= 9);
            }
            let v: Value = serde_json::from_str(&json(&d, d.module, &r, Lang::En)).unwrap();
            assert_eq!(v["schema"], "labaxis.results");
            assert!(v["status"].is_string());
        }
    }

    #[test]
    fn diagrams_become_three_columns() {
        let d = examples::find("phosphate_alpha").unwrap().build(Lang::Es);
        let r = run_all(&d, d.module, &|| false);
        let c = tables(&d, &r, Lang::Es)[0].csv();
        let mut lines = c.lines();
        assert_eq!(lines.next(), Some("pH,especie,alfa"));
        assert!(lines.all(|l| l.split(',').count() == 3));
        assert_eq!(quote("a,\"b\""), "\"a,\"\"b\"\"\"");
        let c = tables(&d, &r, Lang::En)[0].csv();
        assert!(c.starts_with("pH,species,alpha"));
        // Nada que una hoja de cálculo tome por una fórmula.
        assert_eq!(quote("=A1&\"x\""), "\"'=A1&\"\"x\"\"\"");
        assert_eq!((quote("-1.5"), quote("@x")), ("-1.5".into(), "'@x".into()));
    }

    #[test]
    fn missing_data_are_named() {
        let d = examples::find("calcite_air").unwrap().build(Lang::Es);
        let r = run_all(&d, d.module, &|| false);
        let t = constants(&jobs::constants(&r), Lang::Es);
        assert!(t.csv().contains("no registrado"));
        assert!(t.rows.iter().any(|r| r[0] == Cell::from("Calcite")));
        assert!(t.rows.iter().all(|r| r[11] != Cell::Empty));
    }
}
