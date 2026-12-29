//! Imágenes sin abrir la ventana: `--captura`.

use crate::{
    app::{App, Start},
    export::{image, Picture},
    raster::{Image, Soft},
    settings::Settings,
    theme::Tokens,
};
use labaxis_core::{examples, jobs::run_all, project, Document, Lang, Module};
use std::{
    ffi::OsString,
    path::Path,
    time::{Duration, Instant},
};

pub const USAGE: &str = "LabAxis --captura proyecto.labaxis imagen.png [--ventana ANCHOxALTO] [--oscuro] [--en] [--escala N]";

/// Dibuja la ventana entera con un proyecto abierto.
pub fn window(d: Document, size: [f32; 2], scale: f32, dark: bool, lang: Lang) -> Image {
    let settings = Settings {
        dark,
        lang,
        ..Settings::default()
    };
    let mut s = Soft::new(size, scale, dark, settings.accent);
    let start = Start {
        document: Some(d),
        ..Start::default()
    };
    let mut app = App::new(&s.ctx, settings, start);
    let end = Instant::now() + Duration::from_secs(120);
    // Los paneles se ajustan a su contenido en los primeros fotogramas.
    let mut settled = 0;
    while settled < 4 && Instant::now() < end {
        s.frame(Vec::new(), |ui| app.frame(ui));
        if app.engine.busy() {
            std::thread::sleep(Duration::from_millis(5));
        } else {
            settled += 1;
        }
    }
    s.image(Tokens::current(&s.ctx, dark).canvas)
}

/// `--captura proyecto imagen.png` con sus opciones. `ejemplo:ID` abre uno de los
/// ejemplos incluidos.
pub fn command(args: &[OsString]) -> Result<(), String> {
    let mut files = Vec::new();
    let mut size = None;
    let (mut dark, mut lang, mut scale) = (false, Lang::Es, 2.0);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.to_string_lossy().as_ref() {
            "--ventana" => {
                let v = it.next().ok_or(USAGE)?.to_string_lossy().into_owned();
                let (w, h) = v.split_once('x').ok_or(USAGE)?;
                let n = |s: &str| {
                    s.parse::<f32>()
                        .ok()
                        .filter(|x| (300.0..=4000.0).contains(x))
                };
                size = Some([n(w).ok_or(USAGE)?, n(h).ok_or(USAGE)?]);
            }
            "--escala" => {
                let v = it
                    .next()
                    .and_then(|v| v.to_string_lossy().parse::<f32>().ok());
                scale = v.filter(|x| (0.5..=4.0).contains(x)).ok_or(USAGE)?;
            }
            "--oscuro" => dark = true,
            "--en" => lang = Lang::En,
            s if s.starts_with("--") => return Err(USAGE.into()),
            _ => files.push(a),
        }
    }
    let [from, to] = files[..] else {
        return Err(USAGE.into());
    };
    let name = from.to_string_lossy();
    let d = match name.strip_prefix("ejemplo:") {
        Some(id) => {
            let e = examples::find(id).ok_or_else(|| format!("No existe el ejemplo {id}"))?;
            e.build(lang)
        }
        None => project::load(Path::new(from)).map_err(|e| e.text(lang).to_owned())?,
    };
    let i = match size {
        Some(s) => window(d, s, scale, dark, lang),
        None => {
            let m: Module = d.module;
            let r = run_all(&d, m, &|| false);
            let p = Picture {
                dark,
                lang,
                scale,
                ..Picture::default()
            };
            image(&d, m, &r, &p)?
        }
    };
    project::write_atomic(Path::new(to), &i.png()?).map_err(|e| e.text(lang).to_owned())
}
