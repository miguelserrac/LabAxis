//! La ventana manejada con ratón y teclado simulados.

use crate::{
    app::{App, Cmd, Start},
    drawer::Tab,
    pick::CHOICE,
    raster::Soft,
    settings::Settings,
};
use egui::{pos2, Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use labaxis_core::{examples, project, Command, Document, Lang, Module, Msg};
use std::time::{Duration, Instant};

struct Window {
    s: Soft,
    app: App,
}

impl Window {
    fn new(d: Option<Document>, size: [f32; 2], dark: bool, lang: Lang) -> Window {
        let settings = Settings {
            dark,
            lang,
            ..Settings::default()
        };
        let s = Soft::new(size, 1.0, dark, settings.accent);
        let start = Start {
            document: d,
            ..Start::default()
        };
        let app = App::new(&s.ctx, settings, start);
        let mut w = Window { s, app };
        w.settle();
        w
    }

    fn example(id: &str) -> Window {
        let d = examples::find(id).unwrap().build(Lang::Es);
        Window::new(Some(d), [1440.0, 900.0], false, Lang::Es)
    }

    fn send(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.s.frame(events, |ui| self.app.frame(ui))
    }

    /// Espera a que terminen los cálculos y se asiente la disposición.
    fn settle(&mut self) {
        let end = Instant::now() + Duration::from_secs(60);
        let mut calm = 0;
        while calm < 3 {
            assert!(Instant::now() < end, "el cálculo no termina");
            self.send(Vec::new());
            if self.app.engine.busy() {
                std::thread::sleep(Duration::from_millis(2));
                calm = 0;
            } else {
                calm += 1;
            }
        }
    }

    fn click_at(&mut self, p: Pos2) {
        self.click_with(p, 1, Modifiers::NONE);
    }

    fn click_with(&mut self, p: Pos2, times: usize, m: Modifiers) {
        self.send(vec![Event::PointerMoved(p)]);
        for _ in 0..times {
            for pressed in [true, false] {
                self.send(vec![Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: m,
                }]);
            }
        }
        self.settle();
    }

    fn find(&self, text: &str) -> Option<Pos2> {
        let t = self.s.texts.iter().find(|t| t.1 == text)?;
        Some(t.0.center())
    }

    #[track_caller]
    fn click(&mut self, text: &str) {
        let Some(p) = self.find(text) else {
            panic!(
                "no se ve «{text}» en {:?}",
                self.labels()
                    .split_off(self.labels().len().saturating_sub(40))
            );
        };
        self.click_at(p);
    }

    fn labels(&self) -> Vec<&str> {
        self.s.texts.iter().map(|t| t.1.as_str()).collect()
    }

    fn sees(&self, text: &str) -> bool {
        self.s.texts.iter().any(|t| t.1.contains(text))
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.send(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
        self.settle();
    }

    fn write(&mut self, text: &str) {
        self.send(vec![Event::Text(text.into())]);
        self.settle();
    }
}

#[test]
fn every_example_is_drawn_whole() {
    let mut list: Vec<_> = examples::all().iter().collect();
    // Se reparten entre los núcleos para no alargar las pruebas.
    let half = list.split_off(list.len() / 2);
    let run = |list: Vec<&'static examples::Example>| {
        for (i, e) in list.into_iter().enumerate() {
            for l in [Lang::Es, Lang::En] {
                let dark = (i % 2 == 0) == (l == Lang::Es);
                let w = Window::new(Some(e.build(l)), [1440.0, 900.0], dark, l);
                let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0));
                for (r, t) in &w.s.texts {
                    assert!(
                        screen.contains_rect(r.shrink(1.0))
                            || r.top() > 700.0
                            || r.width() > 300.0
                            || w.app.tab != Tab::Table
                            || t.len() > 60,
                        "{}: «{t}» {r:?}",
                        e.id
                    );
                    let odd = |x: &str| ["NaN", "inf", "-inf"].contains(&x);
                    assert!(!t.split_whitespace().any(odd), "{}: {t}", e.id);
                }
                assert!(
                    w.sees(l.t("Verificado", "Verified"))
                        || w.sees(l.t("Con avisos", "With warnings")),
                    "{}",
                    e.id
                );
                assert!(!w.sees(l.t("Sin solución", "No solution")), "{}", e.id);
            }
        }
    };
    std::thread::scope(|s| {
        s.spawn(|| run(half));
        run(list);
    });
}

#[test]
fn modules_and_panels_answer_to_clicks() {
    let mut w = Window::new(None, [1440.0, 900.0], false, Lang::Es);
    for m in Module::ALL {
        w.click(m.name(Lang::Es));
        assert_eq!(w.app.doc.module, m);
        // Todas las secciones de la izquierda y del panel inferior.
        for s in [
            "Disolución",
            "Muestra",
            "Condiciones",
            "Constantes",
            "Ajuste",
            "Mecanismo",
            "Diagrama",
        ] {
            if w.find(s).is_some_and(|p| p.x < 300.0 && p.y < 80.0) {
                w.click(s);
            }
        }
        for t in [Tab::Messages, Tab::Constants, Tab::Log, Tab::Table] {
            w.app.exec(Cmd::Show(t));
            w.settle();
        }
    }
}

#[test]
fn adding_a_substance_and_undoing_it() {
    let mut w = Window::example("acetic_acid");
    w.click("Añadir: NaCl, Fe+3, acético…");
    w.write("acetato de sodio");
    w.key(Key::Enter, Modifiers::NONE);
    let names = |w: &Window| -> Vec<String> {
        let i = &w.app.doc.system.inputs;
        i.iter().map(|x| x.name.clone()).collect()
    };
    assert_eq!(names(&w), ["CH3COOH", "CH3COONa"]);
    assert!(w.sees("Na⁺"));
    w.key(Key::Escape, Modifiers::NONE);
    w.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(names(&w), ["CH3COOH"]);
    w.key(Key::Y, Modifiers::COMMAND);
    assert_eq!(names(&w).len(), 2);
}

#[test]
fn numbers_are_typed_with_units() {
    let mut w = Window::example("acetic_acid");
    w.click("0.1");
    w.key(Key::A, Modifiers::COMMAND);
    w.write("5 mM");
    w.key(Key::Enter, Modifiers::NONE);
    assert!((w.app.doc.system.inputs[0].total - 0.005).abs() < 1e-15);
}

#[test]
fn the_palette_finds_examples_and_actions() {
    let mut w = Window::new(None, [1440.0, 900.0], false, Lang::Es);
    w.key(Key::K, Modifiers::COMMAND);
    w.write("ejemplo hierro");
    w.key(Key::Enter, Modifiers::NONE);
    assert_eq!(w.app.doc.module, Module::Diagrams, "{:?}", w.app.doc.title);
    w.key(Key::K, Modifiers::COMMAND);
    w.write("english");
    w.key(Key::Enter, Modifiers::NONE);
    assert!(w.sees("Equilibrium"));
}

#[test]
fn dialogs_open_and_close() {
    let mut w = Window::new(None, [1100.0, 700.0], true, Lang::Es);
    for c in [
        Cmd::Settings,
        Cmd::Shortcuts,
        Cmd::Mcp,
        Cmd::About,
        Cmd::Export,
        Cmd::Project,
    ] {
        w.app.exec(c);
        w.settle();
        assert!(w.app.dialog.is_some());
        w.key(Key::Escape, Modifiers::NONE);
        assert!(w.app.dialog.is_none());
    }
    w.app.exec(Cmd::Settings);
    w.settle();
    w.click("Acerca de LabAxis y licencias");
    w.click("Licencias de terceros");
    assert!(w.app.dialog.is_some());
}

#[test]
fn outside_changes_are_seen_and_undone() {
    let mut w = Window::example("acetic_acid");
    let mut s = w.app.doc.system.clone();
    s.inputs[0].total = 0.2;
    let m = Msg::new("system", "Sistema", "System");
    w.app.hub.session.lock().execute(Command::System(s), m);
    w.settle();
    assert_eq!(w.app.doc.system.inputs[0].total, 0.2);
    assert!(w.find("0.2").is_some());
    w.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(w.app.doc.system.inputs[0].total, 0.1);
}

#[test]
fn projects_are_saved_and_opened() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("prueba.labaxis");
    let mut w = Window::example("halides");
    let doc = w.app.doc.clone();
    CHOICE.set(Some(p.clone()));
    w.key(Key::S, Modifiers::COMMAND);
    assert_eq!(project::load(&p).unwrap(), *doc);
    // Sin cambios, abrir otro ejemplo no pregunta nada.
    w.app.exec(Cmd::Example("iron_pourbaix"));
    w.settle();
    assert!(w.app.dialog.is_none());
    CHOICE.set(Some(p));
    w.key(Key::O, Modifiers::COMMAND);
    assert_eq!(w.app.doc, doc);
    // Con cambios sí, y «Cancelar» lo deja como estaba.
    w.key(Key::Num1, Modifiers::COMMAND);
    w.app.add_input("Fe+3");
    w.key(Key::N, Modifiers::COMMAND);
    w.click("Cancelar");
    assert!(w.app.doc.system.inputs.iter().any(|x| x.name == "Fe+3"));
}

#[test]
fn everything_can_be_exported() {
    use crate::export::{Draft, What};
    let dir = tempfile::tempdir().unwrap();
    for id in ["acetic_titration", "iron_pourbaix", "hcl_solution"] {
        let mut w = Window::example(id);
        for (what, head) in [
            (What::Png, &b"\x89PNG"[..]),
            (What::Svg, b"<svg"),
            (What::Csv, b""),
            (What::Json, b"{"),
            (What::Report, b"<!DOCTYPE html>"),
        ] {
            if what == What::Svg && id == "hcl_solution" {
                continue;
            }
            let p = dir.path().join(format!("{id}.{}", what.extension()));
            CHOICE.set(Some(p.clone()));
            let x = Draft {
                what,
                ..Default::default()
            };
            assert!(w.app.export(&x), "{id} {}", what.extension());
            let b = std::fs::read(&p).unwrap();
            assert!(
                b.len() > 100 && b.starts_with(head),
                "{id} {}",
                what.extension()
            );
        }
    }
}

/// Sin cambios no se pide otro fotograma: es lo que mantiene el consumo a cero.
#[test]
fn an_idle_window_does_not_repaint() {
    let mut w = Window::example("acetic_titration");
    w.settle();
    let out = w.send(Vec::new());
    let v = &out.viewport_output[&egui::ViewportId::ROOT];
    assert!(
        v.repaint_delay > Duration::from_millis(500),
        "{:?}",
        v.repaint_delay
    );
}

/// Clics y teclas al azar por toda la ventana, también en tamaños pequeños.
#[test]
fn random_use_does_not_break() {
    let run = |seed: u64| {
        let mut x = seed;
        let mut next = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let size = [[1440.0, 900.0], [900.0, 580.0], [1920.0, 1080.0]][seed as usize % 3];
        let mut w = Window::new(None, size, seed.is_multiple_of(2), Lang::En);
        for _ in 0..220 {
            let p = pos2(next(size[0] as u64) as f32, next(size[1] as u64) as f32);
            let n = next(12);
            match n {
                0 => w.app.exec(Cmd::Module(Module::ALL[next(6) as usize])),
                1 => {
                    let all = examples::all();
                    w.app
                        .exec(Cmd::Example(all[next(all.len() as u64) as usize].id));
                }
                2 => {
                    w.send(vec![Event::Text(
                        ["7", "NaCl", "-", "Fe+3", "e", "\u{3b1}"][next(6) as usize].into(),
                    )]);
                }
                3 => {
                    let k = [
                        Key::Enter,
                        Key::Escape,
                        Key::Backspace,
                        Key::Tab,
                        Key::Z,
                        Key::F,
                        Key::Delete,
                    ][next(7) as usize];
                    let m = if k == Key::Z {
                        Modifiers::COMMAND
                    } else {
                        Modifiers::NONE
                    };
                    w.send(vec![Event::Key {
                        key: k,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: m,
                    }]);
                }
                4 => {
                    w.send(vec![
                        Event::PointerMoved(p),
                        Event::Zoom(if next(2) == 0 { 1.3 } else { 0.7 }),
                    ]);
                }
                _ => {
                    w.send(vec![Event::PointerMoved(p)]);
                    let q = p + Vec2::new(next(80) as f32 - 40.0, next(80) as f32 - 40.0);
                    let to = if n < 9 { p } else { q };
                    for (pressed, pos) in [(true, p), (false, to)] {
                        w.send(vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ]);
                    }
                }
            }
            w.send(Vec::new());
        }
        w.settle();
    };
    std::thread::scope(|s| {
        for k in 1..=4u64 {
            s.spawn(move || run(k * 7919));
        }
    });
}

/// Capturas de los diálogos para revisarlas a mano:
/// `LABAXIS_SHOTS=carpeta cargo test -p labaxis-app dialog_shots`.
#[test]
fn dialog_shots() {
    let Some(dir) = std::env::var_os("LABAXIS_SHOTS").map(std::path::PathBuf::from) else {
        return;
    };
    let list = [
        ("ajustes", Cmd::Settings),
        ("atajos", Cmd::Shortcuts),
        ("mcp", Cmd::Mcp),
        ("acerca", Cmd::About),
        ("exportar", Cmd::Export),
        ("proyecto", Cmd::Project),
        ("paleta", Cmd::Palette),
    ];
    for (i, (name, c)) in list.into_iter().enumerate() {
        let dark = i % 2 == 1;
        let mut w = Window::new(None, [1200.0, 780.0], dark, Lang::Es);
        w.app.exec(c);
        w.settle();
        if name == "paleta" {
            w.write("calcio");
        }
        let back = crate::theme::Tokens::current(&w.s.ctx, dark).canvas;
        let png = w.s.image(back).png().unwrap();
        std::fs::write(dir.join(format!("{name}.png")), png).unwrap();
    }
}
