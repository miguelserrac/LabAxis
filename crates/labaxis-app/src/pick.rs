//! Diálogos del sistema para elegir archivos.

use std::path::PathBuf;

#[cfg(test)]
thread_local! {
    /// Archivo que «elige» el usuario en las pruebas.
    pub static CHOICE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn choice() -> Option<PathBuf> {
    CHOICE.with_borrow_mut(Option::take)
}

#[cfg(not(test))]
pub fn open(name: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(name, extensions)
        .pick_file()
}

#[cfg(test)]
pub fn open(_: &str, _: &[&str]) -> Option<PathBuf> {
    choice()
}

/// Destino de un archivo; `stem` no lleva extensión.
#[cfg(not(test))]
pub fn save(name: &str, stem: &str, extension: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter(name, &[extension])
        .set_file_name(format!("{stem}.{extension}"))
        .save_file()
}

#[cfg(test)]
pub fn save(_: &str, _: &str, _: &str) -> Option<PathBuf> {
    choice()
}
