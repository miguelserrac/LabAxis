//! Imágenes, datos e informes de lo que se ve.

use crate::{
    app::{file_name, App},
    cards, paint,
    raster::{Image, Soft, MAX_SIDE},
    theme::{Accent, Tokens},
};
use egui::{pos2, CentralPanel, Color32, Frame, Margin};
use labaxis_core::{
    jobs::Results,
    plot::figure,
    project, report,
    scene::{self, Scene, Style},
    svg, table, Document, Lang, Module,
};
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub struct Picture {
    pub size: [f32; 2],
    pub scale: f32,
    pub dark: bool,
    pub transparent: bool,
    pub lang: Lang,
    pub accent: Accent,
}

impl Default for Picture {
    fn default() -> Picture {
        Picture {
            size: [960.0, 600.0],
            scale: 2.0,
            dark: false,
            transparent: false,
            lang: Lang::Es,
            accent: crate::theme::DEFAULT_ACCENT,
        }
    }
}

impl Picture {
    fn style(&self) -> Style {
        Style {
            dark: self.dark,
            transparent: self.transparent,
            lang: self.lang,
            titles: true,
        }
    }
}

fn soft(p: &Picture) -> Result<Soft, String> {
    let [w, h] = p.size;
    let ok = |x: f32| x >= 64.0 && x * p.scale <= MAX_SIDE as f32;
    if !(ok(w) && ok(h) && p.scale >= 0.5) {
        return Err(format!(
            "The image must be between 64 points and {MAX_SIDE} pixels on each side."
        ));
    }
    let mut s = Soft::new(p.size, p.scale, p.dark, p.accent);
    // Carga las fuentes, necesarias para medir los textos.
    s.frame(Vec::new(), |_| {});
    Ok(s)
}

fn scene_of(d: &Document, m: Module, r: &Results, p: &Picture, s: &Soft) -> Option<Scene> {
    let f = figure(d, m, r, p.lang)?;
    let measure = paint::measure(&s.ctx);
    Some(scene::build(&f, &d.view(m), p.size, p.style(), &measure))
}

/// El módulo como se ve en el centro de la ventana.
pub fn image(d: &Document, m: Module, r: &Results, p: &Picture) -> Result<Image, String> {
    let mut s = soft(p)?;
    let back = if p.transparent {
        Color32::TRANSPARENT
    } else {
        paint::color(p.style().surface())
    };
    if let Some(x) = scene_of(d, m, r, p, &s) {
        let zones = paint::texture(&s.ctx, &x);
        s.frame(Vec::new(), |ui| {
            paint::paint(ui.painter(), &x, pos2(0.0, 0.0), zones.as_ref());
        });
    } else {
        // Dos veces: los paneles se ajustan a su contenido en la segunda.
        for _ in 0..2 {
            s.frame(Vec::new(), |ui| {
                let fill = Tokens::of(ui).canvas;
                let fill = if p.transparent { back } else { fill };
                let f = Frame::new().fill(fill).inner_margin(Margin::same(20));
                CentralPanel::no_frame()
                    .frame(f)
                    .show(ui, |ui| cards::show(ui, d, m, r, p.lang));
            });
        }
    }
    Ok(s.image(back))
}

pub fn svg(d: &Document, m: Module, r: &Results, p: &Picture) -> Option<String> {
    let s = soft(p).ok()?;
    let x = scene_of(d, m, r, p, &s)?;
    Some(svg::write(&x, m.name(p.lang)))
}

/// Fecha UTC, `AAAA-MM-DD`.
pub fn today() -> String {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    date(s / 86_400)
}

/// Días desde 1970 en el calendario gregoriano.
fn date(days: u64) -> String {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn report(d: &Document, m: Module, r: &Results, l: Lang) -> String {
    let p = Picture::default();
    match soft(&p) {
        Ok(s) => report::html(d, m, r, l, &today(), &paint::measure(&s.ctx)),
        Err(_) => report::html(d, m, r, l, &today(), &scene::estimate),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum What {
    #[default]
    Png,
    Svg,
    Csv,
    Json,
    Report,
}

impl What {
    pub fn extension(self) -> &'static str {
        match self {
            What::Png => "png",
            What::Svg => "svg",
            What::Csv => "csv",
            What::Json => "json",
            What::Report => "html",
        }
    }
}

/// Opciones del cuadro de exportación.
#[derive(Clone, Copy, Debug)]
pub struct Draft {
    pub what: What,
    pub width: u32,
    pub dark: bool,
    pub transparent: bool,
    /// Tabla elegida para el CSV.
    pub table: usize,
}

impl Default for Draft {
    fn default() -> Draft {
        Draft {
            what: What::Png,
            width: 1920,
            dark: false,
            transparent: false,
            table: 0,
        }
    }
}

impl App {
    /// Contenido del archivo que se va a exportar.
    pub fn exported(&self, x: &Draft) -> Result<Vec<u8>, String> {
        let l = self.lang();
        let (d, m) = (&*self.doc, self.doc.module);
        let Some(r) = self.engine.exact() else {
            return Err(l
                .t(
                    "Espera a que termine el cálculo.",
                    "Wait for the calculation to finish.",
                )
                .into());
        };
        let p = Picture {
            scale: x.width as f32 / 960.0,
            dark: x.dark,
            transparent: x.transparent,
            lang: l,
            accent: self.settings.accent,
            ..Default::default()
        };
        match x.what {
            What::Png => image(d, m, r, &p)?.png(),
            What::Svg => svg(d, m, r, &p).map(String::into_bytes).ok_or_else(|| {
                l.t("Este módulo no tiene gráfica.", "This module has no plot.")
                    .into()
            }),
            What::Csv => {
                let t = table::tables(d, r, l);
                let t = t.get(x.table).ok_or_else(|| {
                    l.t("No hay datos que exportar.", "There is no data to export.")
                })?;
                Ok(t.csv().into_bytes())
            }
            What::Json => Ok(table::json(d, m, r, l).into_bytes()),
            What::Report => Ok(report(d, m, r, l).into_bytes()),
        }
    }

    /// Pide un archivo y escribe la exportación. Devuelve si se ha hecho.
    pub fn export(&mut self, x: &Draft) -> bool {
        let bytes = match self.exported(x) {
            Ok(b) => b,
            Err(e) => {
                self.error(e);
                return false;
            }
        };
        let e = x.what.extension();
        let name = self.hub.session.lock().name().unwrap_or_default();
        let name = file_name(&name);
        let file = crate::pick::save(&e.to_uppercase(), &name, e);
        file.is_some_and(|p| self.write(&p, &bytes))
    }

    fn write(&mut self, p: &Path, bytes: &[u8]) -> bool {
        let l = self.lang();
        match project::write_atomic(p, bytes) {
            Ok(()) => {
                self.notify(format!(
                    "{} {}",
                    l.t("Guardado en", "Saved to"),
                    p.display()
                ));
                true
            }
            Err(e) => {
                self.error(e.text(l).to_owned());
                false
            }
        }
    }

    /// Abre en el navegador la hoja para imprimir.
    pub fn print(&mut self) {
        let x = Draft {
            what: What::Report,
            ..Default::default()
        };
        match self.exported(&x) {
            Ok(b) => {
                let dir = std::env::temp_dir().join("LabAxis");
                let p = dir.join(format!("hoja-{}.html", std::process::id()));
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    return self.error(e.to_string());
                }
                let l = self.lang();
                if let Err(e) = project::write_atomic(&p, &b) {
                    self.error(e.text(l).to_owned());
                } else {
                    self.ctx.open_url(egui::OpenUrl::new_tab(file_url(&p)));
                    let t = self.t(
                        "La hoja se ha abierto en el navegador: imprímela con Ctrl+P.",
                        "The sheet was opened in the browser: print it with Ctrl+P.",
                    );
                    self.notify(t.to_owned());
                }
            }
            Err(e) => self.error(e),
        }
    }
}

/// Dirección de un archivo local, con lo que no sea seguro en una URL codificado.
fn file_url(p: &std::path::Path) -> String {
    let path = p.display().to_string().replace('\\', "/");
    let mut url = "file:///".to_owned();
    for b in path.trim_start_matches('/').bytes() {
        if b.is_ascii_alphanumeric() || b"/:-._~".contains(&b) {
            url.push(b as char);
        } else {
            url += &format!("%{b:02X}");
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_addresses() {
        let of = |p: &str| file_url(std::path::Path::new(p));
        assert_eq!(
            of("/tmp/a b#1%/ñ.html"),
            "file:///tmp/a%20b%231%25/%C3%B1.html"
        );
        assert_eq!(of("C:/Users/x/h.html"), "file:///C:/Users/x/h.html");
    }
    use labaxis_core::{examples, jobs::run_all};

    #[test]
    fn calendar() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(11_016), "2000-02-29");
        assert_eq!(date(20_454), "2026-01-01");
    }

    #[test]
    fn every_module_has_a_picture() {
        for id in [
            "phosphate_alpha",
            "iron_pourbaix",
            "neutralisation",
            "hcl_solution",
        ] {
            let d = examples::find(id).unwrap().build(Lang::Es);
            let r = run_all(&d, d.module, &|| false);
            let p = Picture {
                size: [480.0, 320.0],
                scale: 1.0,
                ..Default::default()
            };
            let i = image(&d, d.module, &r, &p).unwrap();
            assert_eq!((i.width, i.height), (480, 320));
            let mut seen: Vec<&[u8]> = i.rgba.chunks(4).collect();
            seen.sort_unstable();
            seen.dedup();
            assert!(seen.len() > 30, "{id}: {}", seen.len());
            let v = svg(&d, d.module, &r, &p);
            assert_eq!(v.is_some(), figure(&d, d.module, &r, Lang::Es).is_some());
        }
    }
}
