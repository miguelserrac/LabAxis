//! LabAxis: laboratorio de química de disoluciones y de reacciones.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use labaxis_app::{
    app::{App, Start},
    capture,
    settings::{GpuChoice, Settings},
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

fn options(gpu: GpuChoice) -> eframe::NativeOptions {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("LabAxis")
        .with_app_id("LabAxis")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([900.0, 580.0])
        .with_drag_and_drop(true);
    if let Some(i) = labaxis_app::load_png(include_bytes!("../../../assets/icon.png")) {
        viewport = viewport.with_icon(i);
    }
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.power_preference = match gpu {
        GpuChoice::High => wgpu::PowerPreference::HighPerformance,
        GpuChoice::Low => wgpu::PowerPreference::LowPower,
    };
    setup.device_descriptor = Arc::new(|adapter| wgpu::DeviceDescriptor {
        label: Some("labaxis"),
        required_limits: adapter.limits(),
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..Default::default()
    });
    eframe::NativeOptions {
        viewport,
        centered: true,
        wgpu_options: egui_wgpu::WgpuConfiguration {
            wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Abre la ventana y la vuelve a crear si falla o si se pierde el dispositivo
/// gráfico.
fn run(start: &Start) -> Result<(), String> {
    let mut failures = 0;
    loop {
        let opened = Instant::now();
        let s = start.clone();
        let window = std::panic::AssertUnwindSafe(|| {
            let settings = Settings::load();
            eframe::run_native(
                "LabAxis",
                options(settings.gpu),
                Box::new(|cc| Ok(Box::new(App::open(cc, settings, s)))),
            )
            .map_err(|e| e.to_string())
        });
        let end = std::panic::catch_unwind(window);
        if start.heir.lock().is_none() {
            return end.unwrap_or_else(|_| Err("Error interno / Internal error".into()));
        }
        // Si se pierde una y otra vez no tiene sentido insistir.
        failures = if opened.elapsed() < Duration::from_secs(20) {
            failures + 1
        } else {
            1
        };
        if failures > 3 {
            // La copia de recuperación se ofrece en el próximo arranque.
            if let Some(h) = start.heir.lock().take() {
                if let Some(mut s) = h.safety {
                    s.keep(&h.session);
                }
            }
            return Err("La ventana falla una y otra vez / The window keeps failing".into());
        }
    }
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|a| a == "--captura") {
        if let Err(e) = capture::command(&args[1..]) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    let start = Start {
        open: args.first().map(PathBuf::from),
        live: true,
        ..Start::default()
    };
    if let Err(e) = run(&start) {
        // Sin consola en Windows: el error debe verse en una ventana.
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("LabAxis")
            .set_description(format!(
                "No se pudo iniciar LabAxis / LabAxis could not start\n\n{e}"
            ))
            .show();
        std::process::exit(1);
    }
}
