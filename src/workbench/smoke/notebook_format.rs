//! Formatting cells, what a save changes in them, comments and indentation.
//! Each is one step to undo.
use super::*;
use gpui::AsyncApp;

fn example() -> String {
    let cell = |kind: &str, id: &str, source: &str, metadata: Value| {
        let mut cell = json!({"cell_type": kind, "id": id, "metadata": metadata,
            "source": source.split_inclusive('\n').collect::<Vec<_>>()});
        if kind == "code" {
            cell["execution_count"] = Value::Null;
            cell["outputs"] = json!([]);
        }
        cell
    };
    let book = json!({
        "cells": [
            cell("code", "one", "x=1\nbad=2", json!({})),
            cell("markdown", "words", "a=b  ", json!({})),
            cell("code", "two", "if x:\n>y=2\n>z=3", json!({})),
            cell("code", "other", "w=4", json!({"vscode": {"languageId": "julia"}})),
        ],
        "metadata": {"language_info": {"name": "python"}},
        "nbformat": 4, "nbformat_minor": 5
    });
    serde_json::to_string_pretty(&book).unwrap() + "\n"
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-format");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("cells.ipynb"), example()).unwrap();
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let settings = json!({
        "files.trimTrailingWhitespace": true,
        "notebook.insertFinalNewline": true,
        "notebook.formatOnSave.enabled": true,
        "notebook.codeActionsOnSave": {"source.fixAll": "explicit"},
        "[julia]": {"editor.defaultFormatter": "code-gpui.cell-formatting-fixture"},
    });
    fs::write(base.join(".vscode/settings.json"), settings.to_string()).unwrap();
    let extension =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/cell-formatting-fixture");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

fn book(app: &Workbench) -> &notebook::Notebook {
    let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
        panic!("No notebook is in front");
    };
    book
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("notebook-format")).unwrap();
    let path = base.join("cells.ipynb");
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, key: &'static str| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    w.dispatch_keystroke(keystroke(key, cx), cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let state = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.notebook_state(w, cx).unwrap())
            .unwrap()
    };
    fn texts(app: &Workbench, cx: &App) -> Vec<String> {
        let texts = book(app).code().map(|(cell, _)| cell.read(cx).value());
        texts.map(|text| text.to_string()).collect()
    }
    let now = |cx: &mut AsyncApp| view.read_with(cx, texts);
    let choose = |cx: &mut AsyncApp, row: usize, title: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert_eq!(app.choices[row].title, title);
                app.choose(row, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let format = if cfg!(target_os = "linux") {
        "cmd-shift-i"
    } else {
        "shift-alt-f"
    };

    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&path, None, w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Notebook(_))
    ));
    draw(cx, "");
    let start = now(cx);
    assert_eq!(start[2], "if x:\n>y=2\n>z=3");

    // One cell: the keyboard and the cursor stay in its text.
    run(cx, "notebook.focusTop");
    press(cx, "down");
    press(cx, "down");
    press(cx, "enter");
    press(cx, "cmd-end");
    assert!(state(cx).text);
    press(cx, format);
    let formatted = "if x:\n    y = 2\n    z = 3";
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx)[2] == formatted);
    draw(cx, "notebook-format-cell");
    assert!(state(cx).text);
    assert_eq!(now(cx)[..2], start[..2]);
    let caret = view.read_with(cx, |app, cx| {
        let (editor, _) = book(app).code().nth(2).unwrap();
        editor.read(cx).selections()
    });
    assert_eq!(caret, [(formatted.len()..formatted.len(), false)]);
    press(cx, "cmd-z");
    assert_eq!(now(cx), start);

    // All cells.
    press(cx, "escape");
    assert!(state(cx).list);
    press(cx, format);
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx)[3] == "# second\nw=4");
    draw(cx, "notebook-format-all");
    let all = now(cx);
    assert_eq!(all[0], "x = 1\nbad = 2");
    assert_eq!(all[1], "a=b  ");
    assert_eq!(all[2], formatted);
    assert!(state(cx).list);
    press(cx, "cmd-z");
    assert_eq!(now(cx), start);

    // Comments, for all selected cells.
    run(cx, "notebook.focusTop");
    press(cx, "shift-down");
    press(cx, "cmd-/");
    assert_eq!(now(cx)[0], "# x=1\n# bad=2");
    assert_eq!(now(cx)[1], "<!-- a=b   -->");
    assert_eq!(now(cx)[2], start[2]);
    draw(cx, "notebook-format-comments");
    press(cx, "cmd-/");
    assert_eq!(now(cx)[0], start[0]);
    press(cx, "cmd-z");
    press(cx, "cmd-z");
    assert_eq!(now(cx), start);

    // The indentation of all cells, from the status bar.
    let indentation = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.cell_indentation());
    assert_eq!(indentation(cx).as_deref(), Some("Spaces: 4"));
    run(cx, "notebook.format");
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx)[3] == "# second\nw=4");
    // It is that of the text with the cursor, so all of the editor uses it.
    let used = |app: &Workbench, _: &App| {
        let texts = book(app).texts().map(|doc| doc.indent);
        texts
            .map(|indent| (indent.step(), indent.insert_spaces))
            .collect::<Vec<_>>()
    };
    assert_eq!(view.read_with(cx, used), [(4, true); 4]);
    run(cx, notebook::INDENTATION);
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "notebook-format-indentation");
    choose(cx, 3, "Convert Indentation to Tabs");
    wait_for!(|app: &Workbench, _: &App| {
        app.cell_indentation().as_deref() == Some("Tab Size: 4")
    });
    assert_eq!(now(cx)[2], "if x:\n\ty = 2\n\tz = 3");
    run(cx, "notebook.action.indentUsingSpaces");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    choose(cx, 1, "2");
    wait_for!(|app: &Workbench, _: &App| {
        app.cell_indentation().as_deref() == Some("Spaces: 2")
    });
    draw(cx, "notebook-format-tabs");
    assert_eq!(view.read_with(cx, used), [(2, true); 4]);

    // A save does what the settings ask for, in the order of VS Code.
    run(cx, "notebook.focusTop");
    press(cx, "enter");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let (editor, _) = book(app).code().next().unwrap();
            let editor = editor.clone();
            editor.update(cx, |state, cx| {
                state.set_selections(vec![(0..state.value().len(), false)], cx);
                state.replace("x=bad  \ny=1", w, cx);
            });
        })
        .unwrap();
    draw(cx, "");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !book(app).dirty);
    draw(cx, "notebook-format-saved");
    let saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let source = |index: usize| -> String {
        let lines = saved["cells"][index]["source"].as_array().unwrap();
        lines.iter().map(|line| line.as_str().unwrap()).collect()
    };
    assert_eq!(source(0), "x = good\ny = 1\n");
    assert_eq!(source(1), "a=b  ");
    assert_eq!(source(2), "if x:\n\ty = 2\n\tz = 3\n");
    assert_eq!(source(3), "# second\nw=4\n");
    assert!(state(cx).text);
    let caret = view.read_with(cx, |app, cx| {
        let (editor, _) = book(app).code().next().unwrap();
        editor.read(cx).selections()
    });
    assert_eq!(caret, [(14..14, false)]);
    assert_eq!(now(cx), (0..4).map(source).collect::<Vec<_>>());

    println!(
        "Verified formatting cells and notebooks, comments, indentation, what a save changes, and undo."
    );
}
