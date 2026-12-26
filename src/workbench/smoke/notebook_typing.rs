//! An extension that reads keys, as Vim emulation does, in the cells of a
//! notebook: its modes, cursors and line numbers, and commands of the editor.
use super::*;
use document::{CursorStyle, LineNumbers};
use gpui::AsyncApp;

const CELLS: [&str; 3] = ["one two\nthree\nfour", "a = 1\nb = 2", "last"];

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-typing");
    fs::create_dir_all(&base).unwrap();
    let cells = CELLS.map(|text| json!({ "language": "python", "text": text }));
    let book = json!({ "cells": cells }).to_string();
    fs::write(base.join("modes.gpnb"), book).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/typing-fixture"),
        ],
    }
}

fn book(app: &Workbench, group: usize) -> &notebook::Notebook {
    let ix = app.groups.selected(group).unwrap();
    app.tabs[ix].book().unwrap()
}

fn editor(app: &Workbench, group: usize, index: usize) -> Entity<EditorState> {
    book(app, group).code().nth(index).unwrap().0.clone()
}

/// The text of a cell with its cursor as "|", or a selection in "<" and ">".
fn shown(app: &Workbench, group: usize, index: usize, cx: &App) -> String {
    let editor = editor(app, group, index);
    let state = editor.read(cx);
    let mut text = state.value().to_string();
    let range = state.selections()[0].0.clone();
    if range.is_empty() {
        text.insert(range.start, '|');
    } else {
        text.insert(range.end, '>');
        text.insert(range.start, '<');
    }
    text
}

/// What the text with the cursor looks like, if there is one.
fn look(app: &Workbench) -> Option<(LineNumbers, CursorStyle)> {
    let doc = app.tabs[app.active].text()?;
    Some((doc.line_numbers, doc.cursor_style))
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
    let base = workspace::canonicalize(root.with_file_name("notebook-typing")).unwrap();
    let path = base.join("modes.gpnb");
    let settle = |cx: &mut AsyncApp| (0..3).for_each(|_| draw(cx, ""));
    let press = |cx: &mut AsyncApp, names: &[&'static str]| {
        for name in names {
            key(cx, name);
            settle(cx);
        }
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.native_command(id, &Value::Null, w, cx);
            })
            .unwrap();
        settle(cx);
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        settle(cx);
    };
    // Put the cursor at a place in the text of a cell.
    let enter = |cx: &mut AsyncApp, group: usize, index: usize, range: std::ops::Range<usize>| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = editor(app, group, index);
                let editor = app.go_into_cell(&editor, w, cx).unwrap();
                editor.update(cx, |state, cx| {
                    state.set_selections(vec![(range, false)], cx);
                });
            })
            .unwrap();
        settle(cx);
    };
    macro_rules! expect {
        ($group:expr, $index:expr, $text:expr) => {{
            let text: &str = $text;
            for _ in 0..100 {
                if view.read_with(cx, |app, cx| shown(app, $group, $index, cx) == text) {
                    break;
                }
                settle(cx);
                let wait = Duration::from_millis(40);
                cx.background_executor().timer(wait).await;
            }
            let now = view.read_with(cx, |app, cx| shown(app, $group, $index, cx));
            assert_eq!(now, text);
        }};
    }
    // What a command of the extension says, as two lists inside each other.
    macro_rules! ask {
        ($id:expr) => {{
            view.update(cx, |app, _| {
                app.output.clear();
                app.send(json!({"type":"command","id":$id,"args":[]}));
            });
            wait_for!(|app: &Workbench, _: &App| app.output.iter().any(|line| line.contains("[[")));
            let line = view.read_with(cx, |app, _| {
                let mut lines = app.output.iter();
                lines.find(|line| line.contains("[[")).unwrap().to_string()
            });
            let list = &line[line.find("[[").unwrap()..=line.rfind(']').unwrap()];
            serde_json::from_str::<Value>(list).unwrap()
        }};
    }
    macro_rules! looks {
        ($numbers:ident, $cursor:ident) => {{
            wait_for!(|app: &Workbench, _: &App| {
                look(app) == Some((LineNumbers::$numbers, CursorStyle::$cursor))
            });
            settle(cx);
        }};
    }

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.text-notebook"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    wait_for!(|app: &Workbench, _: &App| app.typing.is_overridden("type"));

    // The first key in a cell starts the extension, which moves the cursor.
    enter(cx, 0, 0, 0..0);
    assert_eq!(
        view.read_with(cx, |app, _| look(app)),
        Some((LineNumbers::Off, CursorStyle::Line))
    );
    press(cx, &["l"]);
    expect!(0, 0, "o|ne two\nthree\nfour");
    looks!(Off, Block);
    draw(cx, "notebook-typing-block");
    press(cx, &["x"]);
    expect!(0, 0, "o|e two\nthree\nfour");
    press(cx, &["enter"]);
    expect!(0, 0, "oe two\n|three\nfour");
    press(cx, &["k"]);
    expect!(0, 0, "|oe two\nthree\nfour");
    // Commands of the editor work in the cell that the extension means.
    press(cx, &["w"]);
    expect!(0, 0, "oe |two\nthree\nfour");
    press(cx, &["t"]);
    expect!(0, 0, "oe  |two\nthree\nfour");
    press(cx, &["j", "d"]);
    expect!(0, 0, "oe  two\nfour|");
    press(cx, &["q", "7"]);
    expect!(0, 0, "oe  two\nfour|");
    // Each change is a step of its own.
    press(cx, &["cmd-z"]);
    let text = |app: &Workbench, cx: &App| shown(app, 0, 0, cx).replace('|', "");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx) == "oe  two\nthree\nfour");
    press(cx, &["cmd-z", "cmd-z"]);
    wait_for!(|app: &Workbench, cx: &App| text(app, cx) == CELLS[0]);
    ask!("typing.log");

    // In its other mode the keys are for the text again.
    enter(cx, 0, 0, 13..13);
    press(cx, &["i"]);
    looks!(Off, Line);
    press(cx, &["enter", "x", "(", "c", ")"]);
    expect!(0, 0, "one two\nthree\nx(c)|\nfour");
    view.update(cx, |_, cx| {
        clipboard::put(gpui::ClipboardItem::new_string("P Q".into()), cx);
    });
    press(cx, &["cmd-v"]);
    expect!(0, 0, "one two\nthree\nx(c)P Q|\nfour");
    enter(cx, 0, 0, 18..21);
    press(cx, &["cmd-x"]);
    expect!(0, 0, "one two\nthree\nx(c)|\nfour");
    let copied = |cx: &mut AsyncApp| {
        view.update(cx, |_, cx| clipboard::get(cx).and_then(|item| item.text()))
    };
    assert_eq!(copied(cx).as_deref(), Some("P Q"));
    // Escape is for the extension first. The next one leaves the cell.
    press(cx, &["escape"]);
    looks!(Off, Block);
    // Without its insert mode, nothing is cut, but it can be pasted later.
    enter(cx, 0, 0, 0..3);
    press(cx, &["cmd-x"]);
    expect!(0, 0, "<one> two\nthree\nx(c)\nfour");
    assert_eq!(copied(cx).as_deref(), Some("one"));
    let log = ask!("typing.log");
    let ids = log.as_array().unwrap().iter();
    let ids: Vec<_> = ids.filter_map(|entry| entry[0].as_str()).collect();
    assert_eq!(
        ids,
        [
            "type", "type", "type", "type", "type", "type", "paste", "cut", "cut"
        ]
    );
    press(cx, &["escape", "escape"]);
    assert_eq!(view.read_with(cx, |app, _| look(app)), None);

    // Another cell has the cursor of the mode as well.
    enter(cx, 0, 1, 0..0);
    looks!(Off, Block);
    press(cx, &["l", "j"]);
    expect!(0, 1, "a = 1\nb| = 2");

    // Line numbers: those of the extension, then the ones of the user.
    assert_eq!(ask!("typing.options"), json!([[0, 2]]));
    view.update(cx, |app, _| {
        app.send(json!({"type":"command","id":"typing.numbers","args":[]}));
    });
    looks!(Relative, Block);
    draw(cx, "notebook-typing-numbers");
    assert_eq!(ask!("typing.options"), json!([[2, 2]]));
    set(cx, "notebook.lineNumbers", json!("on"));
    looks!(On, Block);
    assert_eq!(ask!("typing.options"), json!([[1, 2]]));
    set(cx, "editor.lineNumbers", json!("relative"));
    looks!(Relative, Block);
    set(cx, "editor.lineNumbers", json!("off"));
    looks!(On, Block);
    set(cx, "notebook.lineNumbers", json!("off"));
    looks!(Off, Block);

    // A second editor takes the keys when the user goes there.
    run(cx, "workbench.action.splitEditor");
    wait_for!(|app: &Workbench, _: &App| app.groups.len() == 2);
    settle(cx);
    enter(cx, 1, 1, 0..0);
    press(cx, &["l", "x"]);
    expect!(1, 1, "a|= 1\nb = 2");
    let texts = view.read_with(cx, |app, cx| {
        [0, 1].map(|group| editor(app, group, 1).read(cx).value().to_string())
    });
    assert_eq!(texts, ["a= 1\nb = 2"; 2]);
    draw(cx, "notebook-typing-second");
    enter(cx, 0, 2, 0..0);
    press(cx, &["l", "l"]);
    expect!(0, 2, "la|st");

    // Keys go to the text once the extension stops reading them.
    view.update(cx, |app, _| {
        app.send(json!({"type":"command","id":"typing.stop","args":[]}));
    });
    wait_for!(|app: &Workbench, _: &App| !app.typing.is_overridden("type"));
    press(cx, &["l", "enter"]);
    expect!(0, 2, "lal\n|st");
    println!(
        "Verified an extension that reads keys in cells: moving, editing, commands, its modes and cursors, cutting, line numbers, a second editor, and Escape."
    );
}
