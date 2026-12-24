//! REPLs: a notebook with its last cell as the box, code that an extension runs
//! in it, commands that find it from elsewhere, and a screen reader.
use super::{pairs_probe::shown, *};
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("repl");
    fs::create_dir_all(&base).unwrap();
    let sums = json!({"cells": [
        {"kind": "code", "language": "javascript", "text": "1"},
        {"kind": "code", "language": "javascript", "text": "2"},
    ]});
    fs::write(base.join("sums.gpnb"), sums.to_string()).unwrap();
    fs::write(base.join("notes.txt"), "Elsewhere\n").unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/repl-fixture"),
        ],
    }
}

fn front(app: &Workbench) -> Option<&notebook::Notebook> {
    match app.tabs.get(app.active) {
        Some(Tab::Notebook(book)) => Some(book),
        _ => None,
    }
}

fn book(app: &Workbench) -> &notebook::Notebook {
    front(app).expect("No notebook is in front")
}

fn is_ready(app: &Workbench) -> bool {
    front(app).is_some_and(|book| book.is_repl())
}

/// The cells without what they have printed.
fn cells(app: &Workbench) -> Vec<String> {
    let cells = book(app).sketch().into_iter();
    cells
        .map(|cell| cell.split(" =").next().unwrap().to_owned())
        .collect()
}

/// What the cells have printed.
fn printed(app: &Workbench) -> Vec<String> {
    let book = book(app);
    let cells = 0..book.sketch().len();
    cells.map(|ix| book.parts_of(ix, app).concat()).collect()
}

fn written(app: &Workbench, cx: &App) -> String {
    let texts: Vec<_> = book(app).texts().collect();
    shown(texts.last().unwrap().editor.read(cx))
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
            app.send(json!({"type":"command","id":"test.repl","args":args}));
        });
    };
    let state = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.notebook_state(w, cx).unwrap())
            .unwrap()
    };
    let sketch = |cx: &mut AsyncApp| view.read_with(cx, |app, _| cells(app));
    let text = |cx: &mut AsyncApp| view.read_with(cx, written);
    let listed = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let ids = [
                "repl.execute",
                "repl.input.focus",
                "repl.focusLastItemExecuted",
            ];
            ids.map(|id| !app.hides_cell_command(id))
        })
    };
    let base = workspace::canonicalize(root.with_file_name("repl")).unwrap();
    let notes = base.join("notes.txt");
    let go_away = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&notes, None, w, cx))
            .unwrap();
        draw(cx, "");
    };

    // The box has the keyboard. It is the only cell of the notebook, and none
    // of the list.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.repl-fixture"));
    assert_eq!(listed(cx), [false; 3]);
    ask(cx, json!(["open", "Sum REPL"]));
    // The box is for the language of the kernel, which comes a little later.
    wait_for!(|app: &Workbench, _: &App| {
        is_ready(app) && app.output.iter().any(|line| line.contains("appendIndex"))
    });
    draw(cx, "repl-empty");
    let now = state(cx);
    assert!(now.asks && now.repl && !now.list && !now.text);
    assert_eq!(text(cx), "|");
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].title(), "Sum REPL");
        assert!(book(app).sketch().is_empty());
    });

    press(cx, &["1", "+", "2", "enter"]);
    wait_for!(|app: &Workbench, _: &App| printed(app) == ["text: sum 3"]);
    assert_eq!(text(cx), "|");
    press(cx, &["4", "cmd-enter"]);
    wait_for!(|app: &Workbench, _: &App| printed(app).last().unwrap() == "text: sum 4");
    press(cx, &["5", "up", "up"]);
    assert_eq!(text(cx), "|4");
    press(cx, &["down", "down"]);
    assert_eq!(text(cx), "|5");
    view.read_with(cx, |app, _| assert!(!app.tabs[app.active].dirty()));
    assert_eq!(listed(cx), [false, true, true]);

    // Code of the extension goes above the box, which keeps its text.
    ask(cx, json!(["append", "10+5"]));
    wait_for!(
        |app: &Workbench, _: &App| printed(app).len() == 3 && printed(app)[2] == "text: sum 15"
    );
    assert_eq!(sketch(cx), ["  code 1+2", "> code 4", "  code -in 10+5"]);
    assert_eq!(text(cx), "|5");
    run(cx, notices::CLEAR_ALL);
    draw(cx, "repl-cells");

    // From another file, the keys find the REPL.
    go_away(cx);
    view.read_with(cx, |app, _| assert!(front(app).is_none()));
    press(cx, &["alt-end", "alt-end"]);
    view.read_with(cx, |app, _| assert!(is_ready(app)));
    assert!(state(cx).list);
    assert_eq!(sketch(cx)[2], "> code -in 10+5");
    press(cx, &["alt-home", "alt-home"]);
    assert!(state(cx).asks);
    go_away(cx);
    press(cx, &["alt-home", "alt-home", "6"]);
    assert_eq!(text(cx), "6|5");
    press(cx, &["backspace"]);

    // With a screen reader, the output is read, and the keyboard goes to the
    // box, to the cell, or nowhere.
    let said = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.said());
    set(cx, "editor.accessibilitySupport", json!("on"));
    run(cx, "repl.focusLastItemExecuted");
    assert!(state(cx).list);
    said(cx);
    ask(cx, json!(["append", "20"]));
    wait_for!(
        |app: &Workbench, _: &App| printed(app).len() == 4 && printed(app)[3] == "text: sum 20"
    );
    assert!(state(cx).asks);
    let texts = said(cx);
    assert!(texts.iter().any(|text| text == "sum 20"), "{texts:?}");
    let follows = "accessibility.replEditor.autoFocusReplExecution";
    set(cx, follows, json!("lastExecution"));
    set(
        cx,
        "accessibility.replEditor.readLastExecutionOutput",
        json!(false),
    );
    ask(cx, json!(["append", "21"]));
    wait_for!(
        |app: &Workbench, _: &App| printed(app).len() == 5 && printed(app)[4] == "text: sum 21"
    );
    assert!(state(cx).list);
    assert_eq!(sketch(cx)[4], "> code -in 21");
    let texts = said(cx);
    assert!(!texts.iter().any(|text| text == "sum 21"), "{texts:?}");
    set(cx, follows, json!("none"));
    press(cx, &["up"]);
    ask(cx, json!(["append", "22"]));
    wait_for!(
        |app: &Workbench, _: &App| printed(app).len() == 6 && printed(app)[5] == "text: sum 22"
    );
    assert_eq!(sketch(cx)[3], "> code -in 20");

    // The output of the last cell can be read as a text, and there is help.
    run(cx, notices::CLEAR_ALL);
    run(cx, "repl.input.focus");
    let read = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let shown = app.accessible_view().unwrap();
            (shown.title, shown.editor.read(cx).text().to_string())
        })
    };
    run(cx, "editor.action.accessibleView");
    let (_, output) = read(cx);
    assert!(output.contains("sum 22"), "{output}");
    press(cx, &["escape"]);
    press(cx, &["alt-f1"]);
    let (title, help) = read(cx);
    assert_eq!(title, "REPL Help");
    assert!(
        help.starts_with("# The REPL") && !help.contains(['{', '}']),
        "{help}"
    );
    draw(cx, "repl-help");
    press(cx, &["escape"]);
    assert!(state(cx).asks);
    set(cx, "editor.accessibilitySupport", json!("off"));

    // The next extension host has the REPL of the last one.
    run(cx, "interactive.input.clear");
    press(cx, &["1", "2", "3"]);
    let backup = view.read_with(cx, |app, _| {
        app.tabs[app.active].notebook_path().unwrap().to_owned()
    });
    wait_for!(|_: &Workbench, _: &App| {
        let kept = fs::read_to_string(&backup).unwrap_or_default();
        kept.contains("\"123\"")
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.start_host(w, cx));
            assert!(!is_ready(app) && app.awaits_notebooks());
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| is_ready(app));
    assert_eq!(text(cx).replace('|', ""), "123");
    assert_eq!(sketch(cx).len(), 6);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.repl-fixture"));
    press(cx, &["cmd-enter"]);
    wait_for!(|app: &Workbench, _: &App| printed(app).last().unwrap() == "text: sum 123");

    // It closes without a question, and nothing is recent then.
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| !app.tabs.iter().any(Tab::has_box));
    assert_eq!(listed(cx), [false; 3]);

    // A REPL of a file is saved with the text of the box.
    let path = base.join("sums.gpnb");
    ask(cx, json!(["open", true, null, path]));
    wait_for!(|app: &Workbench, _: &App| is_ready(app));
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].title(), "REPL - sums.gpnb");
        assert!(!app.tabs[app.active].dirty());
    });
    assert_eq!(
        (sketch(cx), text(cx)),
        (vec!["> code 1".into()], "|2".into())
    );
    press(cx, &["3", "+"]);
    view.read_with(cx, |app, _| assert!(app.tabs[app.active].dirty()));
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["cells"][1]["text"], "3+2");
    draw(cx, "repl-file");
    println!(
        "Verified REPLs: the last cell as the box, code of an extension, keys from other files, a screen reader, a restart and a file."
    );
}
