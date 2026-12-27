//! The original of two files is an editor while the user is there: typing,
//! undo, a drag, saving and closing work on both sides, and the lines stay
//! beside each other.
use super::*;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    Point,
};
use gpui_kit::component::input::RopeExt;

/// Line numbers as names, so that a picture tells where each line is.
fn text(change: impl Fn(usize) -> Option<&'static str>) -> String {
    let line = |n| match change(n) {
        Some(text) => text.to_owned(),
        None => format!("line {n}\n"),
    };
    (0..90).map(line).collect()
}

fn old() -> String {
    text(|n| match n {
        0 => Some("let one\n"),
        2 => Some("bad word\n"),
        5 => Some("gone a\ngone b\ngone c\n"),
        60 => Some("last change\n"),
        _ => None,
    })
}

fn new() -> String {
    text(|n| match n {
        0 => Some("let one\n"),
        5 => Some(""),
        8 => Some("line 8\nadded a\nadded b\n"),
        60 => Some("the last change\n"),
        _ => None,
    })
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("both");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("old.notes"), old()).unwrap();
    fs::write(base.join("new.notes"), new()).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("host/test/texts-fixture")],
    }
}

fn diff(app: &Workbench) -> &diff::DiffEditor {
    let shown = app.tabs.iter().find_map(|tab| match tab {
        Tab::Diff(diff, _) => Some(&**diff),
        _ => None,
    });
    shown.unwrap()
}

fn doc(app: &Workbench) -> &Document {
    app.tabs[app.active].doc().unwrap()
}

/// The file in which the user can type now, if it is in the comparison.
fn typed(app: &Workbench) -> Option<&str> {
    let inside = matches!(app.front_tab(), Some(Tab::Diff(..))) && app.groups.is_inner(app.active);
    let path = app.active_path().filter(|_| inside)?;
    path.file_name()?.to_str()
}

fn line(app: &Workbench, n: usize) -> &str {
    doc(app).text.lines().nth(n).unwrap()
}

fn selected(app: &Workbench, cx: &App) -> String {
    let state = doc(app).editor.read(cx);
    state.text().slice(state.selected_range()).to_string()
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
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
    // A busy computer compares after the frame with the new text.
    macro_rules! compared {
        () => {
            wait_for!(|app: &Workbench, _: &App| {
                let doc = doc(app);
                diff(app).compared_with(doc.version, !doc.dirty())
            });
            draw(cx, "");
        };
    }
    let base = workspace::canonicalize(root.with_file_name("both")).unwrap();
    let [left, right] = ["old.notes", "new.notes"].map(|name| base.join(name));
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let keys = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
    };
    let send = |cx: &mut AsyncApp, input: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(input, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let press = |cx: &mut AsyncApp, position: Point<gpui::Pixels>| {
        let down = MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        };
        send(cx, PlatformInput::MouseDown(down));
    };
    let release = |cx: &mut AsyncApp, position: Point<gpui::Pixels>| {
        let up = MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        };
        send(cx, PlatformInput::MouseUp(up));
        draw(cx, "");
    };
    // The left half of a letter, which is before it.
    let letter = |cx: &mut AsyncApp, old: bool, line: usize, column: usize| {
        let place = view.read_with(cx, |app, cx| {
            let is_typed = typed(app) == Some(if old { "old.notes" } else { "new.notes" });
            if !is_typed {
                return diff(app).letter(old, line, column);
            }
            let state = diff(app).right_editor()?.read(cx);
            let at = state.text().line_start_offset(line) + column;
            Some(state.range_to_bounds(&(at..at + 1))?.center())
        });
        let mut place = place.unwrap_or_else(|| panic!("line {line} is not in view"));
        place.x -= gpui::px(2.);
        place
    };
    // A click goes to its side, whether that has the editor or not.
    let goes = |cx: &mut AsyncApp, old: bool, line: usize, column: usize| {
        let place = letter(cx, old, line, column);
        press(cx, place);
        release(cx, place);
        view.read_with(cx, |app, cx| {
            let name = if old { "old.notes" } else { "new.notes" };
            assert_eq!(typed(app), Some(name));
            let at = doc(app).current_selection(cx).1;
            assert_eq!((at.line, at.character), (line, column));
            assert_eq!(diff(app).shown().original_side, old);
        });
    };
    let near = |cx: &mut AsyncApp, pairs: &[(usize, usize)]| {
        for &(old, new) in pairs {
            let [a, b] = [(true, old), (false, new)].map(|(old, line)| letter(cx, old, line, 0).y);
            let distance = f32::from(a - b).abs();
            assert!(distance < 1., "{old} and {new} are {distance} apart");
        }
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.texts"));
    run(cx, "sidebar");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.write_preference(false, "editor.cursorBlinking", json!("solid"), cx)
                .unwrap();
            app.apply_settings(cx);
            app.compare_files(left.clone(), right.clone(), w, cx);
        })
        .unwrap();
    // A new comparison starts on its modified side.
    wait_for!(|app: &Workbench, _: &App| typed(app) == Some("new.notes"));
    compared!();
    near(cx, &[(0, 0), (4, 4), (8, 5), (12, 11)]);

    // Typing in the original.
    let changes = |app: &Workbench| diff(app).shown().changes;
    let before = view.read_with(cx, |app, _| changes(app));
    goes(cx, true, 5, 4);
    draw(cx, "original-cursor");
    compared!();
    near(cx, &[(0, 0), (4, 4), (8, 5), (12, 11), (14, 13)]);
    keys(cx, &["x", "y", "enter"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 5) == "gonexy" && line(app, 6) == " a");
    compared!();
    near(cx, &[(4, 4), (9, 5), (13, 11)]);
    draw(cx, "original-typing");
    goes(cx, true, 10, 0);
    key(cx, "z");
    compared!();
    view.read_with(cx, |app, _| {
        assert_eq!(changes(app), before + 1);
        assert!(app.has_changes(0) && doc(app).dirty());
        assert!(diff(app).both_texts().0.contains("\nzline 7\n"));
        // The strip shows one tab.
        assert_eq!(app.groups.indices(0).len(), 1);
    });
    // The other side has not changed, and keeps its own steps to undo.
    goes(cx, false, 6, 0);
    keys(cx, &["q"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 6) == "qline 7");
    compared!();
    near(cx, &[(4, 4), (9, 5), (13, 11)]);
    draw(cx, "original-both");
    view.read_with(cx, |app, _| {
        let (old, new) = diff(app).both_texts();
        assert!(old.contains("\nzline 7\n") && new.contains("\nqline 7\n"));
    });
    run(cx, "undo");
    wait_for!(|app: &Workbench, _: &App| doc(app).text == new() && !doc(app).dirty());
    goes(cx, true, 10, 1);
    run(cx, "undo");
    wait_for!(|app: &Workbench, _: &App| line(app, 10) == "line 7");
    for _ in 0..3 {
        run(cx, "undo");
    }
    wait_for!(|app: &Workbench, _: &App| doc(app).text == old() && !app.has_changes(0));
    compared!();
    assert_eq!(view.read_with(cx, |app, _| changes(app)), before);

    // What the mouse selects in the other text stays selected.
    goes(cx, false, 0, 0);
    let [from, to] = [(5, 0), (6, 4)].map(|(line, column)| letter(cx, true, line, column));
    press(cx, from);
    let moved = MouseMoveEvent {
        position: to,
        pressed_button: Some(button),
        modifiers,
    };
    send(cx, PlatformInput::MouseMove(moved));
    // The editor waits for the mouse.
    assert!(view.read_with(cx, |app, _| typed(app).is_none()));
    release(cx, to);
    view.read_with(cx, |app, cx| {
        assert_eq!(typed(app), Some("old.notes"));
        assert_eq!(selected(app, cx), "gone a\ngone");
    });
    draw(cx, "original-selection");
    key(cx, "backspace");
    wait_for!(|app: &Workbench, _: &App| line(app, 5) == " b");
    run(cx, "undo");
    compared!();
    // So does a line whose number is clicked.
    let number = view.read_with(cx, |app, cx| diff(app).right_number(3, cx));
    press(cx, number.unwrap());
    release(cx, number.unwrap());
    assert_eq!(view.read_with(cx, selected), "line 3\n");

    // Suggestions, problems and fixes.
    let problems = |app: &Workbench| {
        let mine = |problem: &&host::Problem| Some(problem.path.as_path()) == app.active_key();
        app.problems.iter().filter(mine).count()
    };
    wait_for!(move |app: &Workbench, _: &App| problems(app) == 1);
    goes(cx, true, 2, 1);
    run(cx, "editor.action.showHover");
    wait_for!(|app: &Workbench, _: &App| {
        hovers_probe::says(app)
            .concat()
            .contains("This word is bad")
    });
    draw(cx, "original-hover");
    key(cx, "escape");
    run(cx, code_actions::FIX);
    wait_for!(|app: &Workbench, _: &App| {
        !app.action_list.titles().is_empty() || line(app, 2) == "good word"
    });
    if view.read_with(cx, |app, _| line(app, 2) != "good word") {
        key(cx, "enter");
    }
    wait_for!(|app: &Workbench, _: &App| line(app, 2) == "good word");
    compared!();
    goes(cx, true, 4, 0);
    keys(cx, &["end", "enter", "a", "l"]);
    run(cx, "complete");
    wait_for!(|app: &Workbench, _: &App| {
        let item = app.completion.focused();
        item.is_some_and(|item| item.data.label == "algebra" || item.data.label == "alphabet")
    });
    draw(cx, "original-suggestions");
    keys(cx, &["p", "enter"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 5) == "alphabet");

    // Saving writes the file of the side with the cursor.
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.has_changes(0));
    let written = fs::read_to_string(&left).unwrap();
    assert!(written.contains("\ngood word\nline 3\nline 4\nalphabet\ngone a\n"));
    assert_eq!(fs::read_to_string(&right).unwrap(), new());

    // The changes of the comparison, from the original.
    compared!();
    key(cx, "ctrl-home");
    let at = |app: &Workbench, cx: &App| doc(app).current_selection(cx).1.line;
    run(cx, diff::commands::NEXT);
    wait_for!(move |app: &Workbench, cx: &App| at(app, cx) == 2);
    run(cx, diff::commands::NEXT);
    wait_for!(move |app: &Workbench, cx: &App| at(app, cx) == 5);
    run(cx, diff::commands::PREVIOUS);
    run(cx, diff::commands::PREVIOUS);
    wait_for!(|app: &Workbench, _: &App| typed(app) == Some("old.notes"));
    wait_for!(move |app: &Workbench, cx: &App| line(app, at(app, cx)) == "last change");
    draw(cx, "");
    compared!();
    draw(cx, "original-last-change");
    let last = view.read_with(cx, |app, cx| {
        let new = diff(app).both_texts().1;
        let other = new.lines().position(|line| line == "the last change");
        (at(app, cx), other.unwrap())
    });
    near(cx, &[last]);
    // A command goes to the same place on the other side, and back.
    run(cx, diff::commands::SWITCH);
    assert_eq!(view.read_with(cx, at), last.1);
    draw(cx, "");
    assert_eq!(
        view.read_with(cx, |app, _| typed(app).map(str::to_owned))
            .as_deref(),
        Some("new.notes")
    );
    run(cx, diff::commands::SWITCH);
    draw(cx, "");
    assert_eq!(
        view.read_with(cx, |app, _| typed(app).map(str::to_owned))
            .as_deref(),
        Some("old.notes")
    );
    key(cx, "ctrl-home");
    draw(cx, "");
    compared!();
    near(cx, &[(0, 0), (4, 4)]);

    // Long lines wrap on this side, too.
    let long = "a long line that wraps in half of a window when the setting asks for that, twice even if it is this long, and more text after it to be sure";
    goes(cx, true, 3, 0);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = doc(app).editor.clone();
            editor.update(cx, |state, cx| state.insert(long, w, cx));
        })
        .unwrap();
    run(cx, "wrap");
    for _ in 0..4 {
        draw(cx, "");
    }
    compared!();
    draw(cx, "original-wrapped");
    near(cx, &[(0, 0), (3, 3), (4, 4), (9, 5), (13, 11)]);
    run(cx, "wrap");
    run(cx, "undo");
    compared!();

    // One column has an editor for the modified text only.
    run(cx, diff::commands::INLINE);
    wait_for!(|app: &Workbench, _: &App| typed(app) == Some("new.notes"));
    draw(cx, "original-inline");
    run(cx, diff::commands::SIDE_BY_SIDE);
    draw(cx, "");
    compared!();

    // Taking a change back is done on the modified side.
    goes(cx, true, 2, 0);
    run(cx, diff::commands::REVERT);
    wait_for!(|app: &Workbench, _: &App| {
        typed(app) == Some("new.notes") && line(app, 2) == "good word"
    });
    run(cx, "undo");
    wait_for!(|app: &Workbench, _: &App| !app.has_changes(0));

    // Another program changes the original, with and without an editor there.
    compared!();
    for (is_there, word) in [(false, "line 7?"), (true, "line 7!")] {
        goes(cx, is_there, 0, 0);
        fs::write(&left, written.replace("line 7", word)).unwrap();
        wait_for!(move |app: &Workbench, _: &App| diff(app).both_texts().0.contains(word));
        assert!(!view.read_with(cx, |app, _| app.has_changes(0)));
        compared!();
    }

    // The same file in another group.
    goes(cx, false, 0, 0);
    run(cx, "workbench.action.splitEditorRight");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&left, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        typed(app).is_none() && app.active_path() == Some(&*left)
    });
    keys(cx, &["ctrl-home", "y"]);
    wait_for!(|app: &Workbench, _: &App| diff(app).both_texts().0.starts_with("ylet one"));
    draw(cx, "original-beside");
    run(cx, "undo");
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| typed(app).is_some() && !app.has_changes(0));

    // Both sides have changes: they come back after a restart, and closing
    // asks about both files.
    for (old, name) in [(false, "m"), (true, "o")] {
        goes(cx, old, 4, 0);
        key(cx, name);
        wait_for!(|app: &Workbench, _: &App| line(app, 4).len() == 7);
    }
    compared!();
    view.downgrade()
        .update_in(cx, |app, w, cx| app.restart_editors(w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let texts = |diff: &diff::DiffEditor| {
            let (old, new) = diff.both_texts();
            old.contains("\noline 4\n") && new.contains("\nmline 4\n")
        };
        let shown = app.tabs.iter().any(|tab| matches!(tab, Tab::Diff(..)));
        shown && !diff(app).is_waiting() && texts(diff(app))
    });
    for _ in 0..4 {
        draw(cx, "");
    }
    draw(cx, "original-restarted");
    cx.update(answers::install);
    let question = "Do you want to save the changes to the following 2 files?";
    cx.update(|cx| answers::expect(cx, question, "Don't Save"));
    run(cx, closing::ALL);
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    wait_for!(|app: &Workbench, _: &App| app.tabs.is_empty());
    assert!(!fs::read_to_string(&left).unwrap().contains("oline"));
    println!(
        "Verified the original of two files as an editor: typing, undo, a drag, hovers, fixes, suggestions, saving, changes, wrapped lines, one column, Revert, another program, the same file beside it and a restart."
    );
}
