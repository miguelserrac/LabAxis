//! La ventana manejada con ratón y teclado simulados.

use crate::{
    app::{App, Cmd, Start},
    drawer::Tab,
    forms::Part,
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

/// Lo que haría un cliente MCP con la misma sesión.
fn mcp(w: &Window, tool: &str, args: serde_json::Value) {
    use labaxis_mcp::tools;
    let host = std::sync::Arc::new(crate::remote::Remote(w.app.look.clone()));
    let c = tools::Ctx::new(w.app.hub.clone(), host, Vec::new(), Default::default());
    let t = tools::catalog().iter().find(|t| t.name == tool).unwrap();
    tools::call(&c, t, args).unwrap();
}

fn change(w: &Window, c: Command) {
    let m = Msg::new("x", "Cambio", "Change");
    w.app.hub.session.lock().execute(c, m);
}

#[test]
fn each_selector_changes_only_its_own() {
    use labaxis_solve::system::{Pe, Ph};
    for (lang, word) in [(Lang::Es, "Fijo"), (Lang::En, "Fixed")] {
        let d = examples::find("acetic_acid").unwrap().build(lang);
        let mut w = Window::new(Some(d), [1440.0, 900.0], false, lang);
        w.app.forms.show(Module::Equilibrium, Part::Conditions);
        w.settle();
        w.click(word);
        let s = w.app.doc.system.clone();
        assert_eq!((s.ph, s.pe), (Ph::Fixed(7.0), Pe::Off));
        let last = w.s.texts.iter().rev().find(|t| t.1 == word).unwrap();
        let at = last.0.center();
        w.click_at(at);
        let s = w.app.doc.system.clone();
        assert_eq!((s.ph, s.pe), (Ph::Fixed(7.0), Pe::Fixed(4.0)));
        assert!(!w.sees("widget ID"));
    }
}

#[test]
fn a_new_window_inherits_the_work() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.labaxis");
    project::save(&p, &Document::default()).unwrap();
    let mut s = labaxis_core::Session::open(Document::default(), p.clone());
    let m = Msg::new("t", "Título", "Title");
    s.execute(Command::Title("sin guardar".into()), m);
    let start = Start {
        open: Some(p),
        ..Start::default()
    };
    *start.heir.lock() = Some(crate::revive::Heir {
        session: s,
        ..Default::default()
    });
    let soft = Soft::new([1000.0, 700.0], 1.0, false, Settings::default().accent);
    let app = App::new(&soft.ctx, Settings::default(), start);
    assert_eq!(app.doc.title, "sin guardar");
    assert!(app.hub.session.lock().is_dirty());
}

/// Escribe al final del mecanismo sin esperar a que se confirme.
fn write_mechanism(w: &mut Window, text: &str) {
    let at = w.s.texts.iter().find(|t| t.1.contains("->")).unwrap().0;
    w.click_at(at.center());
    w.key(Key::End, Modifiers::COMMAND);
    w.send(vec![Event::Text(text.into())]);
}

fn press(w: &mut Window, key: Key, modifiers: Modifiers) {
    for pressed in [true, false] {
        w.send(vec![Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }]);
    }
}

#[test]
fn half_written_texts_are_not_lost() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.labaxis");
    // Guardar o cambiar de módulo confirma antes lo escrito.
    for module in [false, true] {
        let mut w = Window::example("arrhenius_fit");
        w.app.forms.show(Module::Kinetics, Part::Main);
        w.settle();
        write_mechanism(&mut w, "\nX -> Y ; k9");
        assert!(!w.app.doc.kinetics.setup.reactions.contains("k9"));
        if module {
            press(&mut w, Key::Num1, Modifiers::COMMAND);
        }
        CHOICE.set(Some(p.clone()));
        w.key(Key::S, Modifiers::COMMAND);
        let d = project::load(&p).unwrap();
        assert!(d.kinetics.setup.reactions.contains("k9"));
        assert!(!w.app.hub.session.lock().is_dirty());
        assert_eq!(w.app.doc.module == Module::Equilibrium, module);
    }
    // Cambiar de pestaña, también.
    let mut w = Window::example("arrhenius_fit");
    w.app.forms.show(Module::Kinetics, Part::Main);
    w.settle();
    write_mechanism(&mut w, "\nX -> Y ; k9");
    let at = w.find("Ajuste").unwrap();
    w.click_at(at);
    assert!(w.app.doc.kinetics.setup.reactions.contains("k9"));
    assert!(w.sees("Experimentos"));
    // Un cliente MCP que toca otra cosa no borra lo que se escribe; Ctrl+Z es del
    // campo y no del documento.
    let mut w = Window::example("arrhenius_fit");
    change(&w, Command::Notes("mías".into()));
    w.app.forms.show(Module::Kinetics, Part::Main);
    w.settle();
    write_mechanism(&mut w, "\nX -> Y ; k9");
    mcp(&w, "set_axes", serde_json::json!({ "legend": false }));
    press(&mut w, Key::Z, Modifiers::COMMAND);
    assert_eq!(w.app.hub.session.lock().doc().notes, "mías");
    write_mechanism(&mut w, "\nX -> Y ; k8");
    std::thread::sleep(Duration::from_millis(700));
    w.settle();
    assert!(w.app.doc.kinetics.setup.reactions.contains("k8"));
}

#[test]
fn a_number_being_typed_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.labaxis");
    let mut w = Window::example("acetic_acid");
    w.click("0.1");
    w.key(Key::A, Modifiers::COMMAND);
    w.write("0.5");
    assert_eq!(w.app.doc.system.inputs[0].total, 0.1);
    CHOICE.set(Some(p.clone()));
    w.key(Key::S, Modifiers::COMMAND);
    assert_eq!(project::load(&p).unwrap().system.inputs[0].total, 0.5);
}

#[test]
fn wrong_data_stay_in_the_field() {
    let mut w = Window::example("acetic_titration");
    let mut t = w.app.doc.titration.clone();
    (t.data.v, t.data.y) = (vec![0.0, 1.0], vec![2.88, 3.5]);
    change(&w, Command::Titration(t.clone()));
    w.app.forms.show(Module::Titration, Part::Fit);
    w.settle();
    let at = w.s.texts.iter().find(|t| t.1.contains("2.88")).unwrap().0;
    w.click_at(at.center());
    w.key(Key::End, Modifiers::COMMAND);
    w.write("\n2\t");
    std::thread::sleep(Duration::from_millis(700));
    w.settle();
    assert!(w.app.notices.is_empty(), "a medio escribir no es un error");
    w.write("x");
    w.click("DATOS MEDIDOS");
    assert!(w.app.notices.iter().any(|n| n.error));
    let typed = |t: &(egui::Rect, String)| t.1.contains('x') && t.1.contains("2.88");
    assert!(w.s.texts.iter().any(typed));
    assert_eq!(w.app.doc.titration.data, t.data);
}

#[test]
fn looking_at_a_form_changes_nothing() {
    use labaxis_solve::{
        kinetics::Law,
        system::{Input, Ph},
    };
    for id in ["acetic_titration", "arrhenius_fit"] {
        let mut d = examples::find(id).unwrap().build(Lang::Es);
        // Valores que un cliente MCP puede poner y los controles no alcanzan.
        d.thermo.curve.reference = 350.0;
        d.thermo.curve.to = 400.0;
        d.kinetics.setup.celsius = 500.0;
        d.kinetics.setup.end = 1e-13;
        if let Some(r) = d.kinetics.setup.rates.first_mut() {
            r.law = Law::Arrhenius { a: 1.0, ea: 2000.0 };
            d.kinetics.params.clear();
        }
        d.system.ph = Ph::Fixed(17.5);
        d.system.fixed.push(Input {
            name: "Cl-".into(),
            total: 4.0,
        });
        d.diagrams.pourbaix.eh = [-4.0, 4.0];
        d.diagrams.curves.from = -45.0;
        d.calc.factor = 1e7;
        d.calc.preparation.purity = 1e-4;
        for m in Module::ALL {
            d.module = m;
            let mut w = Window::new(Some(d.clone()), [1000.0, 700.0], false, Lang::Es);
            for p in [
                Part::Main,
                Part::Solution,
                Part::Conditions,
                Part::Constants,
                Part::Fit,
            ] {
                w.app.forms.show(m, p);
                w.send(Vec::new());
                w.send(Vec::new());
                assert_eq!(*w.app.doc, d, "{id} {m:?} {p:?}");
            }
        }
    }
}

#[test]
fn undo_is_offered_only_for_the_last_step() {
    let mut w = Window::example("acetic_acid");
    change(&w, Command::Notes("mías".into()));
    mcp(&w, "set_axes", serde_json::json!({ "legend": false }));
    w.settle();
    assert!(w.sees("MCP · set_axes") && w.find("Deshacer").is_none());
    let salt =
        serde_json::json!({ "substances": [{ "name": "NaCl", "concentration_mol_l": 0.1 }] });
    mcp(&w, "define_system", salt.clone());
    w.settle();
    w.click("Deshacer");
    assert_eq!(w.app.doc.system.inputs[0].name, "CH3COOH");
    assert_eq!(w.app.doc.notes, "mías");
    mcp(&w, "define_system", salt);
    change(&w, Command::Notes("otras".into()));
    w.settle();
    assert!(w.find("Deshacer").is_none());
}

#[test]
fn constants_are_never_from_another_calculation() {
    let mut w = Window::example("acetic_acid");
    w.app.exec(Cmd::Show(Tab::Constants));
    w.settle();
    assert!(w.sees("Constantes usadas (2)"));
    let mut d = examples::find("iron_pourbaix").unwrap().build(Lang::Es);
    d.diagrams.pourbaix.resolution = 1024;
    change(&w, Command::Document(Box::new(d)));
    w.send(Vec::new());
    std::thread::sleep(Duration::from_millis(300));
    w.send(Vec::new());
    if w.app.engine.busy() {
        assert!(!w.sees("Constantes usadas (") && !w.sees("Acetate"));
    }
}

#[test]
fn dialogs_respect_what_others_changed() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.labaxis");
    let mut w = Window::example("acetic_acid");
    w.app.exec(Cmd::Project);
    w.settle();
    change(&w, Command::Title("de MCP".into()));
    w.settle();
    w.click("Aceptar");
    assert_eq!(w.app.doc.title, "de MCP");
    // Otra ventana guarda en el mismo archivo.
    CHOICE.set(Some(p.clone()));
    w.key(Key::S, Modifiers::COMMAND);
    change(&w, Command::Notes("mías".into()));
    let other = Document {
        title: "de la otra ventana".into(),
        ..Default::default()
    };
    project::save(&p, &other).unwrap();
    w.key(Key::S, Modifiers::COMMAND);
    assert!(w.sees("El archivo ha cambiado en el disco"));
    w.click("Cancelar");
    assert_eq!(project::load(&p).unwrap(), other);
    w.key(Key::S, Modifiers::COMMAND);
    w.click("Sustituir");
    assert_eq!(project::load(&p).unwrap().notes, "mías");
    assert!(!w.app.hub.session.lock().is_dirty());
}

#[test]
fn an_example_follows_the_language() {
    let mut w = Window::example("acetic_acid");
    w.app.exec(Cmd::Lang(Lang::En));
    w.settle();
    let en = examples::find("acetic_acid").unwrap().build(Lang::En);
    assert_eq!((&w.app.doc.title, &w.app.doc.notes), (&en.title, &en.notes));
    assert!(!w.app.hub.session.lock().is_dirty());
    change(&w, Command::Title("mío".into()));
    w.app.exec(Cmd::Lang(Lang::Es));
    w.settle();
    assert_eq!(w.app.doc.title, "mío");
}

#[test]
fn the_drawer_keeps_its_height() {
    let mut w = Window::example("acetic_acid");
    let top = |w: &Window| w.s.texts.iter().find(|t| t.1 == "Tabla").unwrap().0.top();
    for tab in [Tab::Log, Tab::Messages, Tab::Constants, Tab::Table] {
        w.app.exec(Cmd::Show(tab));
        for _ in 0..5 {
            w.send(Vec::new());
        }
        let y = top(&w);
        assert!((680.0..700.0).contains(&y), "{y}");
    }
}
