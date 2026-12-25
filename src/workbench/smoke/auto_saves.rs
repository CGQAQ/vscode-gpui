//! Auto Save for notebooks and for the editors of extensions. What it leaves
//! alone while somebody is typing.
use super::*;
use gpui::AsyncApp;

fn book(sources: [&str; 2]) -> String {
    let cell = |(id, source): (usize, &str)| {
        json!({"cell_type": "code", "id": format!("c{id}"), "metadata": {}, "execution_count": null,
            "outputs": [], "source": source.split_inclusive('\n').collect::<Vec<_>>()})
    };
    let cells: Vec<_> = sources.into_iter().enumerate().map(cell).collect();
    let book = json!({"cells": cells, "metadata": {"language_info": {"name": "python"}},
        "nbformat": 4, "nbformat_minor": 5});
    serde_json::to_string_pretty(&book).unwrap() + "\n"
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("auto-saves");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    fs::write(base.join("cells.ipynb"), book(["x = 1", "y = 2  "])).unwrap();
    fs::write(base.join("plain.txt"), "text\n").unwrap();
    fs::write(base.join("words.board"), "one  \ntwo").unwrap();
    fs::write(base.join("place.navdoc"), "one    \ntwo  \n").unwrap();
    fs::write(base.join("first.paint"), [1, 2]).unwrap();
    let settings = json!({"files.trimTrailingWhitespace": true, "files.autoSaveDelay": 300});
    fs::write(base.join(".vscode/settings.json"), settings.to_string()).unwrap();
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            fixtures.join("boards-fixture"),
            fixtures.join("custom-navigation-fixture"),
        ],
    }
}

/// The text of each cell in the file.
fn cells(path: &Path) -> Vec<String> {
    let book: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let source = |cell: &Value| {
        let lines = cell["source"].as_array().unwrap().iter();
        lines.map(|line| line.as_str().unwrap()).collect()
    };
    book["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(source)
        .collect()
}

fn front(app: &Workbench) -> Option<&Tab> {
    app.tabs.get(app.active)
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
    let base = workspace::canonicalize(root.with_file_name("auto-saves")).unwrap();
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
        draw(cx, "");
    };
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
    let ask = |cx: &mut AsyncApp, id: &str, args: Value| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type": "command", "id": id, "args": args}));
        });
    };
    let type_in = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                editor.update(cx, |state, cx| state.set_value(text, w, cx));
                app.changed(app.active, w, cx);
            })
            .unwrap();
    };
    let clean = |app: &Workbench, _: &App| front(app).is_some_and(|tab| !tab.dirty());
    let dirty = |app: &Workbench, _: &App| front(app).is_some_and(Tab::dirty);
    let is_custom = |app: &Workbench, _: &App| matches!(front(app), Some(Tab::Custom(_)));
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("test.boards"));
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.custom-navigation"));

    // A notebook. The line with the cursor stays as it is.
    let path = base.join("cells.ipynb");
    open(cx, "cells.ipynb");
    wait_for!(|app: &Workbench, _: &App| matches!(front(app), Some(Tab::Notebook(_))));
    run(cx, "notebook.focusTop");
    press(cx, "enter");
    press(cx, "cmd-end");
    press(cx, "3");
    press(cx, "space");
    wait_for!(dirty);
    cx.background_executor()
        .timer(Duration::from_millis(900))
        .await;
    view.read_with(cx, |app, cx| assert!(dirty(app, cx)));
    assert_eq!(cells(&path), ["x = 1", "y = 2  "]);
    set(cx, "files.autoSave", json!("afterDelay"));
    wait_for!(clean);
    assert_eq!(cells(&path), ["x = 13 ", "y = 2"]);
    draw(cx, "auto-saves-notebook");
    press(cx, "4");
    wait_for!(|_: &Workbench, _: &App| cells(&path)[0] == "x = 13 4");
    wait_for!(clean);

    // When the user goes somewhere else. Other cells don't count.
    set(cx, "files.autoSave", json!("onFocusChange"));
    // The new setting first saves what is unsaved.
    cx.background_executor()
        .timer(Duration::from_millis(100))
        .await;
    press(cx, "space");
    press(cx, "escape");
    press(cx, "down");
    cx.background_executor()
        .timer(Duration::from_millis(900))
        .await;
    view.read_with(cx, |app, cx| assert!(dirty(app, cx)));
    assert_eq!(cells(&path)[0], "x = 13 4");
    open(cx, "plain.txt");
    wait_for!(|app: &Workbench, _: &App| !app.tabs.iter().any(Tab::dirty));
    assert_eq!(cells(&path), ["x = 13 4", "y = 2"]);

    // A text that was unsaved before Auto Save was on.
    let plain = base.join("plain.txt");
    set(cx, "files.autoSave", json!("off"));
    type_in(cx, "more\n");
    wait_for!(dirty);
    for (mode, text) in [("afterDelay", "less\n"), ("onFocusChange", "end\n")] {
        let before = fs::read_to_string(&plain).unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(500))
            .await;
        assert_eq!(fs::read_to_string(&plain).unwrap(), before);
        set(cx, "files.autoSave", json!(mode));
        wait_for!(|_: &Workbench, _: &App| fs::read_to_string(&plain).unwrap() != before);
        wait_for!(clean);
        set(cx, "files.autoSave", json!("off"));
        type_in(cx, text);
        wait_for!(dirty);
    }
    assert_eq!(fs::read_to_string(&plain).unwrap(), "less\n");
    set(cx, "files.autoSave", json!("afterDelay"));
    wait_for!(clean);
    // Another setting does not stop the delay.
    type_in(cx, "again\n");
    set(cx, "editor.tabSize", json!(3));
    wait_for!(|_: &Workbench, _: &App| fs::read_to_string(&plain).unwrap() == "again\n");
    wait_for!(clean);
    set(cx, "files.autoSave", json!("onFocusChange"));
    wait_for!(clean);

    // A document that belongs to an extension.
    let paint = base.join("first.paint");
    open(cx, "first.paint");
    wait_for!(is_custom);
    draw(cx, "auto-saves-picture");
    wait_for!(|app: &Workbench, _: &App| app
        .status
        .iter()
        .any(|item| item.entry.text.contains("2 squares")));
    ask(cx, "boards.add", json!([]));
    wait_for!(dirty);
    assert_eq!(fs::read(&paint).unwrap(), [1, 2]);
    open(cx, "plain.txt");
    wait_for!(|_: &Workbench, _: &App| fs::read(&paint).unwrap() == [1, 2, 3]);
    set(cx, "files.autoSave", json!("afterDelay"));
    open(cx, "first.paint");
    ask(cx, "boards.add", json!([]));
    wait_for!(|_: &Workbench, _: &App| fs::read(&paint).unwrap() == [1, 2, 3, 4]);
    wait_for!(clean);

    // A text on the page of an extension that doesn't tell where the user is.
    let words = base.join("words.board");
    open(cx, "words.board");
    wait_for!(is_custom);
    wait_for!(|app: &Workbench, _: &App| app
        .status
        .iter()
        .any(|item| item.entry.text.contains("one")));
    ask(cx, "boards.add", json!([]));
    wait_for!(|_: &Workbench, _: &App| fs::read_to_string(&words).unwrap() == "one  \ntwo+");
    wait_for!(clean);
    run(cx, "save");
    wait_for!(|_: &Workbench, _: &App| fs::read_to_string(&words).unwrap() == "one\ntwo+");
    draw(cx, "auto-saves-page");

    // One that does.
    let place = base.join("place.navdoc");
    open(cx, "place.navdoc");
    wait_for!(|app: &Workbench, _: &App| match front(app) {
        Some(Tab::Custom(page)) => page
            .navigation
            .as_ref()
            .is_some_and(|n| n.selection.is_some()),
        _ => false,
    });
    set(cx, "files.autoSave", json!("off"));
    type_in(cx, "one    \ntwo  \nthree");
    // Every change of the text takes the place back until it is told again.
    wait_for!(|app: &Workbench, _: &App| match front(app) {
        Some(Tab::Custom(page)) => page
            .navigation
            .as_ref()
            .is_some_and(|n| n.selection.is_none()),
        _ => false,
    });
    ask(cx, "test.navigation.select", json!([place, [0, 5, 0, 5]]));
    wait_for!(|app: &Workbench, _: &App| match front(app) {
        Some(Tab::Custom(page)) => {
            let selection = page.navigation.as_ref().and_then(|n| n.selection);
            selection.is_some_and(|(_, at)| at.character == 5)
        }
        _ => false,
    });
    set(cx, "files.autoSave", json!("afterDelay"));
    wait_for!(|_: &Workbench, _: &App| {
        fs::read_to_string(&place).unwrap() == "one  \ntwo\nthree"
    });
    wait_for!(clean);

    println!(
        "Verified Auto Save for notebooks and the editors of extensions, after a delay and when the user goes elsewhere."
    );
}
