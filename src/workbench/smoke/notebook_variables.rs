//! The variables of a notebook in Run and Debug, with keys, long lists and
//! copies, those of a REPL, and values at the ends of the lines of cells.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-variables");
    fs::create_dir_all(&base).unwrap();
    let code = |text| json!({"kind": "code", "language": "javascript", "text": text});
    let book = json!({"cells": [
        code("count = 3\nfruit = [\"apple\", {\"name\": \"pear\", \"price\": 2}]\n\n// count"),
        code("count = 4\nfruit"),
    ]});
    fs::write(base.join("names.gpnb"), book.to_string()).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/variables-fixture"),
        ],
    }
}

fn book(app: &Workbench) -> Option<&notebook::Notebook> {
    match app.tabs.get(app.active) {
        Some(Tab::Notebook(book)) => Some(book),
        _ => None,
    }
}

/// The values at the ends of the lines of a cell.
fn values(app: &Workbench, cell: usize) -> Vec<(u32, String)> {
    let texts: Vec<_> = book(app).unwrap().texts().collect();
    let id = texts[cell].editor.entity_id();
    let hints = app.layers.shown_inlays.get(&id).into_iter().flatten();
    let shown = hints.map(|hint| match &hint.label {
        lsp_types::InlayHintLabel::String(label) => (hint.position.line, label.clone()),
        _ => panic!("Values are plain text"),
    });
    shown.collect()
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
            for _ in 0..100 {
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
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
            draw(cx, "");
        }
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
    };
    let ask = |cx: &mut AsyncApp, args: Value| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"test.names","args":args}));
        });
    };
    let sketch = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.variables.sketch());
    let is_hidden = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.hides_cell_command("workbench.notebook.variables.focus")
        })
    };
    let path = workspace::canonicalize(root.with_file_name("notebook-variables"))
        .unwrap()
        .join("names.gpnb");

    // Without the setting there is no view.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.variables-fixture"));
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"notebook","op":"open","path":path}));
    });
    wait_for!(|app: &Workbench, _: &App| book(app).is_some());
    run(cx, "notebook.focusTop");
    press(cx, &["cmd-enter"]);
    for _ in 0..200 {
        let state = view
            .downgrade()
            .update_in(cx, |app, w, cx| app.notebook_state(w, cx).unwrap());
        if state.unwrap().success == Some(true) {
            break;
        }
        draw(cx, "");
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    run(cx, "debug.view");
    assert!(is_hidden(cx) && sketch(cx).is_empty());

    // With it, the view comes for this notebook, and its keys open the rows.
    set(cx, "notebook.variablesView", json!(true));
    wait_for!(|app: &Workbench, _: &App| app.variables.sketch().len() == 2);
    assert_eq!(sketch(cx), [" count 3", " + fruit 2 items"]);
    assert!(!is_hidden(cx));
    run(cx, "notebook.openVariablesView");
    press(cx, &["down", "right"]);
    wait_for!(|app: &Workbench, _: &App| app.variables.sketch().len() == 4);
    press(cx, &["right", "down", "enter"]);
    wait_for!(|app: &Workbench, _: &App| app.variables.sketch().len() == 6);
    let tree = [
        " count 3",
        " - fruit 2 items",
        "   [0] \"apple\"",
        ">  - [1] {\"name\":\"pear\",\"price\":2}",
        "     name \"pear\"",
        "     price 2",
    ];
    assert_eq!(sketch(cx), tree);
    draw(cx, "variables-open");

    // Another cell runs, and what is open stays open.
    run(cx, "notebook.focusBottom");
    press(cx, &["cmd-enter"]);
    wait_for!(|app: &Workbench, _: &App| app.variables.sketch()[0] == " count 4");
    assert_eq!(sketch(cx)[1..], tree[1..]);
    run(cx, "workbench.notebook.variables.focus");
    press(cx, &["left", "left"]);
    wait_for!(|app: &Workbench, _: &App| app.variables.sketch().len() == 4);
    press(cx, &["left"]);
    assert_eq!(sketch(cx)[1], ">- fruit 2 items");
    press(cx, &["left"]);
    wait_for!(|app: &Workbench, _: &App| app.variables.sketch().len() == 2);

    // The menu copies a value, and has what extensions add for it.
    for id in [notebook::COPY_VALUE, "test.showRows"] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(!app.variables.menu(1).is_empty());
                w.dispatch_action(Box::new(app.variables.act(1, id)), cx);
            })
            .unwrap();
        draw(cx, "");
    }
    view.read_with(cx, |app, cx| {
        assert_eq!(app.clipboard_text(cx).as_deref(), Some("2 items"));
    });
    wait_for!(|app: &Workbench, _: &App| {
        let mut lines = app.output.iter();
        lines.any(|line| line.contains("\"expression\":\"fruit\""))
    });
    run(cx, notices::CLEAR_ALL);
    run(cx, "workbench.notebook.variables.focus");

    // Long lists come in parts, and the list scrolls to the chosen row.
    ask(cx, json!(["set", "numbers", 0, 250]));
    wait_for!(|app: &Workbench, _: &App| app.variables.sketch().len() == 3);
    press(cx, &["end", "right"]);
    wait_for!(|app: &Workbench, _: &App| app.variables.sketch().len() == 6);
    press(cx, &["end", "right"]);
    wait_for!(|app: &Workbench, _: &App| app.variables.sketch().len() == 56);
    press(cx, &["end"]);
    assert_eq!(sketch(cx)[55], ">    [249] 249");
    draw(cx, "variables-long");

    // Values stand at the ends of lines after a cell has run.
    set(cx, "notebook.inlineValues", json!("on"));
    run(cx, "notebook.focusTop");
    let shown = [
        (0, "count = 3".to_owned()),
        (1, "fruit = 2 items".to_owned()),
    ];
    // The extension host reads the settings on its own.
    for _ in 0..20 {
        press(cx, &["cmd-enter"]);
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        draw(cx, "");
        if view.read_with(cx, |app, _| values(app, 0).len() == 2) {
            break;
        }
    }
    wait_for!(|app: &Workbench, _: &App| values(app, 0).len() == 2);
    view.read_with(cx, |app, _| {
        assert_eq!(values(app, 0), shown);
        assert!(values(app, 1).is_empty());
    });
    draw(cx, "variables-values");
    press(cx, &["enter", "x"]);
    wait_for!(|app: &Workbench, _: &App| values(app, 0).is_empty());
    press(cx, &["backspace", "cmd-enter"]);
    wait_for!(|app: &Workbench, _: &App| values(app, 0).len() == 2);
    run(cx, "notebook.clearAllInlineValues");
    wait_for!(|app: &Workbench, _: &App| values(app, 0).is_empty());

    // A REPL has them without the setting, under its own name.
    set(cx, "notebook.variablesView", json!(false));
    ask(cx, json!(["repl", "Names"]));
    wait_for!(|app: &Workbench, _: &App| book(app).is_some_and(|book| book.is_repl()));
    press(cx, &["z", "space", "=", "space", "1", "enter"]);
    wait_for!(|app: &Workbench, _: &App| {
        app.variables.is_repl
            && app
                .variables
                .sketch()
                .last()
                .is_some_and(|row| row == " z 1")
    });
    draw(cx, "variables-repl");
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| !app.variables.is_repl);
    println!(
        "Verified variables of notebooks: a view that opens rows with keys, long lists in parts, a menu, values at the ends of lines and a REPL."
    );
}
