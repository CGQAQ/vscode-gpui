//! A comparison that hides unchanged lines, with an editor on its modified
//! side: the same lines are hidden there, and what shows them again.
use super::*;
use crate::workbench::diff::{
    commands as ids,
    probe::{Shown, Spot},
};
use gpui::{AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, Point};
use gpui_kit::component::input::RopeExt;

const LINES: usize = 150;
const LONG: &str = "line 0 is so long that it takes several rows in a half of the window when lines wrap, and all of them are below the control for hidden lines";

/// Line numbers as names, so that a picture tells where each line is.
fn text(change: impl Fn(usize) -> Option<&'static str>) -> String {
    let line = |n| match change(n) {
        Some(text) => format!("{text}\n"),
        None if n == 0 => format!("{LONG}\n"),
        None => format!("line {n}\n"),
    };
    (0..LINES).map(line).collect()
}

fn old() -> String {
    text(|n| (n == 90).then_some("gone a\ngone b\nline 90"))
}

fn new() -> String {
    text(|n| match n {
        30 => Some("changed 30"),
        60 => Some("line 60\nadded a\nadded b"),
        120 => Some("changed 120"),
        _ => None,
    })
}

/// The lines that are hidden at first.
const HIDDEN: [usize; 5] = [27, 24, 23, 24, 26];

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("hiding");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("before.txt"), old()).unwrap();
    fs::write(base.join("after.txt"), new()).unwrap();
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
}

fn diff(app: &Workbench) -> &diff::DiffEditor {
    match app.front_tab() {
        Some(Tab::Diff(diff, _)) => diff,
        _ => panic!("no comparison in front"),
    }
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

/// The middle of a letter in the editor, if its line is in the view.
fn letter(app: &Workbench, cx: &App, line: usize, column: usize) -> Option<Point<gpui::Pixels>> {
    let state = diff(app).right_editor()?.read(cx);
    let row = state
        .display_map()
        .buffer_line_to_display_row_range(line)?
        .start;
    state
        .visible_row_range()
        .filter(|rows| rows.contains(&row))?;
    let at = state.text().line_start_offset(line) + column;
    Some(state.range_to_bounds(&(at..at + 1))?.center())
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
            draw(cx, "");
        };
    }
    let base = workspace::canonicalize(root.with_file_name("hiding")).unwrap();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
        draw(cx, "");
        draw(cx, "");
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
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    let goes = |cx: &mut AsyncApp, line: usize, column: usize| {
        let place = view.read_with(cx, |app, cx| letter(app, cx, line, column));
        let mut place = place.unwrap_or_else(|| panic!("line {line} is not in view"));
        // The left half of a letter is before it.
        place.x -= gpui::px(2.);
        click(cx, place);
        let at = view.read_with(cx, cursor);
        assert_eq!(at, (line, column));
    };
    let shown = |cx: &mut AsyncApp| -> Shown { view.read_with(cx, |app, _| diff(app).shown()) };
    let hidden = |cx: &mut AsyncApp| shown(cx).hidden;
    let at = |cx: &mut AsyncApp| view.read_with(cx, cursor);
    // Both sides have these lines at the same height, and both show them.
    let near = |cx: &mut AsyncApp, pairs: &[(usize, usize)]| {
        view.read_with(cx, |app, cx| {
            for &(old, new) in pairs {
                let place = diff(app).letter(true, old, 0);
                let own = letter(app, cx, new, 0);
                let (Some(place), Some(own)) = (place, own) else {
                    panic!("{old} and {new}: {place:?} {own:?}");
                };
                let distance = f32::from(own.y - place.y).abs();
                assert!(distance < 1., "{old} and {new} are {distance} apart");
            }
        });
    };
    let press_spot = |cx: &mut AsyncApp, spot: Spot| {
        let place = view.read_with(cx, |app, _| diff(app).spot(spot));
        let (x, y) = place.expect("the button is in view");
        click(cx, gpui::point(gpui::px(x), gpui::px(y)));
    };

    let to_top = |cx: &mut AsyncApp| {
        let editor = view.read_with(cx, |app, _| diff(app).right_editor().unwrap().clone());
        cx.update(|cx| editor.update(cx, |state, cx| state.set_scroll_y_f64(0., cx)));
        for _ in 0..3 {
            draw(cx, "");
        }
    };

    run(cx, "sidebar");
    set(cx, "editor.cursorBlinking", json!("solid"));
    set(cx, "diffEditor.hideUnchangedRegions.enabled", json!(true));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let [old, new] = ["before.txt", "after.txt"].map(|name| base.join(name));
            app.compare_files(old, new, w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.front_tab(), Some(Tab::Diff(..))) && app.groups.is_inner(app.active)
    });
    compared!();
    draw(cx, "hiding");
    assert_eq!(hidden(cx), HIDDEN);
    near(cx, &[(27, 27), (30, 30), (33, 33), (58, 58), (60, 60)]);
    near(cx, &[(61, 63), (63, 65)]);
    view.read_with(cx, |app, cx| {
        let state = diff(app).right_editor().unwrap().read(cx);
        // A line in a fold has no row, but the control covers the first one.
        let row = |line| state.display_map().buffer_line_to_display_row_range(line);
        assert!(row(0).is_some());
        for line in [1, 26, 34, 57, 126, 151, 152] {
            assert_eq!(row(line), None, "line {line}");
        }
    });

    // Typing leaves the same lines hidden. A change beside them has other lines
    // around it, and those stay in sight.
    goes(cx, 30, 0);
    press(cx, &["x", "enter"]);
    wait_for!(|app: &Workbench, _: &App| line(app, 31) == "changed 30");
    compared!();
    assert_eq!(hidden(cx), HIDDEN);
    near(cx, &[(33, 34), (60, 61)]);
    for (edge, text, left) in [
        (27, "yline 27", [24, 24, 23, 24, 26]),
        (34, "yline 33", [24, 21, 23, 24, 26]),
    ] {
        goes(cx, edge, 0);
        press(cx, &["y"]);
        view.read_with(cx, |app, _| assert_eq!(line(app, edge), text));
        compared!();
        draw(cx, "hiding-typed");
        assert_eq!(hidden(cx), left, "after typing in line {edge}");
        near(cx, &[(24, 24), (33, 34), (60, 61)]);
        run(cx, "undo");
        compared!();
        assert_eq!(hidden(cx), left);
    }
    run(cx, "undo");
    run(cx, "undo");
    wait_for!(|app: &Workbench, _: &App| !doc(app).dirty());
    compared!();
    assert_eq!(hidden(cx), [24, 21, 23, 24, 26]);
    run(cx, ids::COLLAPSE_ALL);
    assert_eq!(hidden(cx), HIDDEN);

    // The arrow keys go over hidden lines.
    goes(cx, 33, 2);
    press(cx, &["down"]);
    assert_eq!(at(cx), (58, 2));
    press(cx, &["up"]);
    assert_eq!(at(cx), (33, 2));
    goes(cx, 27, 2);
    press(cx, &["up", "up"]);
    assert_eq!(at(cx), (27, 0), "nothing is above in sight");
    press(cx, &["left"]);
    assert_eq!(at(cx), (27, 0));
    press(cx, &["shift-down", "shift-up", "pageup"]);
    assert_eq!(at(cx), (27, 0));
    goes(cx, 58, 0);
    press(cx, &["left"]);
    assert_eq!(at(cx), (33, 7));
    press(cx, &["right"]);
    assert_eq!(at(cx), (58, 0));
    assert_eq!(hidden(cx), HIDDEN);

    // The controls work from both sides.
    let reveals = "diffEditor.hideUnchangedRegions.revealLineCount";
    set(cx, reveals, json!(5));
    press_spot(cx, Spot::Hidden(1, 1));
    assert_eq!(hidden(cx), [27, 19, 23, 24, 26]);
    near(cx, &[(38, 38), (58, 58)]);
    press_spot(cx, Spot::Hidden(1, 2));
    assert_eq!(hidden(cx), [27, 14, 23, 24, 26]);
    near(cx, &[(38, 38), (53, 53)]);
    press_spot(cx, Spot::Hidden(1, 0));
    assert_eq!(hidden(cx), [27, 0, 23, 24, 26]);
    near(cx, &[(38, 38), (45, 45), (53, 53)]);
    draw(cx, "hiding-shown");
    press_spot(cx, Spot::Fold(1));
    assert_eq!(hidden(cx), HIDDEN);

    // Going to the start or the end of the text shows it.
    press(cx, &["ctrl-home"]);
    assert_eq!(at(cx), (0, 0));
    draw(cx, "hiding-start");
    assert_eq!(hidden(cx)[1..], HIDDEN[1..]);
    assert!(hidden(cx)[0] < 27);
    near(cx, &[(0, 0), (27, 27)]);
    press(cx, &["ctrl-end"]);
    draw(cx, "");
    draw(cx, "hiding-end");
    assert_eq!(at(cx), (152, 0));
    assert!(hidden(cx)[4] < 26);
    near(cx, &[(125, 125), (151, 151)]);
    run(cx, ids::COLLAPSE_ALL);
    draw(cx, "hiding-again");
    assert_eq!(hidden(cx), HIDDEN);

    // So does a change that is taken back there, and a place that is found.
    run(cx, ids::SHOW_ALL);
    assert_eq!(hidden(cx), [0; 5]);
    let edit = |cx: &mut AsyncApp, line: usize, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = doc(app).editor.clone();
                editor.update(cx, |state, cx| {
                    let at = state.text().line_start_offset(line);
                    state.set_selected_range_with_direction(at..at, false, cx);
                    state.insert(text, w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    edit(cx, 100, "z");
    run(cx, "undo");
    compared!();
    run(cx, ids::COLLAPSE_ALL);
    draw(cx, "hiding-taken-back");
    to_top(cx);
    goes(cx, 64, 0);
    run(cx, "redo");
    wait_for!(|app: &Workbench, _: &App| line(app, 100) == "zline 98");
    compared!();
    view.read_with(cx, |app, cx| {
        assert!(letter(app, cx, 100, 0).is_some(), "the change is in view");
    });
    draw(cx, "hiding-redo");
    run(cx, "undo");
    compared!();
    run(cx, ids::COLLAPSE_ALL);
    press(cx, &["ctrl-f", "l", "i", "n", "e", "space", "4", "5"]);
    wait_for!(|app: &Workbench, cx: &App| {
        let finder = app.active_finder(cx);
        finder.is_some_and(|finder| finder.label().0.ends_with("of 1"))
    });
    press(cx, &["enter", "escape"]);
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx).0 == 45);
    draw(cx, "");
    draw(cx, "hiding-found");
    near(cx, &[(45, 45)]);

    // The next change is where it was, with the hidden lines above it.
    run(cx, ids::COLLAPSE_ALL);
    run(cx, ids::NEXT);
    draw(cx, "");
    near(cx, &[(60, 60)]);
    assert_eq!(hidden(cx), HIDDEN);

    // All rows of a wrapped first line are below its control.
    run(cx, "wrap");
    to_top(cx);
    draw(cx, "hiding-wrapped");
    near(cx, &[(27, 27), (33, 33), (58, 58), (61, 63)]);
    run(cx, "wrap");
    draw(cx, "");
    near(cx, &[(27, 27), (33, 33)]);

    // One column hides them, too.
    run(cx, ids::INLINE);
    to_top(cx);
    draw(cx, "hiding-column");
    assert_eq!(hidden(cx), HIDDEN);
    goes(cx, 33, 0);
    press(cx, &["down"]);
    assert_eq!(at(cx).0, 58);
    press_spot(cx, Spot::Hidden(0, 2));
    assert_eq!(hidden(cx)[0], 22);
    goes(cx, 23, 0);
    run(cx, ids::SIDE_BY_SIDE);

    // Without the setting all lines are there, and with it they are hidden.
    run(cx, ids::COLLAPSE);
    assert!(hidden(cx).is_empty());
    press(cx, &["ctrl-end", "ctrl-home"]);
    near(cx, &[(0, 0), (5, 5)]);
    draw(cx, "hiding-off");
    run(cx, ids::COLLAPSE);
    draw(cx, "hiding-on");
    assert_eq!(hidden(cx)[1..], HIDDEN[1..]);
    println!(
        "Verified a comparison that hides unchanged lines with an editor on its modified side: typing, arrow keys, the controls, Undo, Find, wrapped lines, one column and the setting."
    );
}
