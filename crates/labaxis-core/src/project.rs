//! Lectura y escritura de proyectos `.labaxis`.

use crate::Document;
use labaxis_chem::Msg;
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

pub const SCHEMA: &str = "labaxis.project";
pub const SCHEMA_VERSION: u32 = 1;
pub const EXTENSION: &str = "labaxis";
/// Tamaño máximo de un proyecto.
const MAX_BYTES: u64 = 16 << 20;

#[derive(Serialize)]
struct Out<'a> {
    schema: &'a str,
    schema_version: u32,
    app_version: &'a str,
    /// Base con la que se guardó, para poder repetir el cálculo.
    database: String,
    #[serde(flatten)]
    doc: &'a Document,
}

#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    schema: String,
    #[serde(default)]
    schema_version: u32,
}

/// Versión y huella de la base de equilibrios.
pub fn database() -> String {
    let hash = labaxis_data::hash_of("minteq");
    format!("{} · SHA-256 {hash}", labaxis_data::BASE_VERSION)
}

pub fn to_json(doc: &Document) -> String {
    let out = Out {
        schema: SCHEMA,
        schema_version: SCHEMA_VERSION,
        app_version: env!("CARGO_PKG_VERSION"),
        database: database(),
        doc,
    };
    serde_json::to_string_pretty(&out).unwrap_or_default()
}

fn not_a_project() -> Msg {
    Msg::new(
        "not_a_project",
        "El archivo no es un proyecto de LabAxis.",
        "The file is not a LabAxis project.",
    )
}

pub fn from_json(s: &str) -> Result<Document, Msg> {
    let bad = |e: serde_json::Error| {
        Msg::new(
            "damaged",
            format!("El proyecto está dañado o no es válido: {e}."),
            format!("The project is damaged or not valid: {e}."),
        )
    };
    let head: Head = serde_json::from_str(s).map_err(bad)?;
    if head.schema != SCHEMA {
        return Err(not_a_project());
    }
    if head.schema_version > SCHEMA_VERSION {
        return Err(Msg::new(
            "newer",
            "El proyecto se guardó con una versión más reciente de LabAxis. Actualiza la aplicación para abrirlo.",
            "The project was saved with a newer version of LabAxis. Update the application to open it.",
        ));
    }
    let doc: Document = serde_json::from_str(s).map_err(bad)?;
    doc.validate()?;
    Ok(doc)
}

pub fn load(path: &Path) -> Result<Document, Msg> {
    let text = read_text(path, MAX_BYTES)?;
    from_json(&text)
}

/// Fecha y tamaño de un archivo, para saber si otro lo ha cambiado.
pub type Stamp = (SystemTime, u64);

pub fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn too_big(max: u64) -> Msg {
    Msg::new(
        "too_big",
        format!("El archivo supera el máximo de {} MB.", max >> 20),
        format!("The file exceeds the maximum of {} MB.", max >> 20),
    )
}

/// Texto UTF-8 de un archivo, sin marca de orden de bytes.
pub fn read_text(path: &Path, max: u64) -> Result<String, Msg> {
    let io = |e: std::io::Error| {
        Msg::new(
            "read",
            format!("No se puede leer {}: {e}.", path.display()),
            format!("Cannot read {}: {e}.", path.display()),
        )
    };
    let size = std::fs::metadata(path).map_err(io)?.len();
    if size > max {
        return Err(too_big(max));
    }
    let bytes = std::fs::read(path).map_err(io)?;
    let text = String::from_utf8(bytes).map_err(|_| {
        Msg::new(
            "encoding",
            "El archivo no es texto UTF-8. Guárdalo con esa codificación.",
            "The file is not UTF-8 text. Save it with that encoding.",
        )
    })?;
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

pub fn save(path: &Path, doc: &Document) -> Result<(), Msg> {
    let text = to_json(doc);
    // Mejor avisar ahora que descubrir después que el archivo no se abre.
    let whole = if text.len() as u64 > MAX_BYTES {
        Err(too_big(MAX_BYTES))
    } else {
        from_json(&text)
    };
    whole.map_err(|e| {
        Msg::new(
            "unsaveable",
            format!(
                "El proyecto no se ha guardado porque no se podría volver a abrir. {}",
                e.es
            ),
            format!(
                "The project was not saved because it could not be opened again. {}",
                e.en
            ),
        )
    })?;
    write_atomic(path, text.as_bytes())
}

/// Escribe en un archivo temporal contiguo y lo renombra al terminar.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), Msg> {
    let failed = |e: String| {
        Msg::new(
            "write",
            format!("No se puede escribir {}: {e}.", path.display()),
            format!("Cannot write {}: {e}.", path.display()),
        )
    };
    let name = path.file_name().ok_or_else(|| failed(String::new()))?;
    // Dos escrituras a la vez no deben compartir el temporal.
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_file_name(format!(
        ".{}.{}-{}.tmp",
        name.to_string_lossy(),
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    };
    write().map_err(|e| {
        // El original sigue intacto; solo sobra el temporal.
        let _ = std::fs::remove_file(&tmp);
        failed(e.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::examples;

    #[test]
    fn projects_survive_a_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("á b.labaxis");
        for e in examples::all() {
            let doc = e.build(crate::Lang::Es);
            save(&p, &doc).unwrap();
            assert_eq!(load(&p).unwrap(), doc, "{}", e.id);
        }
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("\"schema_version\": 1"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn never_writes_what_it_could_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.labaxis");
        let mut doc = Document::default();
        doc.system.celsius = f64::INFINITY;
        assert_eq!(save(&p, &doc).unwrap_err().code, "unsaveable");
        doc = Document::default();
        doc.kinetics.setup.reactions = "A -> B ; k\n".repeat(3000);
        assert_eq!(save(&p, &doc).unwrap_err().code, "unsaveable");
        doc = Document::default();
        doc.notes = "x".repeat(17 << 20);
        assert_eq!(save(&p, &doc).unwrap_err().code, "unsaveable");
        assert!(!p.exists());
    }

    #[test]
    fn writes_at_once_do_not_mix() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.labaxis");
        let write = |title: &str| {
            let doc = Document {
                title: title.into(),
                ..Default::default()
            };
            for _ in 0..30 {
                // En Windows el destino puede estar ocupado un instante.
                let _ = save(&p, &doc);
            }
            save(&p, &doc)
        };
        std::thread::scope(|s| {
            let other = s.spawn(|| write("b"));
            let mine = write("a");
            assert!(mine.is_ok() || other.join().unwrap().is_ok());
        });
        assert!(["a", "b"].contains(&load(&p).unwrap().title.as_str()));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn rejects_other_files() {
        assert_eq!(from_json("{}").unwrap_err().code, "not_a_project");
        assert_eq!(from_json("hola").unwrap_err().code, "damaged");
        let newer = to_json(&Document::default())
            .replace("\"schema_version\": 1", "\"schema_version\": 99");
        assert_eq!(from_json(&newer).unwrap_err().code, "newer");
        let odd = to_json(&Document::default()).replace("\"v\": []", "\"v\": [1.0]");
        assert_eq!(from_json(&odd).unwrap_err().code, "project");
        // Lo que falta toma su valor por defecto.
        let least = format!("{{\"schema\":\"{SCHEMA}\",\"schema_version\":1}}");
        assert_eq!(from_json(&least).unwrap(), Document::default());
    }
}
