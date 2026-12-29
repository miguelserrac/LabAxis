//! Icono y metadatos del ejecutable en Windows.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../assets/icon.ico")
            .set("ProductName", "LabAxis")
            .set(
                "FileDescription",
                "LabAxis — Laboratorio de disoluciones y reacciones",
            )
            .set("CompanyName", "Miguel Serra Cortés")
            .set("LegalCopyright", "Copyright (c) 2026 Miguel Serra Cortés");
        // Solo en este ejecutable: un recurso de versión repetido no enlaza.
        r.compile_for("LabAxis")
            .expect("no se pudieron incrustar los recursos");
    }
}
