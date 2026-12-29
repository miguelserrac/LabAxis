//! Genera las tablas compiladas a partir de `data/`.
//!
//! `labaxis-convert` escribe `crates/labaxis-data/compiled`; con `--check` solo
//! comprueba que regenerarlas no produce diferencias, y con
//! `--ciaaw pagina.htm` extrae los pesos atómicos de la página descargada.

use labaxis_data::convert;
use std::{fs, path::Path, process::ExitCode};

fn read(p: &Path) -> Result<String, String> {
    fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
}

fn run() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let weights = root.join("data/ciaaw/abridged-atomic-weights-2024.tsv");
    if let [flag, page] = &args[..] {
        if flag == "--ciaaw" {
            let html = read(Path::new(page))?;
            let head = format!(
                "# Pesos atómicos estándar abreviados 2024, CIAAW.\n# Origen: https://ciaaw.org/abridged-atomic-weights.htm\n# SHA-256 de la página: {}\n",
                convert::sha256(html.as_bytes())
            );
            return fs::write(&weights, head + &convert::ciaaw(&html)?).map_err(|e| e.to_string());
        }
    }
    let check = args.iter().any(|a| a == "--check");
    // El original tiene comentarios que no son UTF-8: se lee byte a byte.
    let raw = fs::read(root.join("data/minteq/minteq.v4.dat")).map_err(|e| e.to_string())?;
    let dat: String = raw.iter().map(|b| char::from(*b)).collect();
    let csv = read(&root.join("data/nbs/NBS_Tables_with_ErratumValues.csv"))?;
    let w = read(&weights)?;
    let m = convert::minteq(
        &dat,
        &read(&root.join("data/nombres/ligandos.tsv"))?,
        &read(&root.join("data/minteq/correcciones.tsv"))?,
    )?;
    let manifest = format!(
        "minteq\t{}\nnbs\t{}\nciaaw\t{}\n",
        convert::sha256(&raw),
        convert::sha256(csv.as_bytes()),
        convert::sha256(w.as_bytes()),
    );
    let out = root.join("crates/labaxis-data/compiled");
    for (name, text) in [
        ("minteq.tsv", &m.table),
        ("excluidas.tsv", &m.excluded),
        ("nbs.tsv", &convert::nbs(&csv)),
        ("manifest.tsv", &manifest),
    ] {
        let p = out.join(name);
        if !check {
            fs::write(&p, text).map_err(|e| e.to_string())?;
        } else if read(&p)? != *text {
            return Err(format!("{name} no coincide con lo que se genera"));
        }
    }
    println!(
        "{}: {} constantes, {} excluidas",
        if check { "Sin diferencias" } else { "Generado" },
        m.table.lines().count(),
        m.excluded.lines().count() - 1
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
