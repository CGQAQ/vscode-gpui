//! Lines of a cell that fold: keys, the arrows beside them, the height of the
//! cell, searching, a second editor, a restart, and cells that can't fold.
use super::*;
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, point,
};

/// A function with so many lines and a loop in it.
fn function(name: &str, count: usize) -> String {
    let lines: Vec<_> = (1..=count)
        .map(|n| format!("        {name}{n} = {n}"))
        .collect();
    format!(
        "def {name}():\n    for step in range(3):\n{}\n    return {name}1\nafter = 1",
        lines.join("\n")
    )
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-folds");
    fs::create_dir_all(&base).unwrap();
    let cell = |language: &str, text: String| json!({ "language": language, "text": text });
    let mine = "first = 1\nmine = 2\nmine = 3\nlast = 4".to_owned();
    let book = json!({ "cells": [
        cell("python", function("a", 5)),
        cell("python", function("b", 80).replace("b60 ", "needle ")),
        cell("python", mine),
        cell("python", "small = 1".into()),
    ]});
    fs::write(base.join("folds.gpnb"), book.to_string()).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("examples/notebook-extension")],
    }
}

fn book(app: &Workbench, group: usize) -> &notebook::Notebook {
    let ix = app.groups.selected(group).unwrap();
    app.tabs[ix].book().unwrap()
}

fn editor(app: &Workbench, group: usize, index: usize) -> Entity<EditorState> {
    book(app, group).code().nth(index).unwrap().0.clone()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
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
    let base = workspace::canonicalize(root.with_file_name("notebook-folds")).unwrap();
    let path = base.join("folds.gpnb");
    let settle = |cx: &mut AsyncApp| (0..3).for_each(|_| draw(cx, ""));
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        settle(cx);
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        settle(cx);
    };
    // The folded lines of a cell, and how many rows it has room for.
    let folded = |cx: &mut AsyncApp, group: usize, index: usize| {
        view.read_with(cx, |app, cx| {
            let state = editor(app, group, index);
            let folds = state.read(cx).display_map().folded_ranges();
            let folds: Vec<_> = folds.iter().map(|fold| fold.start_line).collect();
            let rows = book(app, group).rows_on_page(index, cx);
            assert!((rows.height - rows.count.max(2) as f32 * rows.line).abs() < 2.);
            (folds, rows.count)
        })
    };
    let enter = |cx: &mut AsyncApp, index: usize| {
        run(cx, "notebook.focusTop");
        for _ in 0..index {
            run(cx, "notebook.focusNextEditor");
        }
        if index == 0 {
            run(cx, "notebook.cell.edit");
        }
        press(cx, "ctrl-home");
    };
    macro_rules! wait_for_folds {
        ($group:expr, $index:expr, $count:expr) => {
            wait_for!(|app: &Workbench, cx: &App| {
                let state = editor(app, $group, $index);
                state.read(cx).fold_candidates().len() == $count
            });
        };
    }
    let (close, open) = if cfg!(target_os = "macos") {
        ("cmd-alt-[", "cmd-alt-]")
    } else {
        ("cmd-shift-[", "cmd-shift-]")
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.text-notebook"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    settle(cx);

    // The keys fold the lines around the cursor, and the cell gets smaller.
    enter(cx, 0);
    wait_for_folds!(0, 0, 2);
    assert_eq!(folded(cx, 0, 0), (vec![], 9));
    let below =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| book(app, 0).line_on_page(1, 0, cx));
    let start = below(cx);
    press(cx, close);
    let (folds, rows) = folded(cx, 0, 0);
    assert_eq!(folds, [0]);
    assert!(rows < 5, "{rows}");
    assert!(below(cx) < start - 60., "{} after {start}", below(cx));
    draw(cx, "notebook-folds");
    press(cx, open);
    assert_eq!(folded(cx, 0, 0), (vec![], 9));
    assert_eq!(below(cx), start);

    // So does a click on the arrow, also without numbers beside the lines.
    let arrow = |cx: &mut AsyncApp, index: usize, line: usize| {
        view.read_with(cx, |app, cx| {
            let state = editor(app, 0, index);
            let state = state.read(cx);
            let row = state.row_bounds(line).unwrap();
            let text = state.input_bounds().left() + state.text_origin_offset().unwrap();
            point(text - px(19.), row.center().y)
        })
    };
    let click = |cx: &mut AsyncApp, position| {
        let button = MouseButton::Left;
        let down = MouseDownEvent {
            position,
            button,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            position,
            button,
            click_count: 1,
            ..Default::default()
        };
        let over = MouseMoveEvent {
            position,
            ..Default::default()
        };
        for event in [
            PlatformInput::MouseMove(over),
            PlatformInput::MouseDown(down),
            PlatformInput::MouseUp(up),
        ] {
            handle
                .update(cx, |_, w, cx| w.dispatch_event(event, cx))
                .unwrap();
            settle(cx);
        }
    };
    let at = arrow(cx, 0, 1);
    click(cx, at);
    draw(cx, "notebook-folds-click");
    assert_eq!(folded(cx, 0, 0).0, [1]);
    click(cx, at);
    assert_eq!(folded(cx, 0, 0).0, [0; 0]);

    // Commands fold only the cell with the cursor. A search opens the lines
    // with the match, and the page shows them.
    enter(cx, 1);
    wait_for_folds!(0, 1, 2);
    run(cx, "editor.foldAll");
    assert_eq!(
        (folded(cx, 0, 0).0, folded(cx, 0, 1).0),
        (vec![], vec![0, 1])
    );
    draw(cx, "notebook-folds-all");
    press(cx, "cmd-f");
    for name in ["n", "e", "e", "d", "l", "e"] {
        press(cx, name);
    }
    wait_for!(|app: &Workbench, cx: &App| book(app, 0).found(cx).contains("of 1"));
    press(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        let state = editor(app, 0, 1);
        let hidden = state.read(cx).display_map().is_buffer_line_hidden(61);
        let at = book(app, 0).line_on_page(1, 61, cx);
        !hidden && at > 0. && at < book(app, 0).rows_on_page(1, cx).page
    });
    press(cx, "escape");

    // The user can choose lines to fold.
    enter(cx, 2);
    press(cx, "down");
    press(cx, "shift-down");
    press(cx, "shift-end");
    run(cx, "editor.createFoldingRangeFromSelection");
    assert_eq!(folded(cx, 0, 2).0, [1]);

    // A second editor starts with the same folds and has its own later.
    enter(cx, 0);
    press(cx, close);
    run(cx, "workbench.action.splitEditor");
    settle(cx);
    assert_eq!([0, 1].map(|group| folded(cx, group, 0).0), [[0], [0]]);
    enter(cx, 0);
    press(cx, open);
    let both = |cx: &mut AsyncApp| [0, 1].map(|group| folded(cx, group, 0).0);
    assert_eq!(both(cx), [vec![0], vec![]]);
    draw(cx, "notebook-folds-twice");

    // A restart keeps them.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.restart_editors(w, cx);
            app.ask_for_notebooks(cx);
        })
        .unwrap();
    let opened = |app: &Workbench| app.tabs.iter().filter(|tab| tab.book().is_some()).count();
    wait_for!(|app: &Workbench, _: &App| opened(app) == 2);
    settle(cx);
    wait_for_folds!(0, 0, 2);
    wait_for_folds!(1, 0, 2);
    assert_eq!(both(cx), [vec![0], vec![]]);
    assert_eq!(folded(cx, 0, 2).0, [1]);

    // Cells without folding have no room for the arrows.
    let room = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = editor(app, 0, 0);
            f32::from(state.read(cx).text_origin_offset().unwrap_or_default())
        })
    };
    assert!(room(cx) > 27. && room(cx) < 35., "{}", room(cx));
    view.update(cx, |app, cx| {
        let own = json!({ "editor.folding": false });
        app.write_preference(false, "notebook.editorOptionsCustomizations", own, cx)
            .unwrap();
        app.apply_settings(cx);
    });
    settle(cx);
    assert!(room(cx) < 17., "{}", room(cx));
    assert_eq!(folded(cx, 0, 0), (vec![], 9));
    println!(
        "Verified folding in cells: keys, arrows, the height of the cell, searching, chosen lines, a second editor, a restart, and cells that can't fold."
    );
}
