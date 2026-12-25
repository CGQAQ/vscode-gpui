//! Undo with one list of steps for each cell, and with one for all of them.
use super::*;
use gpui::AsyncApp;

const CELLS: [&str; 3] = ["a = 1", "b = 2", "# Title"];

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-undo");
    fs::create_dir_all(&base).unwrap();
    let cells = CELLS.iter().enumerate().map(|(index, text)| {
        let language = if index == 2 { "markdown" } else { "python" };
        json!({ "language": language, "text": text })
    });
    let book = json!({ "cells": cells.collect::<Vec<_>>() }).to_string();
    fs::write(base.join("steps.gpnb"), book).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/notebook-edit-fixture"),
        ],
    }
}

fn book(app: &Workbench) -> &notebook::Notebook {
    let book = app.tabs.iter().find_map(|tab| match tab {
        Tab::Notebook(book) => Some(book),
        _ => None,
    });
    book.expect("The notebook is open")
}

fn editor(app: &Workbench, index: usize) -> Entity<EditorState> {
    book(app).code().nth(index).unwrap().0.clone()
}

fn texts(app: &Workbench, cx: &App) -> Vec<String> {
    let cells = book(app).code();
    cells
        .map(|(editor, _)| editor.read(cx).value().to_string())
        .collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("notebook-undo")).unwrap();
    let path = base.join("steps.gpnb");
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    // Put the cursor in front of the text of a cell.
    let enter = |cx: &mut AsyncApp, index: usize| {
        run(cx, "notebook.focusTop");
        for _ in 0..index {
            run(cx, "notebook.focusNextEditor");
        }
        if index == 0 {
            run(cx, "notebook.cell.edit");
        }
        view.update(cx, |app, cx| {
            assert_eq!(book(app).selection.focus, index);
            editor(app, index).update(cx, |state, cx| {
                state.set_selections(vec![(0..0, false)], cx);
            });
        });
        draw(cx, "");
    };
    let all = |cx: &mut AsyncApp| view.read_with(cx, texts);
    let focus = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).selection.focus);
    let is_dirty = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.tabs[app.active].dirty());

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.text-notebook"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    assert_eq!(all(cx), CELLS);

    // What an extension notes in cells is a step, and the file gets it back.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.notebook-edits"));
    let steps = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).steps());
    let tag = |cx: &mut AsyncApp, tag: Value| {
        view.update(cx, |app, _| {
            let args = json!([{"0": tag, "2": tag}]);
            app.send(json!({"type":"command","id":"test.notebookMetadata","args":args}));
        });
    };
    let saved = |cx: &mut AsyncApp| {
        run(cx, "save");
    };
    let tags = || -> Vec<Value> {
        let book: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let cells = book["cells"].as_array().unwrap();
        cells
            .iter()
            .map(|cell| cell["metadata"]["tag"].clone())
            .collect()
    };
    run(cx, "notebook.focusTop");
    tag(cx, json!({"tag": 1}));
    wait_for!(|app: &Workbench, _: &App| book(app).steps() == [1, 0]);
    assert!(is_dirty(cx));
    saved(cx);
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    assert_eq!(tags(), [json!(1), Value::Null, json!(1)]);
    tag(cx, json!({"tag": 2}));
    wait_for!(|app: &Workbench, _: &App| book(app).steps() == [2, 0]);
    press(cx, "cmd-z");
    assert_eq!(steps(cx), [1, 1]);
    assert!(!is_dirty(cx), "The file has this");
    press(cx, "cmd-z");
    assert_eq!(steps(cx), [0, 2]);
    assert!(is_dirty(cx));
    saved(cx);
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    assert_eq!(tags(), [Value::Null, Value::Null, Value::Null]);

    // Each cell has its own steps.
    enter(cx, 0);
    press(cx, "x");
    enter(cx, 1);
    press(cx, "y");
    assert_eq!(all(cx), ["xa = 1", "yb = 2", CELLS[2]]);
    press(cx, "cmd-z");
    press(cx, "cmd-z");
    assert_eq!(all(cx), ["xa = 1", CELLS[1], CELLS[2]]);
    enter(cx, 0);
    press(cx, "cmd-z");
    assert_eq!(all(cx), CELLS);
    assert!(!is_dirty(cx));

    // One list for all of them.
    set(cx, "notebook.undoRedoPerCell", json!(false));
    press(cx, "x");
    enter(cx, 1);
    press(cx, "y");
    run(cx, "notebook.cell.insertCodeCellBelow");
    draw(cx, "");
    press(cx, "z");
    let full = ["xa = 1", "yb = 2", "z", CELLS[2]];
    assert_eq!(all(cx), full);
    enter(cx, 0);
    let steps: [&[&str]; 4] = [
        &["xa = 1", "yb = 2", "", CELLS[2]],
        &["xa = 1", "yb = 2", CELLS[2]],
        &["xa = 1", CELLS[1], CELLS[2]],
        &CELLS,
    ];
    for step in steps {
        press(cx, "cmd-z");
        wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == step);
    }
    assert!(!is_dirty(cx));
    let redo = if cfg!(target_os = "macos") {
        "cmd-shift-z"
    } else {
        "ctrl-y"
    };
    for step in [steps[2], steps[1], steps[0], &full] {
        press(cx, redo);
        wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == step);
    }

    // The list shows where something changed.
    run(cx, "notebook.focusBottom");
    for (step, place) in steps.into_iter().zip([Some(2), None, Some(1), Some(0)]) {
        press(cx, "cmd-z");
        wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == step);
        draw(cx, "");
        assert!(place.is_none_or(|place| focus(cx) == place));
    }

    // Also in a cell that shows formatted text.
    run(cx, "notebook.focusBottom");
    run(cx, "notebook.cell.edit");
    press(cx, "end");
    press(cx, "m");
    run(cx, "notebook.cell.quitEdit");
    run(cx, "notebook.focusTop");
    assert_eq!(all(cx)[2], "# Titlem");
    press(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == CELLS);
    draw(cx, "notebook-undo-markdown");
    assert_eq!(focus(cx), 2);
    // Typing ends what could be done again.
    enter(cx, 0);
    press(cx, "q");
    press(cx, "cmd-shift-z");
    assert_eq!(all(cx), ["qa = 1", CELLS[1], CELLS[2]]);
    println!(
        "Verified undo in notebooks: steps for each cell, one list for all of them, from a text and from the list of cells, in formatted text, and metadata from extensions."
    );
}
