//! Herramientas de proyecto e historial.

use super::*;
use crate::paths;
use labaxis_core::{examples, project, Session};
use std::path::Path;

pub fn tools() -> Vec<Tool> {
    vec![
        tool(
            "get_project",
            "Read the project",
            Effect::Read,
            "Everything the project contains: the solution, the diagrams, the titration, the \
             mechanism, the thermochemistry and the calculations, with the status of what the \
             window shows. Measured data are only counted.",
            get,
        ),
        tool(
            "new_project",
            "New project",
            Effect::Files,
            "Start an empty project. Refuses to drop unsaved changes unless discard_changes is \
             true. It can be undone.",
            fresh,
        ),
        tool(
            "open_project",
            "Open a project",
            Effect::Files,
            "Open a .labaxis file in the window. Refuses to drop unsaved changes unless \
             discard_changes is true. The undo history starts again with the project.",
            open,
        ),
        tool(
            "save_project",
            "Save the project",
            Effect::Files,
            "Save the project to its own file or to a new path. An existing file is only replaced \
             with overwrite: true, unless it is the project's own.",
            save,
        ),
        tool(
            "load_example",
            "Load an example",
            Effect::Files,
            "Open one of the built-in examples, or list them when no id is given. Refuses to drop \
             unsaved changes unless discard_changes is true. It can be undone.",
            example,
        ),
        tool(
            "undo",
            "Undo",
            Effect::Edit,
            "Undo the last changes, made by a client or in the window.",
            undo,
        ),
        tool(
            "redo",
            "Redo",
            Effect::Edit,
            "Redo changes that were undone.",
            redo,
        ),
    ]
}

fn get(c: &Ctx, _: NoArgs) -> Res {
    let (d, r) = visible(c)?;
    let v = {
        let s = c.hub.session.lock();
        json!({
            "title": d.title,
            "project_notes": d.notes,
            "file": s.path,
            "unsaved_changes": s.is_dirty(),
            "module": module_name(d.module),
            "can_undo": s.can_undo().map(en),
            "can_redo": s.can_redo().map(en),
        })
    };
    let mut v = v;
    v["system"] = system::describe(&d.system);
    v["diagrams"] = json!({
        "shown": d.diagrams.kind,
        "curves": equilibrium::describe_curves(&d.diagrams.curves),
        "pourbaix": equilibrium::describe_pourbaix(&d.diagrams.pourbaix),
    });
    let mut t = titration::describe(&d.titration.setup);
    t["panel"] = json!(d.titration.companion);
    t["measured_points"] = d.titration.data.v.len().into();
    t["fit_parameters"] = json!(d.titration.data.params);
    v["titration"] = t;
    let mut k = kinetics::describe(&d.kinetics.setup);
    k["experiments"] = d
        .kinetics
        .data
        .iter()
        .map(|e| {
            json!({ "name": e.name, "temperature_c": e.celsius, "times": e.t.len(),
                    "species": e.series.iter().map(|s| &s.species).collect::<Vec<_>>() })
        })
        .collect();
    k["fit_parameters"] = json!(d.kinetics.params);
    v["kinetics"] = k;
    v["thermo"] = json!({
        "view": d.thermo.kind,
        "equation": d.thermo.equation,
        "curve": d.thermo.curve,
        "measured_points": d.thermo.data.len(),
        "fit_delta_cp": d.thermo.with_dcp,
    });
    v["calc"] = json!(d.calc);
    let name = module_name(d.module);
    Ok(Out::new(
        answer(&r, v),
        name.as_str().unwrap_or_default().to_owned(),
    ))
}

const DIRTY: &str = "The open project has unsaved changes. Save it with save_project or pass \
                     discard_changes: true.";

/// Resumen del proyecto que queda abierto, con el estado de lo que se ve.
fn brief(c: &Ctx) -> Value {
    let file = c.hub.session.lock().path.clone();
    changed(c, |d| {
        json!({
            "title": d.title,
            "project_notes": d.notes,
            "file": file,
            "module": module_name(d.module),
        })
    })
}

/// Sustituye el documento sin perder el historial. El proyecto nuevo no tiene
/// archivo, así que deshacer no puede acabar guardándose encima de otro.
fn switch(c: &Ctx, d: Document, discard: bool, tool: &str) -> Result<(), String> {
    let mut s = c.hub.session.lock();
    if s.is_dirty() && !discard {
        return Err(DIRTY.into());
    }
    s.seal();
    s.execute(Command::Document(Box::new(d)), label(tool));
    s.seal();
    s.detach();
    Ok(())
}

#[derive(Deserialize, JsonSchema)]
struct NewArgs {
    /// Drop the unsaved changes of the open project.
    #[serde(default)]
    discard_changes: bool,
}

fn fresh(c: &Ctx, a: NewArgs) -> Res {
    switch(c, Document::default(), a.discard_changes, "new_project")?;
    Ok(Out::new(brief(c), ""))
}

pub(super) fn show(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[derive(Deserialize, JsonSchema)]
struct OpenArgs {
    /// Absolute local path of a .labaxis file.
    path: String,
    /// Drop the unsaved changes of the open project.
    #[serde(default)]
    discard_changes: bool,
}

fn open(c: &Ctx, a: OpenArgs) -> Res {
    let p = paths::check(&a.path, &[project::EXTENSION], &c.folders)?;
    let d = project::load(&p).map_err(fail)?;
    {
        let mut s = c.hub.session.lock();
        if s.is_dirty() && !a.discard_changes {
            return Err(DIRTY.into());
        }
        // Con el historial del anterior, deshacer dejaría su contenido con el
        // archivo de este.
        *s = Session::open(d, p.clone());
    }
    Ok(Out::new(brief(c), show(&p)))
}

#[derive(Deserialize, JsonSchema)]
struct SaveArgs {
    /// Absolute local path ending in .labaxis. By default, the file of the open project.
    path: Option<String>,
    /// Replace an existing file other than the project's own.
    #[serde(default)]
    overwrite: bool,
}

fn save(c: &Ctx, a: SaveArgs) -> Res {
    let (id, doc, file, other) = {
        let s = c.hub.session.lock();
        let other = s.changed_on_disk();
        (s.id(), s.doc().clone(), s.path.clone(), other)
    };
    let target = match (&a.path, &file) {
        (Some(p), _) => p.clone(),
        (None, Some(f)) => f.to_string_lossy().into_owned(),
        (None, None) => return Err("The project has no file yet: give a path.".into()),
    };
    let own = file.as_deref() == Some(Path::new(target.trim()));
    if own && other && !a.overwrite {
        return Err(
            "The file was changed by another program or window since it was opened. Pass \
             overwrite: true to replace it, or give another path."
                .into(),
        );
    }
    let p = paths::check_new(
        &target,
        &[project::EXTENSION],
        &c.folders,
        a.overwrite || own,
    )?;
    project::save(&p, &doc).map_err(fail)?;
    let pending = {
        let mut s = c.hub.session.lock();
        // Mientras tanto puede haberse abierto otro proyecto.
        if s.id() == id {
            s.saved_to(doc, p.clone());
        }
        s.is_dirty()
    };
    Ok(Out::new(
        json!({ "path": p, "unsaved_changes": pending }),
        show(&p),
    ))
}

#[derive(Deserialize, JsonSchema)]
struct ExampleArgs {
    /// Id of the example. Omit it to get the list.
    id: Option<String>,
    /// Drop the unsaved changes of the open project.
    #[serde(default)]
    discard_changes: bool,
}

fn example(c: &Ctx, a: ExampleArgs) -> Res {
    let Some(id) = a.id else {
        let list: Vec<Value> = examples::all()
            .iter()
            .map(|e| {
                json!({ "id": e.id, "module": module_name(e.module), "name": e.en,
                        "about": e.about[1] })
            })
            .collect();
        return Ok(Out::new(json!({ "examples": list }), ""));
    };
    let e = examples::find(id.trim()).ok_or_else(|| {
        let ids: Vec<&str> = examples::all().iter().map(|e| e.id).collect();
        format!(
            "There is no example \"{id}\". Available: {}.",
            ids.join(", ")
        )
    })?;
    switch(c, e.build(c.host.lang()), a.discard_changes, "load_example")?;
    Ok(Out::new(brief(c), e.id))
}

#[derive(Deserialize, JsonSchema)]
struct StepsArgs {
    /// Number of steps, 1 to 100; 1 by default.
    #[schemars(range(min = 1, max = 100))]
    steps: Option<usize>,
}

fn history(c: &Ctx, a: &StepsArgs, back: bool) -> Res {
    let n = a.steps.unwrap_or(1);
    if !(1..=100).contains(&n) {
        return Err("steps must be between 1 and 100.".into());
    }
    let (done, more) = {
        let mut s = c.hub.session.lock();
        let mut done = Vec::new();
        for _ in 0..n {
            match if back { s.undo() } else { s.redo() } {
                Some(l) => done.push(en(&l)),
                None => break,
            }
        }
        (done, (s.can_undo().is_some(), s.can_redo().is_some()))
    };
    if done.is_empty() {
        return Err(format!(
            "There is nothing to {}.",
            if back { "undo" } else { "redo" }
        ));
    }
    let detail = done.join(", ");
    let v = changed(c, |d| {
        json!({
            "steps": done,
            "can_undo": more.0,
            "can_redo": more.1,
            "module": module_name(d.module),
        })
    });
    Ok(Out::new(v, detail))
}

fn undo(c: &Ctx, a: StepsArgs) -> Res {
    history(c, &a, true)
}

fn redo(c: &Ctx, a: StepsArgs) -> Res {
    history(c, &a, false)
}
