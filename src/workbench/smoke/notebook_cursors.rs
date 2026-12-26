//! Cursors in several cells of a notebook: selecting matches, typing,
//! deleting, pasting, an input method, and undo as one step.
use super::*;
use gpui::{AsyncApp, InputHandler as _};

const CELLS: [&str; 4] = [
    "The total is a sum",
    "total = 1\nprint(total)",
    "subtotal = total + 2",
    "print(total, Total)",
];
const STATE: &str = "notebookMultiSelectCursorState";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-cursors");
    fs::create_dir_all(&base).unwrap();
    let cells = CELLS.iter().enumerate().map(|(index, text)| {
        let language = if index == 0 { "markdown" } else { "python" };
        json!({ "language": language, "text": text })
    });
    let book = json!({ "cells": cells.collect::<Vec<_>>() }).to_string();
    fs::write(base.join("cursors.gpnb"), book).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("examples/notebook-extension")],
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
    let base = workspace::canonicalize(root.with_file_name("notebook-cursors")).unwrap();
    let path = base.join("cursors.gpnb");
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
        view.update(cx, |app, cx| {
            assert_eq!(book(app).selection.focus, index);
            editor(app, index).update(cx, |state, cx| {
                state.set_selections(vec![(0..0, false)], cx);
            });
        });
        draw(cx, "");
    };
    let cursors = |cx: &mut AsyncApp, index: usize| {
        view.read_with(cx, |app, cx| {
            let found = editor(app, index).read(cx).selections();
            found
                .into_iter()
                .map(|(range, _)| range)
                .collect::<Vec<_>>()
        })
    };
    let state = |cx: &mut AsyncApp, name: &str| {
        let state = view
            .downgrade()
            .update_in(cx, |app, w, cx| app.notebook_state(w, cx))
            .unwrap();
        notebook::State::get(state.as_ref(), name).map(str::to_owned)
    };
    let hides = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.hides_cell_command("notebook.selectAllFindMatches")
        })
    };
    let all = |cx: &mut AsyncApp| view.read_with(cx, texts);

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.text-notebook"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    assert_eq!(all(cx), CELLS);

    // Without the setting the keys are for one cell.
    assert!(hides(cx));
    enter(cx, 1);
    for _ in 0..3 {
        press(cx, "cmd-d");
    }
    assert_eq!(cursors(cx, 1).len(), 2);
    assert_eq!(cursors(cx, 2), one(0..0));
    assert_eq!(state(cx, STATE).as_deref(), Some("0"));
    press(cx, "escape");
    // Then Escape ends the selection, and only then it leaves the text.
    let writes =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.tabs[app.active].text().is_some());
    let left = cursors(cx, 1);
    assert!(left.len() == 1 && !left[0].is_empty() && writes(cx));
    press(cx, "escape");
    assert_eq!(cursors(cx, 1), one(left[0].end..left[0].end));
    assert!(writes(cx));
    press(cx, "escape");
    assert!(!writes(cx));
    set(cx, "notebook.multiCursor.enabled", json!(true));
    assert!(!hides(cx));

    // One match after the other, on through all cells and around the end.
    enter(cx, 1);
    press(cx, "cmd-d");
    assert_eq!(cursors(cx, 1), one(0..5));
    assert_eq!(state(cx, STATE).as_deref(), Some("1"));
    assert_eq!(state(cx, "isNotebookMultiSelect").as_deref(), Some("true"));
    press(cx, "cmd-d");
    assert_eq!(cursors(cx, 1).len(), 2);
    let focus = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).selection.focus);
    press(cx, "cmd-d");
    assert_eq!((focus(cx), cursors(cx, 2)), (2, one(11..16)));
    press(cx, "cmd-d");
    assert_eq!((focus(cx), cursors(cx, 3)), (3, one(6..11)));
    press(cx, "cmd-d");
    assert_eq!((focus(cx), cursors(cx, 0)), (0, one(4..9)));
    press(cx, "cmd-d");
    assert_eq!(cursors(cx, 0), one(4..9));
    assert_eq!(cursors(cx, 1).len(), 2);
    draw(cx, "notebook-cursors-selected");

    // The other cells get what the one with the keyboard gets.
    let with = |word: &str| {
        [
            format!("The {word} is a sum"),
            format!("{word} = 1\nprint({word})"),
            format!("subtotal = {word} + 2"),
            format!("print({word}, Total)"),
        ]
    };
    press(cx, "n");
    assert_eq!(all(cx), with("n"));
    assert_eq!(state(cx, STATE).as_deref(), Some("2"));
    press(cx, "(");
    assert_eq!(all(cx), with("n()"));
    press(cx, "backspace");
    assert_eq!(all(cx), with("n"));
    press(cx, "o");
    press(cx, "left");
    press(cx, "1");
    assert_eq!(all(cx), with("n1o"));
    assert_eq!(cursors(cx, 1), [16..16, 2..2]);
    draw(cx, "notebook-cursors-typed");

    // Undo stays in the session as long as there is something to undo.
    press(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == with("no"));
    press(cx, "cmd-shift-z");
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == with("n1o"));
    assert_eq!(state(cx, STATE).as_deref(), Some("2"));
    press(cx, "escape");
    assert_eq!(state(cx, STATE).as_deref(), Some("0"));
    assert_eq!(cursors(cx, 1).len(), 1);

    // After that, all of it is one step.
    press(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == CELLS);
    press(cx, "cmd-shift-z");
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == with("n1o"));
    press(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == CELLS);

    // All matches at once. Leaving the cell ends it.
    enter(cx, 3);
    view.update(cx, |app, cx| {
        editor(app, 3).update(cx, |state, cx| {
            state.set_selections(vec![(6..6, false)], cx);
        });
    });
    press(cx, "cmd-shift-l");
    assert_eq!((focus(cx), cursors(cx, 3)), (3, one(6..11)));
    assert_eq!((cursors(cx, 1).len(), cursors(cx, 2)), (2, one(11..16)));
    cx.update(|cx| clipboard::put(gpui::ClipboardItem::new_string("pasted".into()), cx));
    press(cx, "cmd-v");
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == with("pasted"));
    press(cx, "delete");
    assert_eq!(
        all(cx)[2..],
        ["subtotal = pasted+ 2", "print(pasted Total)"]
    );
    run(cx, "notebook.focusTop");
    assert_eq!(state(cx, STATE).as_deref(), Some("0"));
    press(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == CELLS);

    // An input method shows its text in one cell first.
    enter(cx, 1);
    run(cx, "notebook.selectAllFindMatches");
    for (text, is_done) in [("ㅎ", false), ("하", false), ("하나", true)] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = editor(app, 1);
                let owner = cx.weak_entity();
                let mut input = typing::interceptor(&editor, owner, Default::default());
                w.defer(cx, move |w, cx| {
                    if is_done {
                        input.replace_text_in_range(None, text, w, cx);
                    } else {
                        input.replace_and_mark_text_in_range(None, text, None, w, cx);
                    }
                });
            })
            .unwrap();
        draw(cx, "");
    }
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == with("하나"));
    press(cx, "escape");
    press(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == CELLS);

    // The find box selects what it has found.
    run(cx, "notebook.focusTop");
    run(cx, "notebook.find");
    view.downgrade()
        .update_in(cx, |app, w, cx| book(app).write_in_find_box("TOTAL", w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| book(app).found(cx).contains("of 7"));
    press(cx, "cmd-shift-l");
    assert_eq!(focus(cx), 1);
    press(cx, "q");
    let found = [CELLS[0], "q = 1\nprint(q)", "subq = q + 2", "print(q, q)"];
    assert_eq!(all(cx), found);
    draw(cx, "notebook-cursors-found");
    press(cx, "escape");
    press(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| texts(app, cx) == CELLS);
    println!(
        "Verified cursors in several cells: matches one by one and all at once, typing, deleting, pasting, an input method, the find box, and undo in one step."
    );
}

fn one(range: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
    std::iter::once(range).collect()
}
