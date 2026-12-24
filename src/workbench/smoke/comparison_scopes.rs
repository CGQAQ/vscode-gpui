//! The modified side of a comparison keeps the lines at the top that the text
//! in view is part of, with their numbers. A drag over the numbers of lines
//! selects these lines.
use super::*;
use crate::workbench::{diff, sticky::Header};
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    Point, point,
};
use gpui_kit::component::input::RopeExt;
use std::ops::Range;

/// Functions of forty lines in a module.
fn text(changed: &[usize]) -> String {
    let line = |n: usize| match (n % 40, changed.contains(&n)) {
        (0, _) => format!("    fn call_{}() {{\n", n / 40),
        (39, _) => "    }\n".to_owned(),
        (_, true) => format!("        sing({n}, loudly);\n"),
        _ => format!("        sing({n});\n"),
    };
    let calls: String = (0..200).map(line).collect();
    format!("mod owls {{\n{calls}}}\n")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("scopes");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("before.rs"), text(&[])).unwrap();
    fs::write(base.join("after.rs"), text(&[60, 61, 110])).unwrap();
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
}

fn compared(app: &Workbench) -> &diff::DiffEditor {
    match app.front_tab() {
        Some(Tab::Diff(diff, _)) => diff,
        _ => panic!("no comparison in front"),
    }
}

/// The lines that stay at the top.
fn headers(app: &Workbench) -> Vec<Header> {
    let Some(editor) = compared(app).right_editor() else {
        return vec![];
    };
    let pane = app.sticky.panes.iter().find(|pane| pane.editor == *editor);
    pane.map_or_else(Vec::new, |pane| pane.frame.borrow().rows.clone())
}

fn starts(app: &Workbench) -> Vec<usize> {
    headers(app).iter().map(|row| row.start).collect()
}

fn selected(app: &Workbench, cx: &App) -> (Range<usize>, bool) {
    let state = compared(app).right_editor().unwrap().read(cx);
    let (range, reversed) = state.selections()[0].clone();
    let line = |at| state.text().offset_to_point(at).row;
    (line(range.start)..line(range.end), reversed)
}

/// The number beside a line.
fn number(app: &Workbench, cx: &App, line: usize) -> Point<gpui::Pixels> {
    let state = compared(app).right_editor().unwrap().read(cx);
    let start = state.text().line_start_offset(line);
    let y = state.range_to_bounds(&(start..start)).unwrap().center().y;
    point(state.input_bounds().left() + px(10.), y)
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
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
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let base = workspace::canonicalize(root.with_file_name("scopes")).unwrap();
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
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        handle
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let mouse = |cx: &mut AsyncApp, down: bool, position: Point<gpui::Pixels>| {
        let (button, click_count, modifiers) = (MouseButton::Left, 1, Modifiers::default());
        let event = match down {
            true => PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                modifiers,
                click_count,
                first_mouse: false,
            }),
            false => PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                modifiers,
                click_count,
            }),
        };
        send(cx, event);
    };
    let drag = |cx: &mut AsyncApp, position: Point<gpui::Pixels>| {
        let event = MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        };
        send(cx, PlatformInput::MouseMove(event));
    };
    // The first line in view, a bit hidden below those at the top.
    let scroll = |cx: &mut AsyncApp, line: usize| {
        let editor = view.read_with(cx, |app, _| compared(app).right_editor().unwrap().clone());
        editor.update(cx, |state, cx| {
            let height = f64::from(f32::from(state.line_height().unwrap()));
            state.set_scroll_y_f64(-height * line as f64, cx);
        });
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    run(cx, "sidebar");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let [old, new] = ["before.rs", "after.rs"].map(|name| base.join(name));
            app.compare_files(old, new, w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.front_tab(), Some(Tab::Diff(..))) && app.groups.is_inner(app.active)
    });
    view.read_with(cx, |app, _| assert!(starts(app).is_empty()));

    // The module and the function around the text in view.
    scroll(cx, 50);
    wait_for!(|app: &Workbench, _: &App| starts(app) == [0, 41]);
    draw(cx, "scopes");
    // A click on one of them goes there, also on its number.
    let place = view.read_with(cx, |app, _| headers(app)[1].bounds.center());
    mouse(cx, true, place);
    mouse(cx, false, place);
    wait_for!(|app: &Workbench, cx: &App| selected(app, cx).0 == (41..41));
    scroll(cx, 50);
    wait_for!(|app: &Workbench, _: &App| starts(app) == [0, 41]);
    let place = view.read_with(cx, |app, _| {
        let row = headers(app)[0].bounds;
        point(row.left() + px(10.), row.center().y)
    });
    mouse(cx, true, place);
    mouse(cx, false, place);
    wait_for!(|app: &Workbench, cx: &App| selected(app, cx).0 == (0..0));

    // One column has its numbers in another place.
    set(cx, "diffEditor.renderSideBySide", json!(false));
    scroll(cx, 50);
    wait_for!(|app: &Workbench, _: &App| starts(app) == [0, 41]);
    draw(cx, "scopes-one-column");
    set(cx, "diffEditor.renderSideBySide", json!(true));
    // There are none beside hidden lines, and none without the setting.
    set(cx, "diffEditor.hideUnchangedRegions.enabled", json!(true));
    wait_for!(|app: &Workbench, _: &App| app.sticky.panes.is_empty());
    set(cx, "diffEditor.hideUnchangedRegions.enabled", json!(false));
    wait_for!(|app: &Workbench, _: &App| !app.sticky.panes.is_empty());
    set(cx, "editor.stickyScroll.enabled", json!(false));
    wait_for!(|app: &Workbench, _: &App| app.sticky.panes.is_empty());

    // A drag over the numbers of lines selects them, down and up.
    scroll(cx, 50);
    let at = |cx: &mut AsyncApp, line: usize| view.read_with(cx, |app, cx| number(app, cx, line));
    let place = at(cx, 55);
    mouse(cx, true, place);
    view.read_with(cx, |app, cx| {
        assert_eq!(selected(app, cx), (55..56, false));
    });
    let place = at(cx, 58);
    drag(cx, place);
    view.read_with(cx, |app, cx| {
        assert_eq!(selected(app, cx), (55..59, false));
    });
    draw(cx, "scopes-numbers");
    let place = at(cx, 52);
    drag(cx, place);
    view.read_with(cx, |app, cx| {
        assert_eq!(selected(app, cx), (52..56, true));
    });
    // Below the text it goes on.
    let mut place = at(cx, 58);
    place.y = view.read_with(cx, |app, cx| {
        let state = compared(app).right_editor().unwrap().read(cx);
        state.input_bounds().bottom() + px(30.)
    });
    drag(cx, place);
    wait_for!(|app: &Workbench, cx: &App| {
        let (lines, reversed) = selected(app, cx);
        lines.start == 55 && lines.end > 100 && !reversed
    });
    let place = at(cx, 100);
    mouse(cx, false, place);
    let before = view.read_with(cx, selected);
    let event = MouseMoveEvent {
        position: at(cx, 95),
        ..Default::default()
    };
    send(cx, PlatformInput::MouseMove(event));
    view.read_with(cx, |app, cx| assert_eq!(selected(app, cx), before));
    println!(
        "Verified the modified side of a comparison: the enclosing lines stay at the top with their numbers, and a drag over line numbers selects lines."
    );
}
