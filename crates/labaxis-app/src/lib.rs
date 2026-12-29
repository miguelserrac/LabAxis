//! Ventana de LabAxis.

pub mod app;
pub mod capture;
mod cards;
mod dialogs;
mod drawer;
mod engine;
pub mod export;
mod forms;
mod help;
mod icons;
mod paint;
mod palette;
mod panels;
mod pick;
mod raster;
mod recovery;
mod remote;
pub mod revive;
pub mod settings;
mod stage;
#[cfg(test)]
mod tests;
pub mod theme;
mod widgets;

pub use dialogs::licences;

/// Icono de la ventana a partir de un PNG de 8 bits con transparencia.
pub fn load_png(bytes: &[u8]) -> Option<egui::IconData> {
    let mut r = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .ok()?;
    let mut rgba = vec![0; r.output_buffer_size()?];
    let i = r.next_frame(&mut rgba).ok()?;
    rgba.truncate(i.buffer_size());
    (i.color_type == png::ColorType::Rgba).then_some(egui::IconData {
        rgba,
        width: i.width,
        height: i.height,
    })
}
