//! Marks beside changed lines and the comparison that opens from them, in a
//! repository of its own.
use super::{pairs_probe::editor, *};
use gpui::{AnyWindowHandle, AsyncApp, MouseMoveEvent, Pixels, PlatformInput, Point, point};
use source_control::git_fixture::run;

const FILE: &str = "server.rs";

fn original() -> Vec<String> {
    let mut lines: Vec<_> = (1..=60)
        .map(|n| format!("    let value_{n} = {n};"))
        .collect();
    lines[0] = "fn main() {".into();
    lines[59] = "}".into();
    lines
}

/// Two new lines, a changed one, and two that are gone.
fn changed() -> Vec<String> {
    let mut lines = original();
    lines.drain(30..32);
    lines[11] = "    let value_12 = 1200;".into();
    lines.insert(3, "    let second = true;".into());
    lines.insert(3, "    let first = true;".into());
    lines
}

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("quick-diff")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    let file = base.join(FILE);
    run(&base, &["init", "--template=", "-b", "main"]);
    run(&base, &["config", "core.autocrlf", "false"]);
    fs::write(&file, original().join("\n") + "\n").unwrap();
    run(&base, &["add", "--all"]);
    run(&base, &["commit", "-m", "base"]);
    fs::write(&file, changed().join("\n") + "\n").unwrap();
    Launch::from_args([
        "--disable-extensions".into(),
        base.into_os_string(),
        file.into_os_string(),
    ])
    .unwrap()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    let file = base.join(FILE);
    let indexed = || run(&base, &["show", &format!(":{FILE}")]);
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let marks = |app: &Workbench| {
        let session = app.gutters.of(&file).filter(|session| !session.stale);
        session.map_or(vec![], |session| {
            session.marks.iter().map(|mark| mark.line).collect()
        })
    };
    let shown = |app: &Workbench| {
        let quick = app.quick_diff.as_ref();
        quick.map(|quick| (quick.index, quick.mark.line))
    };
    let state = |cx: &mut AsyncApp| view.read_with(cx, |app, _| shown(app));
    let caret = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = editor(app).read(cx);
            Pos::at(state.text(), state.cursor()).line
        })
    };
    let in_text = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| editor(app).focus_handle(cx).is_focused(w))
            .unwrap()
    };
    let inside = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.is_in_quick_diff(w, cx))
            .unwrap()
    };
    let text =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| editor(app).read(cx).value().to_string());
    // The middle of the mark beside a line.
    let beside = |cx: &mut AsyncApp, line: usize| -> Point<Pixels> {
        view.update(cx, |app, cx| {
            editor(app).clone().update(cx, |state, cx| {
                if !state
                    .visible_row_range()
                    .is_some_and(|rows| rows.contains(&line))
                {
                    state.set_scroll_y_f64(-20. * line.saturating_sub(5) as f64, cx);
                }
            })
        });
        draw(cx, "");
        view.read_with(cx, |app, cx| {
            let state = editor(app).read(cx);
            let row = state.row_bounds(line).unwrap();
            point(state.input_bounds().left() + px(2.), row.center().y)
        })
    };
    let hit = |cx: &mut AsyncApp, line: usize| {
        let at = beside(cx, line);
        click(cx, at.x.into(), at.y.into());
        draw(cx, "");
    };
    let hover = |cx: &mut AsyncApp, position: Point<Pixels>| {
        handle
            .update(cx, |_, w, cx| {
                let event = MouseMoveEvent {
                    position,
                    ..Default::default()
                };
                w.dispatch_event(PlatformInput::MouseMove(event), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    // The buttons in the title, counted from the right.
    let button = |cx: &mut AsyncApp, from_right: usize| {
        view.update(cx, |app, cx| {
            let line = app.quick_diff.as_ref().unwrap().mark.line;
            editor(app).clone().update(cx, |state, cx| {
                state.set_scroll_y_f64(-20. * line.saturating_sub(5) as f64, cx);
            })
        });
        draw(cx, "");
        let area = view.read_with(cx, |app, _| app.quick_diff.as_ref().unwrap().area.get());
        let x = f32::from(area.right()) - 15. - 24. * from_right as f32;
        click(cx, x, f32::from(area.top()) + 12.);
        draw(cx, "");
    };

    wait_for!(|app: &Workbench, _: &App| marks(app) == [4, 13, 31]);
    draw(cx, "change-marks");
    let title =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.quick_diff.as_ref().unwrap().title());

    // The keys go from change to change, and start with the closest one.
    assert_eq!(state(cx), None);
    press(cx, "alt-f3");
    assert_eq!((state(cx), caret(cx)), (Some((0, 4)), 4));
    assert_eq!(
        title(cx),
        "Git Local Changes (Working Tree) - 1 of 3 changes"
    );
    assert!(in_text(cx));
    draw(cx, "quick-diff-added");
    press(cx, "alt-f3");
    assert_eq!((state(cx), caret(cx)), (Some((1, 13)), 13));
    draw(cx, "quick-diff-changed");
    let found = screen_reader_probe::read(view, cx, &draw).await;
    let change = "Git Local Changes (Working Tree) - 2 of 3 changes";
    found.find("Group", &format!("{FILE}, {change}"));
    found.find("Button", "Revert Change");
    let body = view.read_with(cx, |app, cx| {
        let body = &app.quick_diff.as_ref().unwrap().body;
        body.editor.read(cx).value().to_string()
    });
    let part = "    let value_12 = 12;\n    let value_12 = 1200;\n";
    assert!(body.contains(part), "{body}");
    press(cx, "alt-f3");
    assert_eq!((state(cx), caret(cx)), (Some((2, 31)), 31));
    draw(cx, "quick-diff-removed");
    press(cx, "alt-f3");
    assert_eq!(state(cx), Some((0, 4)));
    press(cx, "shift-alt-f3");
    assert_eq!(state(cx), Some((2, 31)));
    press(cx, "shift-alt-f3");
    assert_eq!(state(cx), Some((1, 13)));

    // Inside, commands for the text around it do nothing.
    press(cx, "cmd-k");
    press(cx, "f2");
    assert!(inside(cx));
    let before = text(cx);
    press(cx, "cmd-shift-k");
    press(cx, "cmd-/");
    press(cx, "x");
    assert_eq!(text(cx), before);
    assert!(inside(cx));
    press(cx, "cmd-k");
    press(cx, "f2");
    assert!(in_text(cx) && state(cx).is_some());
    press(cx, "cmd-k");
    press(cx, "f2");
    press(cx, "escape");
    assert!(in_text(cx) && state(cx).is_none());

    // A click on a mark opens its change, and closes it again.
    let at = beside(cx, 13);
    hover(cx, at);
    draw(cx, "change-mark-hover");
    hit(cx, 13);
    assert_eq!((state(cx), caret(cx)), (Some((1, 13)), 13));
    hit(cx, 4);
    assert_eq!(state(cx), Some((0, 4)));
    hit(cx, 3);
    assert_eq!(state(cx), None);
    assert!(in_text(cx));
    hit(cx, 31);
    assert_eq!(state(cx), Some((2, 31)));

    // The comparison stays at its change while the text above is edited.
    view.downgrade()
        .update_in(cx, |app, _, cx| {
            app.set_selection(app.active, Pos::default(), Pos::default(), cx);
        })
        .unwrap();
    press(cx, "enter");
    assert_eq!(state(cx), Some((2, 32)));
    wait_for!(|app: &Workbench, _: &App| marks(app).len() == 4);
    wait_for!(|app: &Workbench, _: &App| shown(app) == Some((3, 32)));
    press(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| marks(app).len() == 3);
    wait_for!(|app: &Workbench, _: &App| shown(app) == Some((2, 31)));

    // The buttons go on, back, undo and stage a change, and close.
    button(cx, 2);
    assert_eq!(state(cx), Some((0, 4)));
    button(cx, 1);
    assert_eq!(state(cx), Some((2, 31)));
    button(cx, 0);
    assert_eq!(state(cx), None);
    view.update(cx, |app, cx| {
        let ix = app.index(&file).unwrap();
        assert!(!app.tabs[ix].doc().unwrap().dirty());
        cx.notify();
    });
    hit(cx, 13);
    button(cx, 4);
    wait_for!(|app: &Workbench, _: &App| app.git_update.is_none() && marks(app) == [4, 31]);
    assert_eq!(state(cx), None);
    let mut staged = original();
    staged[11] = "    let value_12 = 1200;".into();
    assert_eq!(indexed(), staged.join("\n"));
    assert_eq!(text(cx), before);
    hit(cx, 31);
    button(cx, 3);
    assert_eq!(state(cx), None);
    wait_for!(|app: &Workbench, _: &App| marks(app) == [4]);
    let mut kept = staged.clone();
    kept.insert(3, "    let second = true;".into());
    kept.insert(3, "    let first = true;".into());
    let kept = kept.join("\n") + "\n";
    assert_eq!(text(cx), kept);
    for _ in 0..50 {
        if fs::read_to_string(&file).unwrap() == kept {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), kept);
    // Nothing else to go to.
    press(cx, "alt-f3");
    assert_eq!(state(cx), Some((0, 4)));
    assert!(title(cx).ends_with("1 of 1 change"));
    press(cx, "alt-f3");
    assert_eq!(state(cx), Some((0, 4)));
    press(cx, "shift-escape");
    assert_eq!(state(cx), None);

    // Settings.
    set(cx, "scm.diffDecorationsGutterAction", json!("none"));
    hit(cx, 4);
    assert_eq!(state(cx), None);
    set(cx, "scm.diffDecorationsGutterAction", json!("diff"));
    set(cx, "scm.diffDecorationsGutterWidth", json!(5));
    set(
        cx,
        "scm.diffDecorationsGutterPattern",
        json!({"added": true}),
    );
    draw(cx, "change-marks-striped");
    set(cx, "scm.diffDecorationsGutterVisibility", json!("hover"));
    hover(cx, point(px(700.), px(400.)));
    draw(cx, "change-marks-hidden");
    hit(cx, 4);
    assert_eq!(state(cx), None);
    let at = beside(cx, 8);
    hover(cx, at);
    hit(cx, 4);
    assert_eq!(state(cx), Some((0, 4)));
    press(cx, "escape");
    set(cx, "scm.diffDecorationsGutterVisibility", json!("always"));
    let spaced = kept.replace("    let value_40", "  let value_40");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = editor(app).clone();
            editor.update(cx, |state, cx| state.replace_all(spaced, w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| marks(app) == [4, 41]);
    set(cx, "scm.diffDecorationsIgnoreTrimWhitespace", json!("true"));
    wait_for!(|app: &Workbench, _: &App| marks(app) == [4]);
    set(
        cx,
        "scm.diffDecorationsIgnoreTrimWhitespace",
        json!("false"),
    );
    wait_for!(|app: &Workbench, _: &App| marks(app) == [4, 41]);
    // What is in the editor can be staged, although nothing is saved.
    hit(cx, 41);
    button(cx, 4);
    wait_for!(|app: &Workbench, _: &App| app.git_update.is_none() && marks(app) == [4]);
    assert_eq!(state(cx), None);
    let staged = indexed();
    assert!(staged.contains("\n  let value_40") && !staged.contains("let first"));
    assert_eq!(fs::read_to_string(&file).unwrap(), kept);

    // Two editors of the file have the same marks, and one comparison.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("split"), w, cx))
        .unwrap();
    draw(cx, "");
    let both = |app: &Workbench| {
        let editors = app.tabs.iter().filter_map(Tab::editor);
        editors
            .filter(|editor| app.gutters.beside(editor).is_some())
            .count()
    };
    wait_for!(|app: &Workbench, _: &App| both(app) == 2);
    press(cx, "alt-f3");
    assert!(state(cx).is_some());
    draw(cx, "quick-diff-split");
    press(cx, "cmd-w");
    assert_eq!(state(cx), None);
    println!(
        "Verified marks beside changed lines and their settings, the comparison below them with its keys, clicks and buttons, staging and undoing one change, edits around it, and two editors of a file."
    );
}
