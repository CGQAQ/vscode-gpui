//! The modified side of a comparison is an editor: typing, suggestions,
//! fixes, names, saving and undo work there, and its lines stay beside those
//! of the original.
use super::*;
use gpui::{AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, Point};
use gpui_kit::component::input::RopeExt;
use source_control::git_fixture::run as git;

const LINES: usize = 90;

/// Line numbers as names, so that a picture tells where each line is.
fn text(change: impl Fn(usize) -> Option<&'static str>) -> String {
    let line = |n| match change(n) {
        Some(text) => text.to_owned(),
        None => format!("line {n}\n"),
    };
    (0..LINES).map(line).collect()
}

fn old() -> String {
    text(|n| match n {
        0 => Some("let one\n"),
        1 => Some("use one\n"),
        2 => Some("bad word\n"),
        12 => Some("line (12 [#]) #3366cc\n"),
        5 => Some("gone a\ngone b\ngone c\n"),
        60 => Some("last change\n"),
        _ => None,
    })
}

fn new() -> String {
    text(|n| match n {
        0 => Some("let one\n"),
        1 => Some("use one now\n"),
        2 => Some("bad word\n"),
        5 => Some(""),
        8 => Some("line 8\nadded a\nadded b\n"),
        12 => Some("line (12 [#]) #3366cc\n"),
        60 => Some("the last change\n"),
        _ => None,
    })
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("revised");
    fs::create_dir_all(&base).unwrap();
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["config", "core.autocrlf", "false"]);
    fs::write(base.join("plan.notes"), old()).unwrap();
    git(&base, &["add", "--all"]);
    git(&base, &["commit", "-m", "base"]);
    fs::write(base.join("plan.notes"), new()).unwrap();
    fs::write(base.join("other.notes"), "let two\nuse two\n").unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("host/test/texts-fixture")],
    }
}

fn diff(app: &Workbench) -> &diff::DiffEditor {
    let shown = app.tabs.iter().rev().find_map(|tab| match tab {
        Tab::Diff(diff, _) => Some(&**diff),
        _ => None,
    });
    shown.unwrap()
}

/// The user is in the modified text of the comparison in front.
fn inside(app: &Workbench) -> bool {
    matches!(app.front_tab(), Some(Tab::Diff(..))) && app.groups.is_inner(app.active)
}

fn doc(app: &Workbench) -> &Document {
    app.tabs[app.active].doc().unwrap()
}

fn line(app: &Workbench, n: usize) -> &str {
    doc(app).text.lines().nth(n).unwrap()
}

fn cursor(app: &Workbench, cx: &App) -> (usize, usize) {
    let at = doc(app).current_selection(cx).1;
    (at.line, at.character)
}

fn problems(app: &Workbench) -> usize {
    let own = |problem: &&host::Problem| Some(problem.path.as_path()) == app.active_key();
    app.problems.iter().filter(own).count()
}

/// The middle of the first letter of a line in the editor.
fn letter(app: &Workbench, cx: &App, n: usize, column: usize) -> Option<Point<gpui::Pixels>> {
    let state = diff(app).right_editor()?.read(cx);
    let at = state.text().line_start_offset(n) + column;
    Some(state.range_to_bounds(&(at..at + 1))?.center())
}

/// How far a line is from the same line of the original, up or down.
fn apart(app: &Workbench, cx: &App, old: usize, new: usize) -> f32 {
    let place = diff(app).letter(true, old, 0).expect("the original line");
    let own = letter(app, cx, new, 0).expect("the modified line");
    f32::from(own.y - place.y).abs()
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
    let base = workspace::canonicalize(root.with_file_name("revised")).unwrap();
    let plan = base.join("plan.notes");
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
    let click = |cx: &mut AsyncApp, position: Point<gpui::Pixels>| {
        handle
            .update(cx, |_, w, cx| {
                let (button, click_count) = (MouseButton::Left, 1);
                let modifiers = Modifiers::default();
                let down = MouseDownEvent {
                    button,
                    position,
                    modifiers,
                    click_count,
                    first_mouse: false,
                };
                w.dispatch_event(PlatformInput::MouseDown(down), cx);
                let up = MouseUpEvent {
                    button,
                    position,
                    modifiers,
                    click_count,
                };
                w.dispatch_event(PlatformInput::MouseUp(up), cx);
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let goes = |cx: &mut AsyncApp, line: usize, column: usize| {
        let place = view.read_with(cx, |app, cx| letter(app, cx, line, column));
        let mut place = place.unwrap();
        // The left half of a letter is before it.
        place.x -= gpui::px(2.);
        click(cx, place);
        view.read_with(cx, |app, cx| {
            assert!(inside(app));
            assert_eq!(cursor(app, cx), (line, column));
        });
    };
    let near = |cx: &mut AsyncApp, pairs: &[(usize, usize)]| {
        view.read_with(cx, |app, cx| {
            for &(old, new) in pairs {
                let distance = apart(app, cx, old, new);
                assert!(distance < 1., "{old} and {new} are {distance} apart");
            }
        });
    };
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
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.texts"));
    run(cx, "sidebar");
    view.update(cx, |app, cx| {
        // Every picture has the cursor.
        for (name, value) in [
            ("editor.cursorBlinking", "solid"),
            ("editor.defaultColorDecorators", "always"),
        ] {
            app.write_preference(false, name, json!(value), cx).unwrap();
        }
        app.apply_settings(cx);
        app.refresh_git(cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.git.changes.iter().any(|c| c.path == plan));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let change = app.git.changes.iter().find(|change| change.path == plan);
            app.compare_change(change.unwrap().clone(), false, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| inside(app) && problems(app) == 1);
    for _ in 0..4 {
        draw(cx, "");
    }
    draw(cx, "edited-comparison");
    // The strip shows one tab, and the cursor is at the first change.
    view.read_with(cx, |app, cx| {
        assert_eq!((app.tabs.len(), app.groups.indices(0).len()), (2, 1));
        assert_eq!(cursor(app, cx), (1, 0));
        assert_eq!(doc(app).text, new());
    });
    compared!();
    near(cx, &[(0, 0), (4, 4), (8, 5), (10, 7), (11, 10), (14, 13)]);

    // Typing changes the comparison at once.
    let changes = |app: &Workbench| diff(app).shown().changes;
    let before = view.read_with(cx, |app, _| changes(app));
    compared!();
    goes(cx, 3, 0);
    keys(cx, &["x", "enter", "enter"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 5) == "line 3");
    draw(cx, "");
    draw(cx, "edited-typing");
    compared!();
    near(cx, &[(4, 6), (8, 7), (12, 13)]);
    view.read_with(cx, |app, _| {
        assert_eq!(changes(app), before + 1);
        assert!(app.has_changes(0) && doc(app).dirty());
    });
    for _ in 0..3 {
        run(cx, "undo");
    }
    wait_for!(|app: &Workbench, _: &App| doc(app).text == new() && !doc(app).dirty());
    compared!();
    near(cx, &[(4, 4), (8, 5), (12, 11)]);

    // Suggestions.
    compared!();
    goes(cx, 4, 0);
    keys(cx, &["end", "enter", "a", "l"]);
    run(cx, "complete");
    wait_for!(|app: &Workbench, _: &App| {
        let item = app.completion.focused();
        item.is_some_and(|item| item.data.label == "algebra" || item.data.label == "alphabet")
    });
    draw(cx, "edited-suggestions");
    keys(cx, &["p", "enter"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 5) == "alphabet");
    // A hover and a fix for a problem.
    compared!();
    goes(cx, 2, 1);
    run(cx, "editor.action.showHover");
    wait_for!(|app: &Workbench, _: &App| {
        hovers_probe::says(app)
            .concat()
            .contains("This word is bad")
    });
    draw(cx, "edited-hover");
    key(cx, "escape");
    run(cx, code_actions::FIX);
    wait_for!(|app: &Workbench, _: &App| {
        !app.action_list.titles().is_empty() || line(app, 2) == "good word"
    });
    if view.read_with(cx, |app, _| line(app, 2) != "good word") {
        key(cx, "enter");
    }
    wait_for!(|app: &Workbench, _: &App| line(app, 2) == "good word" && problems(app) == 0);
    // Names change in the whole file.
    compared!();
    goes(cx, 0, 5);
    run(cx, "renameSymbol");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.query
                .update(cx, |field, cx| field.set_value("sum", w, cx));
        })
        .unwrap();
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        line(app, 0) == "let sum" && line(app, 1) == "use sum now"
    });
    // A place in this file stays in the comparison.
    compared!();
    goes(cx, 1, 5);
    run(cx, "definition");
    wait_for!(|app: &Workbench, cx: &App| inside(app) && cursor(app, cx) == (0, 4));
    draw(cx, "edited-names");

    // Find looks through the modified text.
    keys(cx, &["ctrl-f", "a", "d", "d", "e", "d"]);
    wait_for!(|app: &Workbench, cx: &App| {
        let finder = app.active_finder(cx);
        finder.is_some_and(|finder| finder.label().0.ends_with("of 2"))
    });
    draw(cx, "edited-find");
    keys(cx, &["enter", "escape"]);
    wait_for!(|app: &Workbench, cx: &App| inside(app) && cursor(app, cx).0 >= 9);
    key(cx, "ctrl-home");

    // The next change moves the cursor and both sides.
    run(cx, diff::commands::NEXT);
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx).0 == 5);
    run(cx, diff::commands::PREVIOUS);
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx).0 == 0);
    run(cx, diff::commands::PREVIOUS);
    wait_for!(|app: &Workbench, cx: &App| line(app, cursor(app, cx).0) == "the last change");
    draw(cx, "");
    draw(cx, "edited-last-change");
    compared!();
    near(cx, &[(62, 62)]);
    // Moving the cursor out of the view scrolls both sides.
    key(cx, "ctrl-home");
    draw(cx, "");
    draw(cx, "");
    compared!();
    near(cx, &[(0, 0), (4, 4)]);

    // The other side has no cursor for typing.
    run(cx, diff::commands::SWITCH);
    view.read_with(cx, |app, _| {
        assert!(!inside(app) && diff(app).shown().original_side);
    });
    key(cx, "z");
    // It has a selection and keys of its own, and Find looks there now.
    let command = |cx: &mut AsyncApp, id: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.move_cursor(id, &Value::Null, false, w, cx), "{id}");
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let chosen = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let side = app.compared_side(w, cx);
                let doc = match inside(app) {
                    true => doc(app),
                    false => diff(app).chosen_text().unwrap(),
                };
                let state = doc.editor.read(cx);
                let text = state.text().slice(state.selected_range()).to_string();
                (side, text)
            })
            .unwrap()
    };
    let original = |cx: &mut AsyncApp, line: usize| {
        let place = view.read_with(cx, |app, _| diff(app).letter(true, line, 0));
        let mut place = place.unwrap();
        place.x -= gpui::px(2.);
        click(cx, place);
        view.read_with(cx, |app, cx| {
            let (old, at) = diff(app).cursor(cx);
            assert_eq!((old, at.line, at.character), (true, line, 0));
            assert!(!inside(app));
        });
    };
    original(cx, 5);
    keys(cx, &["shift-down", "shift-end"]);
    draw(cx, "");
    assert_eq!(chosen(cx), (Some(true), "gone a\ngone b".into()));
    keys(cx, &["ctrl-f", "g", "o", "n", "e"]);
    wait_for!(|app: &Workbench, cx: &App| {
        let finder = app.active_finder(cx);
        finder.is_some_and(|finder| finder.label().0.ends_with("of 3"))
    });
    draw(cx, "edited-original");
    keys(cx, &["enter", "escape"]);
    draw(cx, "");
    assert_eq!(chosen(cx), (Some(true), "gone".into()));
    run(cx, diff::commands::SWITCH);
    view.read_with(cx, |app, _| {
        assert!(inside(app) && !doc(app).text.contains('z'));
    });
    // Commands for the cursor and a click on a number are about the editor.
    compared!();
    goes(cx, 3, 2);
    command(cx, "cursorDown");
    command(cx, "cursorEndSelect");
    assert_eq!(chosen(cx), (Some(false), "ne 4".into()));
    let number = view.read_with(cx, |app, cx| diff(app).right_number(3, cx));
    click(cx, number.unwrap());
    assert_eq!(chosen(cx), (Some(false), "line 3\n".into()));

    // Other layouts have the same text at other places.
    run(cx, diff::commands::INLINE);
    draw(cx, "");
    draw(cx, "");
    draw(cx, "edited-inline");
    compared!();
    goes(cx, 6, 2);
    key(cx, "x");
    wait_for!(|app: &Workbench, _: &App| line(app, 6) == "lixne 6");
    run(cx, "undo");
    run(cx, diff::commands::SIDE_BY_SIDE);
    compared!();
    goes(cx, 7, 0);
    let long = "a long line that wraps in half of a window when the setting asks for that, twice even if it is this long, and more text after it to be sure";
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
    draw(cx, "edited-wrapped");
    compared!();
    near(cx, &[(0, 0), (4, 4), (9, 7), (10, 8), (11, 11), (13, 13)]);
    run(cx, "wrap");
    run(cx, "undo");

    // Saving writes the file, and Git finds other changes in it.
    run(cx, "save");
    let saved = |app: &Workbench, _: &App| !doc(app).dirty() && !app.has_changes(0);
    wait_for!(saved);
    let written = fs::read_to_string(&plan).unwrap();
    assert!(written.starts_with("let sum\nuse sum now\ngood word\n"));
    wait_for!(|app: &Workbench, _: &App| diff(app).partial.is_some());
    compared!();
    goes(cx, 2, 0);
    run(cx, "git.stageSelectedRanges");
    wait_for!(|app: &Workbench, _: &App| app.git_update.is_none() && inside(app));
    let staged = git(&base, &["show", ":plan.notes"]);
    assert!(staged.starts_with("let one\nuse one\ngood word\nline 3\n"));
    // The original side goes along, and the buttons above the texts work.
    wait_for!(|app: &Workbench, _: &App| {
        let old = diff(app).both_texts().0;
        old.starts_with("let one\nuse one\ngood word\n") && diff(app).partial.is_some()
    });
    compared!();
    goes(cx, 0, 0);
    draw(cx, "");
    run(cx, "git.stageChange");
    wait_for!(|app: &Workbench, _: &App| {
        app.git_update.is_none() && diff(app).both_texts().0.starts_with("let sum\n")
    });
    let staged = git(&base, &["show", ":plan.notes"]);
    assert!(staged.starts_with("let sum\nuse sum now\ngood word\nline 3\n"));
    wait_for!(|app: &Workbench, _: &App| inside(app));
    // Selected lines go to the index from both sides, by command and button.
    let ready = |app: &Workbench, _: &App| {
        let doc = doc(app);
        let diff = diff(app);
        let has_texts = diff.compared_with(doc.version, true) && diff.texts().count() == 1;
        app.git_update.is_none() && diff.partial.is_some() && has_texts
    };
    let lines = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            Some(diff(app).selection(true)?.description(false))
        })
    };
    let index = || git(&base, &["show", ":plan.notes"]);
    wait_for!(ready);
    goes(cx, 9, 0);
    key(cx, "shift-down");
    draw(cx, "");
    assert_eq!(lines(cx).as_deref(), Some("Working tree line 10"));
    key(cx, "shift-down");
    draw(cx, "");
    assert_eq!(lines(cx).as_deref(), Some("Working tree lines 10–11"));
    draw(cx, "edited-lines");
    keys(cx, &["shift-up"]);
    run(cx, "git.stageSelectedRanges");
    wait_for!(|_: &Workbench, _: &App| index().contains("line 8\nadded a\nline 9\n"));
    wait_for!(ready);
    wait_for!(|app: &Workbench, _: &App| diff(app).both_texts().0.contains("added a\n"));
    goes(cx, 10, 0);
    keys(cx, &["shift-down", "shift-down"]);
    draw(cx, "");
    let button = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let version = diff(app).version;
                app.partial_command(id, Some(version), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    button(cx, "git.stageSelectedRanges");
    wait_for!(|_: &Workbench, _: &App| index().contains("added a\nadded b\nline 9\n"));
    wait_for!(|app: &Workbench, _: &App| {
        app.git_update.is_none() && diff(app).both_texts().0.contains("added b\n")
    });
    wait_for!(|app: &Workbench, _: &App| inside(app) && diff(app).partial.is_some());
    compared!();
    // Up and Down go through the changed lines of the original side.
    original(cx, 6);
    assert_eq!(lines(cx).as_deref(), Some("Index line 7"));
    key(cx, "down");
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        assert_eq!(diff(app).cursor(cx).1.line, 7);
        assert!(!inside(app));
    });
    assert_eq!(lines(cx).as_deref(), Some("Index line 8"));
    key(cx, "shift-end");
    run(cx, "git.stageSelectedRanges");
    wait_for!(|_: &Workbench, _: &App| index().contains("gone a\ngone b\nline 6\n"));
    wait_for!(|app: &Workbench, _: &App| {
        let old = diff(app).both_texts().0;
        app.git_update.is_none() && !old.contains("gone c") && !inside(app)
    });
    run(cx, diff::commands::SWITCH);
    wait_for!(|app: &Workbench, _: &App| inside(app));
    compared!();

    // Another program changes the file.
    let other = written.replace("line 20\n", "line 20!\n");
    for (text, is_other) in [(&other, true), (&written, false)] {
        fs::write(&plan, text).unwrap();
        wait_for!(move |app: &Workbench, _: &App| {
            diff(app).new_text().contains("line 20!") == is_other && !app.has_changes(0)
        });
    }
    compared!();

    // The file in another group is the same text.
    run(cx, "workbench.action.splitEditorRight");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&plan, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| !inside(app) && app.active_path() == Some(&*plan));
    keys(cx, &["ctrl-home", "y"]);
    wait_for!(|app: &Workbench, _: &App| diff(app).new_text().starts_with("ylet sum"));
    draw(cx, "");
    draw(cx, "edited-beside");
    run(cx, "undo");
    wait_for!(|app: &Workbench, _: &App| !app.has_changes(0));
    // Locked scrolling moves the comparison with the file.
    let editors = view.read_with(cx, |app, _| {
        [&doc(app).editor, diff(app).right_editor().unwrap()].map(Entity::clone)
    });
    run(cx, scroll_lock::TOGGLE);
    cx.update(|cx| editors[0].update(cx, |state, cx| state.set_scroll_y_f64(-120., cx)));
    for _ in 0..4 {
        draw(cx, "");
    }
    let place = cx.update(|cx| editors[1].read(cx).scroll_y_f64());
    assert_eq!(place, -120.);
    near(cx, &[(7, 6), (12, 11)]);
    wait_for!(|app: &Workbench, cx: &App| {
        let brackets = |editor: &Entity<EditorState>| app.brackets.of(editor.entity_id());
        editors.iter().all(|editor| {
            let drawn = brackets(editor).and_then(|brackets| brackets.read(cx).drawn(cx));
            drawn.is_some_and(|drawn| drawn.len() == 4)
        })
    });
    draw(cx, "edited-locked");
    run(cx, scroll_lock::TOGGLE);

    // Closing asks about a text that is in no other tab.
    cx.update(answers::install);
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| inside(app));
    key(cx, "ctrl-home");
    compared!();
    goes(cx, 3, 0);
    key(cx, "q");
    wait_for!(|app: &Workbench, _: &App| app.has_changes(0));
    // After a restart the text is in its comparison again.
    let question = "Do you want to save the changes you made to plan.notes?";
    for (button, left) in [("Cancel", 2), ("Don't Save", 0)] {
        cx.update(|cx| answers::expect(cx, question, button));
        run(cx, "close");
        wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
        wait_for!(move |app: &Workbench, _: &App| app.tabs.len() == left);
        if left == 2 {
            view.downgrade()
                .update_in(cx, |app, w, cx| app.restart_editors(w, cx))
                .unwrap();
            wait_for!(|app: &Workbench, _: &App| {
                let is_back = inside(app) && doc(app).dirty() && line(app, 3) == "qline 3";
                is_back && app.tabs.len() == 2 && !diff(app).is_waiting()
            });
            compared!();
            near(cx, &[(3, 3)]);
            draw(cx, "edited-restarted");
        }
    }
    let written = fs::read_to_string(&plan).unwrap();
    assert!(written.contains("\nline 3\n"));

    // Git takes parts of a text that is not saved, too. Some of it is staged.
    let is_mine =
        |change: &&source_control::repository::Change| change.path == plan && !change.staged;
    wait_for!(|app: &Workbench, _: &App| app.git.changes.iter().any(|c| is_mine(&c)));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let change = app.git.changes.iter().find(is_mine);
            app.compare_change(change.unwrap().clone(), false, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| inside(app) && diff(app).partial.is_some());
    compared!();
    let unsaved = |app: &Workbench, _: &App| {
        let diff = diff(app);
        app.git_update.is_none() && doc(app).dirty() && diff.unsaved && diff.partial.is_none()
    };
    key(cx, "ctrl-home");
    draw(cx, "");
    goes(cx, 12, 0);
    key(cx, "w");
    compared!();
    wait_for!(unsaved);
    let own = view.read_with(cx, |app, _| format!("\n{}\n", line(app, 12)));
    assert!(own.starts_with("\nw") && !index().contains(&own));
    draw(cx, "edited-unsaved");
    button(cx, "git.stageChange");
    wait_for!(|_: &Workbench, _: &App| index().contains(&own));
    wait_for!(unsaved);
    wait_for!(|app: &Workbench, _: &App| diff(app).both_texts().0.contains(&own));
    assert_eq!(fs::read_to_string(&plan).unwrap(), written);
    // One line goes back to what is staged, which saves the file.
    compared!();
    goes(cx, 13, 0);
    key(cx, "v");
    compared!();
    wait_for!(unsaved);
    button(cx, "git.revertSelectedRanges");
    wait_for!(|app: &Workbench, _: &App| {
        let saved = app.git_update.is_none() && !doc(app).dirty();
        saved && diff(app).partial.is_some() && !line(app, 13).starts_with('v')
    });
    let saved = fs::read_to_string(&plan).unwrap();
    assert!(saved.contains(&own));
    // Another program stages the whole file. Then Git lists no change of it,
    // but the text in the editor has one.
    compared!();
    goes(cx, 13, 0);
    key(cx, "u");
    compared!();
    git(&base, &["add", "--all"]);
    wait_for!(unsaved);
    button(cx, "git.stageChange");
    wait_for!(|app: &Workbench, _: &App| {
        diff(app).both_texts().0 == saved && diff(app).shown().changes == 1
    });
    wait_for!(unsaved);
    draw(cx, "edited-unsaved-again");
    button(cx, "git.stageChange");
    wait_for!(|_: &Workbench, _: &App| index().contains("\nu"));
    assert_eq!(fs::read_to_string(&plan).unwrap(), saved);
    println!(
        "Verified the modified side of a comparison as an editor: typing, suggestions, fixes, names, places, changes, layouts, wrapped lines, saving, staging with and without that, closing and the same file beside it."
    );
}
