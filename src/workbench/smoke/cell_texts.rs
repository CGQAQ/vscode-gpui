//! Language features in the cells of a notebook: what the page shows without
//! a click, what works at the cursor, and what goes from one cell to another.
use super::*;
use gpui::AsyncApp;

const CELLS: [(&str, &str); 5] = [
    ("notes", "let one\nuse one\nbad  word\nsee memo:/two.notes"),
    ("markdown", "# Plan"),
    ("notes", "use one\nlet two"),
    ("html", "<p>one</p>"),
    (
        "typescript",
        "const total: number = ;\nconst list = [total, (1)];\n",
    ),
];
const TWO: &str = "memo:/two.notes";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("pages");
    fs::create_dir_all(&base).unwrap();
    let cells = CELLS.map(|(language, text)| json!({"language": language, "text": text}));
    fs::write(
        base.join("plan.gpnb"),
        json!({"cells": cells.as_slice()}).to_string(),
    )
    .unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/texts-fixture"),
        ],
    }
}

/// The text of a cell, counted from one like in its name.
fn cell(app: &Workbench, number: usize) -> &Document {
    let mut books = app.tabs.iter().filter_map(|tab| match tab {
        Tab::Notebook(book) => Some(book),
        _ => None,
    });
    let book = books.next().unwrap();
    book.texts().nth(number - 1).unwrap()
}

fn text(app: &Workbench, number: usize) -> &str {
    &cell(app, number).text
}

fn is_at(app: &Workbench, cx: &App, number: usize, at: (usize, usize)) -> bool {
    let doc = cell(app, number);
    let pos = doc.current_selection(cx).1;
    app.active_key() == doc.key() && (pos.line, pos.character) == at
}

fn hints(app: &Workbench, number: usize) -> usize {
    let hints = app
        .layers
        .shown_inlays
        .get(&cell(app, number).editor.entity_id());
    hints.map_or(0, Vec::len)
}

fn problems(app: &Workbench, number: usize) -> usize {
    let key = cell(app, number).key();
    let own = |problem: &&host::Problem| Some(problem.path.as_path()) == key;
    app.problems.iter().filter(own).count()
}

fn hover(app: &Workbench) -> String {
    hovers_probe::says(app).concat()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..200 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    let path = root.with_file_name("pages").join("plan.gpnb");
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let place = |cx: &mut AsyncApp, number: usize, line: usize, character: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let key = cell(app, number).key().unwrap().to_owned();
                let ix = app.key_index(&key).unwrap();
                app.activate(ix, w, cx);
                if let Tab::Notebook(book) = &mut app.tabs[ix] {
                    book.enter_key(&key);
                }
                app.tell_cell();
                app.focus_editor(w, cx);
                let at = Pos { line, character };
                app.set_selection(ix, at, at, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let answer = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.query
                    .update(cx, |field, cx| field.set_value(text, w, cx));
            })
            .unwrap();
        key(cx, "enter");
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.texts"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));

    // The page shows what languages know, before a click in any cell.
    wait_for!(|app: &Workbench, _: &App| problems(app, 1) == 1 && problems(app, 5) == 1);
    wait_for!(|app: &Workbench, _: &App| hints(app, 1) == 1 && hints(app, 3) == 1);
    wait_for!(|app: &Workbench, _: &App| {
        app.lenses.has_title("2 in vscode-notebook-cell")
            && app.lenses.has_title("1 in vscode-notebook-cell")
    });
    draw(cx, "cells-page");
    run(cx, "problems");
    draw(cx, "cells-problems");
    view.read_with(cx, |app, _| {
        let name = app.text_name(cell(app, 5).key().unwrap());
        assert_eq!(name, "plan.gpnb • Cell 5");
    });
    run(cx, "problems");

    // What works at the cursor of a cell.
    place(cx, 1, 1, 5);
    run(cx, "editor.action.showHover");
    wait_for!(|app: &Workbench, _: &App| hover(app).contains("**one** in vscode-notebook-cell"));
    draw(cx, "cells-hover");
    key(cx, "escape");
    place(cx, 1, 2, 1);
    run(cx, code_actions::FIX);
    wait_for!(|app: &Workbench, _: &App| {
        app.action_list.open.is_some() || text(app, 1).contains("\ngood  word\n")
    });
    draw(cx, "cells-fixes");
    if view.read_with(cx, |app, _| !text(app, 1).contains("\ngood  word\n")) {
        key(cx, "enter");
    }
    wait_for!(|app: &Workbench, _: &App| text(app, 1).contains("\ngood  word\n"));
    wait_for!(|app: &Workbench, _: &App| problems(app, 1) == 0);
    run(cx, "format");
    wait_for!(|app: &Workbench, _: &App| text(app, 1).contains("\ngood word\n"));

    // From one cell to another.
    place(cx, 3, 0, 5);
    run(cx, "definition");
    wait_for!(|app: &Workbench, cx: &App| is_at(app, cx, 1, (0, 4)));
    run(cx, "editor.action.referenceSearch.trigger");
    // The other places open below the line.
    let places = |app: &Workbench| app.peek.as_ref().map(|peek| peek.places.list.len());
    wait_for!(|app: &Workbench, _: &App| places(app) == Some(3));
    draw(cx, "cells-references");
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.peek.is_none());
    place(cx, 3, 0, 5);
    run(cx, "renameSymbol");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    answer(cx, "sum");
    wait_for!(|app: &Workbench, _: &App| {
        text(app, 1).starts_with("let sum\nuse sum\n") && text(app, 3) == "use sum\nlet two"
    });
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_key(), cell(app, 3).key())
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.lenses.has_title("2 in vscode-notebook-cell")
            && app.lenses.has_title("1 in vscode-notebook-cell")
    });
    wait_for!(|app: &Workbench, _: &App| hints(app, 1) == 1 && hints(app, 3) == 1);
    draw(cx, "cells-renamed");
    // One step takes the name back everywhere, and then nothing is left to save.
    let changed = |app: &Workbench| app.tabs[app.notebook_index(&path).unwrap()].dirty();
    let named = |app: &Workbench, name: &str| {
        text(app, 1).starts_with(&format!("let {name}\nuse {name}\n"))
            && text(app, 3) == format!("use {name}\nlet two")
    };
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| named(app, "one") && changed(app));
    run(cx, "redo");
    wait_for!(|app: &Workbench, _: &App| named(app, "sum") && changed(app));

    // A name in tags that changes in both places while typing.
    place(cx, 4, 0, 2);
    let linked = |app: &Workbench, _: &App| app.linked_names(&cell(app, 4).editor).len() == 2;
    for _ in 0..50 {
        run(cx, linked_editing::START);
        let pause = Duration::from_millis(100);
        cx.background_executor().timer(pause).await;
        if view.read_with(cx, linked) {
            break;
        }
    }
    wait_for!(linked);
    key(cx, "r");
    wait_for!(|app: &Workbench, _: &App| text(app, 4) == "<pr>one</pr>");

    // The languages that belong to the editor.
    run(cx, "editor.action.marker.nextInFiles");
    wait_for!(|app: &Workbench, cx: &App| is_at(app, cx, 5, (0, 23)));
    draw(cx, "cells-typescript");
    place(cx, 5, 0, 8);
    run(cx, "editor.action.showHover");
    wait_for!(|app: &Workbench, _: &App| hover(app).contains("total: number"));
    key(cx, "escape");
    place(cx, 5, 2, 0);
    for name in ["l", "i", "s", "t", "."] {
        key(cx, name);
    }
    wait_for!(|app: &Workbench, _: &App| suggested(app).contains(&"concat"));
    draw(cx, "cells-suggestions");
    key(cx, "escape");

    // Commands for lines and cursors.
    place(cx, 5, 1, 0);
    key(cx, "cmd-/");
    wait_for!(|app: &Workbench, _: &App| text(app, 5).contains("\n// const list"));
    key(cx, "alt-up");
    wait_for!(|app: &Workbench, _: &App| text(app, 5).starts_with("// const list"));
    place(cx, 5, 1, 7);
    key(cx, "cmd-d");
    key(cx, "cmd-d");
    view.read_with(cx, |app, cx| {
        assert_eq!(cell(app, 5).editor.read(cx).selections().len(), 2);
    });
    key(cx, "cmd-z");

    // The save has all of it, and a link leads out of the notebook.
    run(cx, "save");
    let saved = |path: &Path| fs::read_to_string(path).unwrap_or_default();
    for _ in 0..100 {
        if saved(&path).contains("<pr>one</pr>") {
            break;
        }
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
    }
    let now: Value = serde_json::from_str(&saved(&path)).unwrap();
    assert_eq!(now["cells"][2]["text"], "use sum\nlet two");
    assert_eq!(now["cells"][3]["text"], "<pr>one</pr>");
    place(cx, 1, 3, 8);
    wait_for!(|app: &Workbench, cx: &App| app.link_at_cursor(cx));
    run(cx, "editor.action.openLink");
    wait_for!(|app: &Workbench, _: &App| app.active_key() == Some(Path::new(TWO)));
    println!(
        "Verified language features in the cells of a notebook: problems, hints, lenses, links, fixes, places and names across cells, linked names, suggestions and the save."
    );
}
