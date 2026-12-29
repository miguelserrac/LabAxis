//! Lo que se ve en la ventana.

use super::{show::num, *};
use crate::Shot;
use labaxis_core::{
    document::{DiagramKind, PlotView, ThermoKind},
    plot::{figure, Figure},
};

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "show_plot",
            "Show a module",
            Effect::Edit,
            "Switch the window to a module and, if asked, to one of its plots. Returns the axes and \
             the series drawn. Use capture_view to look at it.",
            show_plot,
        ),
        tool(
            "set_axes",
            "Set the axes",
            Effect::Edit,
            "Set the range of the axes of a plot, hide series or toggle the legend. On axes with \
             log10: true the range is given as decimal logarithms. It does not enter the undo \
             history: reset returns to the automatic view.",
            set_axes,
        ),
        tool(
            "capture_view",
            "Capture the view",
            Effect::Read,
            "Picture of a module as the user sees it, as a PNG. By default, the one in the window.",
            capture,
        ),
    ]
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum PlotArg {
    /// Curves along an axis.
    Curves,
    /// pH-potential diagram.
    Pourbaix,
    /// Quantities of a reaction.
    Reaction,
    /// log K against temperature.
    VantHoff,
    /// Fit of log K against temperature.
    VantHoffFit,
}

#[derive(Deserialize, JsonSchema)]
struct ShowArgs {
    /// Module to show; by default, the current one.
    module: Option<ModuleArg>,
    /// Plot inside the module: curves or pourbaix in diagrams; reaction, vant_hoff or
    /// vant_hoff_fit in thermo.
    plot: Option<PlotArg>,
    /// Second plot under a titration curve.
    panel: Option<titration::PanelArg>,
}

/// Ejes y series de una figura.
fn describe(f: Option<&Figure>, v: &PlotView) -> Value {
    let Some(f) = f else { return json!([]) };
    f.plots
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let axis = |a: &labaxis_core::plot::Axis, set: Option<[f64; 2]>| {
                let r = set.unwrap_or(a.range);
                json!({ "label": a.label, "log10": a.log, "range": [num(r[0]), num(r[1])],
                        "automatic": set.is_none() })
            };
            json!({
                "title": p.title,
                "x": axis(&p.x, v.x),
                "y": if p.rows.is_empty() { axis(&p.y, v.y.filter(|_| i == 0)) } else { Value::Null },
                "series": p.series.iter().map(|s| json!({
                    "name": s.key, "label": s.label, "visible": !v.hidden.contains(&s.key),
                })).collect::<Vec<_>>(),
                "regions": p.zones.as_ref()
                    .map(|z| z.names.iter().map(|n| &n.key).collect::<Vec<_>>()),
                "series_only_in_the_table": p.omitted,
            })
        })
        .collect()
}

fn state(c: &Ctx, d: &Document) -> Result<(Results, Value), String> {
    let r = solve(c, d, d.module)?;
    let f = figure(d, d.module, &r, Lang::En);
    let v = json!({
        "module": module_name(d.module),
        "plots": describe(f.as_ref(), &d.view(d.module)),
        "legend": d.view(d.module).legend,
    });
    Ok((r, v))
}

fn show_plot(c: &Ctx, a: ShowArgs) -> Res {
    let old = current(c);
    let mut b = (*old).clone();
    if let Some(m) = a.module {
        b.module = m.into();
    }
    if let Some(p) = a.plot {
        let home = match p {
            PlotArg::Curves | PlotArg::Pourbaix => Module::Diagrams,
            _ => Module::Thermo,
        };
        if a.module.is_some() && b.module != home {
            return Err(format!(
                "That plot belongs to the {} module.",
                module_name(home).as_str().unwrap_or_default()
            ));
        }
        b.module = home;
        match p {
            PlotArg::Curves => b.diagrams.kind = DiagramKind::Curves,
            PlotArg::Pourbaix => b.diagrams.kind = DiagramKind::Pourbaix,
            PlotArg::Reaction => b.thermo.kind = ThermoKind::Reaction,
            PlotArg::VantHoff => b.thermo.kind = ThermoKind::Curve,
            PlotArg::VantHoffFit => b.thermo.kind = ThermoKind::Fit,
        }
        if b.diagrams.kind != old.diagrams.kind || b.thermo.kind != old.thermo.kind {
            b.views.remove(&home);
        }
    }
    if let Some(p) = a.panel {
        if a.module.is_some() && b.module != Module::Titration {
            return Err("panel belongs to the titration module.".into());
        }
        b.module = Module::Titration;
        b.titration.companion = p.into();
    }
    let (r, v) = state(c, &b)?;
    commit(c, "show_plot", &old, &b)?;
    let detail = v["module"].as_str().unwrap_or_default().to_owned();
    Ok(Out::new(answer(&r, v), detail))
}

#[derive(Deserialize, JsonSchema)]
struct AxesArgs {
    /// Module whose plot changes; by default, the current one.
    module: Option<ModuleArg>,
    /// Range of the horizontal axis.
    x: Option<[f64; 2]>,
    /// Range of the vertical axis of the main plot.
    y: Option<[f64; 2]>,
    /// Series to hide, by the names that show_plot gives; an empty list shows them all.
    hidden_series: Option<Vec<String>>,
    legend: Option<bool>,
    /// Go back to the automatic ranges and show every series before applying the rest.
    #[serde(default)]
    reset: bool,
}

fn set_axes(c: &Ctx, a: AxesArgs) -> Res {
    for (r, n) in [(a.x, "x"), (a.y, "y")] {
        if r.is_some_and(|r| !(r[0].is_finite() && r[1].is_finite() && r[0] < r[1])) {
            return Err(format!("{n} must be [minimum, maximum]."));
        }
    }
    let old = current(c);
    let mut b = (*old).clone();
    if let Some(m) = a.module {
        b.module = m.into();
    }
    let r = solve(c, &b, b.module)?;
    let f = figure(&b, b.module, &r, Lang::En)
        .ok_or("This module shows no plot now, so it has no axes to set.")?;
    let mut v = if a.reset {
        PlotView::default()
    } else {
        b.view(b.module)
    };
    v.x = a.x.or(v.x);
    v.y = a.y.or(v.y);
    v.legend = a.legend.unwrap_or(v.legend);
    if let Some(names) = a.hidden_series {
        let all: Vec<_> = f.plots.iter().flat_map(|p| &p.series).collect();
        let mut keys = Vec::new();
        for n in &names {
            // «A» también oculta «A:data» y «A:fit».
            let part = |k: &str| k.split_once(':').is_some_and(|(a, _)| a == n);
            let found = all
                .iter()
                .filter(|s| s.key == *n || s.label == *n || part(&s.key));
            let found: Vec<String> = found.map(|s| s.key.clone()).collect();
            if found.is_empty() {
                let l: Vec<&str> = all.iter().map(|s| s.key.as_str()).collect();
                return Err(format!(
                    "There is no series \"{n}\". Series: {}.",
                    l.join(", ")
                ));
            }
            keys.extend(found);
        }
        keys.sort();
        keys.dedup();
        v.hidden = keys;
    }
    b.views.insert(b.module, v);
    let (r, out) = state(c, &b)?;
    commit(c, "set_axes", &old, &b)?;
    let detail = out["module"].as_str().unwrap_or_default().to_owned();
    Ok(Out::new(answer(&r, out), detail))
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum ThemeArg {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum LangArg {
    Es,
    En,
}

impl From<LangArg> for Lang {
    fn from(l: LangArg) -> Lang {
        match l {
            LangArg::Es => Lang::Es,
            LangArg::En => Lang::En,
        }
    }
}

// Opciones de una imagen.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
pub(super) struct ShotArgs {
    /// Width in points, 200 to 2000; 1000 by default.
    #[schemars(range(min = 200, max = 2000))]
    width: Option<u32>,
    /// Height in points, 150 to 2000; 640 by default.
    #[schemars(range(min = 150, max = 2000))]
    height: Option<u32>,
    /// Pixels per point, 0.5 to 4; 1 by default.
    scale: Option<f32>,
    /// By default, the one of the window.
    theme: Option<ThemeArg>,
    #[serde(default)]
    transparent: bool,
    /// Language of the texts; by default, the one of the window.
    language: Option<LangArg>,
}

impl ShotArgs {
    pub(super) fn build(&self) -> Result<Shot, String> {
        let size = [self.width.unwrap_or(1000), self.height.unwrap_or(640)];
        let scale = self.scale.unwrap_or(1.0);
        if !(200..=2000).contains(&size[0]) || !(150..=2000).contains(&size[1]) {
            return Err("width must be 200 to 2000 and height 150 to 2000.".into());
        }
        if !(0.5..=4.0).contains(&scale) {
            return Err("scale must be between 0.5 and 4.".into());
        }
        Ok(Shot {
            size,
            scale,
            dark: self.theme.map(|t| matches!(t, ThemeArg::Dark)),
            transparent: self.transparent,
            lang: self.language.map(Lang::from),
        })
    }
}

#[derive(Deserialize, JsonSchema)]
struct CaptureArgs {
    module: Option<ModuleArg>,
    #[serde(flatten)]
    shot: ShotArgs,
}

fn capture(c: &Ctx, a: CaptureArgs) -> Res {
    let shot = a.shot.build()?;
    let d = current(c);
    let m = a.module.map_or(d.module, Module::from);
    let r = solve(c, &d, m)?;
    let (png, size) = c.host.png(&d, m, &r, &shot)?;
    let v = json!({ "module": module_name(m), "width": size[0], "height": size[1] });
    Ok(Out {
        value: answer(&r, v),
        detail: format!("{} × {}", size[0], size[1]),
        image: Some(png),
    })
}
