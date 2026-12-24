//! Undo in the cells of a notebook that was closed in between.
use super::*;
use gpui::AsyncApp;

const FIRST: &str = "one";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("closed-cells");
    fs::create_dir_all(&base).unwrap();
    let cells = [FIRST, "two", "three"].map(|text| json!({"language": "notes", "text": text}));
    let book = json!({"cells": cells.as_slice()}).to_string();
    fs::write(base.join("plan.gpnb"), book).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("examples/notebook-extension")],
    }
}

fn texts(app: &Workbench) -> Vec<String> {
    let book = app.tabs.iter().find_map(|tab| match tab {
        Tab::Notebook(book) => Some(book),
        _ => None,
    });
    let texts = book.into_iter().flat_map(|book| book.texts());
    texts.map(|doc| doc.text.to_string()).collect()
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
    let path = root.with_file_name("closed-cells").join("plan.gpnb");
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // Put the keyboard at the start of a cell.
    let place = |cx: &mut AsyncApp, number: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.active;
                let Tab::Notebook(book) = &mut app.tabs[ix] else {
                    panic!("no notebook in front");
                };
                let key = book.texts().nth(number).unwrap().key().unwrap().to_owned();
                book.enter_key(&key);
                app.tell_cell();
                app.focus_editor(w, cx);
                let at = Pos {
                    line: 0,
                    character: 0,
                };
                app.set_selection(ix, at, at, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    macro_rules! open {
        ($texts:expr) => {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
                .unwrap();
            wait_for!(|app: &Workbench, _: &App| {
                app.notebook_index(&path) == Some(app.active) && texts(app) == $texts
            });
        };
    }
    macro_rules! close {
        () => {
            run(cx, "close");
            wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path).is_none());
        };
    }
    open!([FIRST, "two", "three"]);
    for (number, name) in [(0, "a"), (1, "b")] {
        place(cx, number);
        key(cx, name);
    }
    wait_for!(|app: &Workbench, _: &App| texts(app) == ["aone", "btwo", "three"]);
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    close!();

    // Every cell has its own steps, and they go both ways.
    open!(["aone", "btwo", "three"]);
    place(cx, 1);
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| texts(app) == ["aone", "two", "three"]);
    place(cx, 0);
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| texts(app) == [FIRST, "two", "three"]);
    view.read_with(cx, |app, _| assert!(app.tabs[app.active].dirty()));
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    close!();
    open!([FIRST, "two", "three"]);
    place(cx, 0);
    key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-shift-z"
        } else {
            "cmd-y"
        },
    );
    wait_for!(|app: &Workbench, _: &App| texts(app) == ["aone", "two", "three"]);
    draw(cx, "closed-cells");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    close!();

    // Another program changes the first cell. The second one is the same.
    let text = fs::read_to_string(&path).unwrap();
    let mut book: Value = serde_json::from_str(&text).unwrap();
    book["cells"][0]["text"] = json!("other");
    fs::write(&path, book.to_string()).unwrap();
    open!(["other", "two", "three"]);
    place(cx, 0);
    key(cx, "cmd-z");
    view.read_with(cx, |app, _| {
        assert_eq!(texts(app), ["other", "two", "three"]);
        assert!(!app.tabs[app.active].dirty());
    });

    // The setting says no.
    place(cx, 2);
    key(cx, "c");
    wait_for!(|app: &Workbench, _: &App| texts(app)[2] == "cthree");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    view.update(cx, |app, cx| {
        app.write_preference(false, "files.restoreUndoStack", json!(false), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    close!();
    open!(["other", "two", "cthree"]);
    place(cx, 2);
    key(cx, "cmd-z");
    view.read_with(cx, |app, _| {
        assert_eq!(texts(app), ["other", "two", "cthree"])
    });
    println!(
        "Verified undo and redo in the cells of a notebook that was closed, after another program changed a cell, and without the setting."
    );
}
