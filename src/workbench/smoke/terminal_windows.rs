//! Terminals in windows of their own: how they get there, tabs and groups in
//! such a window, dragging between windows, and closing.
use super::{
    editor_windows_probe::{picture, press, strike},
    *,
};
use crate::terminal::Terminal;
use crate::workbench::{
    auxiliary::{MOVE_TERMINAL, NEW_TERMINAL, Snapshot},
    groups::MAIN,
};
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, ModifiersChangedEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, point,
};

fn mouse(cx: &mut AsyncApp, window: AnyWindowHandle, event: impl Into<PlatformInput>) {
    let event = event.into();
    window
        .update(cx, |_, w, cx| {
            w.dispatch_event(event, cx);
        })
        .unwrap();
    // It can be closed by now.
    if window.update(cx, |_, _, _| ()).is_ok() {
        picture(cx, window, "");
    }
}

fn drag_to(position: Point<Pixels>, modifiers: Modifiers) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent {
        position,
        pressed_button: Some(MouseButton::Left),
        modifiers,
    })
}

/// Take a tab and hold it at another point, which can be outside.
pub(super) fn drag(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    from: Point<Pixels>,
    to: Point<Pixels>,
) {
    picture(cx, window, "");
    let down = MouseDownEvent {
        button: MouseButton::Left,
        position: from,
        click_count: 1,
        ..Default::default()
    };
    mouse(cx, window, PlatformInput::MouseDown(down));
    for position in [from + point(px(8.), px(0.)), to, to] {
        mouse(cx, window, drag_to(position, Default::default()));
    }
}

pub(super) fn drop_at(cx: &mut AsyncApp, window: AnyWindowHandle, position: Point<Pixels>) {
    let up = MouseUpEvent {
        button: MouseButton::Left,
        position,
        click_count: 1,
        ..Default::default()
    };
    mouse(cx, window, PlatformInput::MouseUp(up));
}

/// Where the contents of a window are on the screen, and their size.
pub(super) fn place(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
) -> (Point<Pixels>, gpui::Size<Pixels>) {
    let place = window.update(cx, |_, w, _| {
        let bounds = w.bounds();
        let title = bounds.size.height - w.viewport_size().height;
        (bounds.origin + point(px(0.), title), w.viewport_size())
    });
    place.unwrap()
}

/// A point of the screen where only this window is. The search begins at its
/// left or right side.
pub(super) fn free(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    others: &[AnyWindowHandle],
    right: bool,
) -> Point<Pixels> {
    let (origin, size) = place(cx, window);
    let others: Vec<_> = others.iter().map(|other| place(cx, *other)).collect();
    let mut steps = (10..f32::from(size.width) as i32).step_by(10);
    steps
        .find_map(|x| {
            let x = px(x as f32);
            let x = if right { size.width - x } else { x };
            let at = origin + point(x, size.height / 2.);
            let covers = |&(from, size)| gpui::Bounds::new(from, size).contains(&at);
            (!others.iter().any(covers)).then_some(at)
        })
        .expect("a window hides another one")
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_here(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let windows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.auxiliary_windows());
    let count = |count: usize| {
        move |app: &Workbench, _: &App| {
            let windows = app.auxiliary_windows();
            windows.len() == count && windows.iter().all(|found| found.window.is_some())
        }
    };
    let tabs = |found: &Snapshot| found.groups.iter().map(Vec::len).collect::<Vec<_>>();
    let main = view
        .downgrade()
        .update_here(cx, |_, w, _| w.window_handle())
        .unwrap();
    let known = std::cell::RefCell::new(vec![]);
    let newest = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let ids = known.replace(app.all_terminals());
            let id = known.borrow().iter().copied().find(|id| !ids.contains(id));
            terminals::editor::probe::terminal(app, id.unwrap())
        })
    };
    let ready = |term: &Entity<Terminal>| {
        let term = term.clone();
        move |_: &Workbench, cx: &App| {
            let term = term.read(cx);
            term.typed_text().is_some_and(|text| text.is_empty()) && term.running().is_none()
        }
    };
    // The terminal has the keyboard in this window, and in no other one.
    let typing = |cx: &mut AsyncApp, term: &Entity<Terminal>, window: AnyWindowHandle| {
        picture(cx, window, "");
        let term = term.clone();
        window
            .update(cx, |_, w, cx| term.read(cx).owns_focus(w, cx))
            .unwrap()
    };

    // A new window with nothing but a terminal, by its keys.
    let open = |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
        let file = app.workspace.root.join("notes.txt");
        fs::write(&file, "Some text\n").unwrap();
        assert!(app.open_file(&file, None, w, cx));
        app.active
    };
    let before = view.downgrade().update_here(cx, open).unwrap();
    key(cx, "ctrl-alt-shift-`");
    wait_for!(count(1));
    let alone = windows(cx).remove(0);
    assert!(alone.compact);
    assert_eq!(tabs(&alone), [1]);
    let window = alone.window.unwrap();
    let term = newest(cx);
    wait_for!(ready(&term));
    assert!(typing(cx, &term, window));
    for part in ["e", "c", "h", "o", "space", "4", "2"] {
        strike(cx, window, part);
    }
    let typed = term.clone();
    wait_for!(|_: &Workbench, cx: &App| typed.read(cx).typed_text().as_deref() == Some("echo 42"));
    // The keys that only terminals have work there too.
    for part in ["space", "7"] {
        strike(cx, window, part);
    }
    let long = |text: &str| text == "echo 42 7";
    wait_for!(|_: &Workbench, cx: &App| typed.read(cx).typed_text().as_deref().is_some_and(long));
    strike(
        cx,
        window,
        if cfg!(target_os = "macos") {
            "alt-backspace"
        } else {
            "ctrl-backspace"
        },
    );
    let short = |text: &str| text.trim_end() == "echo 42";
    wait_for!(|_: &Workbench, cx: &App| typed.read(cx).typed_text().as_deref().is_some_and(short));
    picture(cx, window, "terminal-windows-compact");
    strike(cx, window, "enter");
    let says = |term: &Entity<Terminal>, text: &'static str| {
        let term = term.clone();
        move |_: &Workbench, cx: &App| term.read(cx).contents().contains(text)
    };
    wait_for!(says(&term, "\n42"));
    let pid = term.read_with(cx, |term, _| term.pid());
    // The main window looks as before.
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.groups.selected(app.groups.chosen_in(MAIN)),
            Some(before)
        );
        assert!(!app.bottom_visible);
    });
    draw(cx, "terminal-windows-main");

    // There is no menu bar here that the Alt key could select.
    window
        .update(cx, |_, w, cx| {
            for alt in [true, false] {
                let modifiers = Modifiers {
                    alt,
                    ..Default::default()
                };
                let event = ModifiersChangedEvent {
                    modifiers,
                    capslock: Default::default(),
                };
                w.dispatch_event(PlatformInput::ModifiersChanged(event), cx);
            }
        })
        .unwrap();
    assert!(typing(cx, &term, window));

    // Its button brings the tabs. A second terminal opens beside the first.
    press(cx, window, -155., -18.);
    assert!(!windows(cx)[0].compact);
    strike(cx, window, "ctrl-shift-5");
    wait_for!(|app: &Workbench, _: &App| app.all_terminals().len() == 2);
    assert_eq!(tabs(&windows(cx)[0]), [1, 1]);
    let second = newest(cx);
    wait_for!(ready(&second));
    assert!(typing(cx, &second, window));
    picture(cx, window, "terminal-windows-split");
    // A click on the first one gives it the keyboard.
    press(cx, window, 100., 200.);
    assert!(typing(cx, &term, window));
    let active = view.read_with(cx, |app, _| app.tab_name(app.active));
    let title = windows(cx).remove(0).title;
    assert!(title.starts_with(&active), "{title}");

    // One of them gets a window of its own, which is not compact.
    let dispatch = |cx: &mut AsyncApp, window: AnyWindowHandle, id: &'static str| {
        picture(cx, window, "");
        window
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    dispatch(cx, window, MOVE_TERMINAL);
    wait_for!(count(2));
    let (left, right) = (windows(cx).remove(0), windows(cx).remove(1));
    assert_eq!((tabs(&left), tabs(&right)), (vec![1], vec![1]));
    assert!(!right.compact);
    let other = right.window.unwrap();
    assert!(typing(cx, &term, other));
    assert_eq!(term.read_with(cx, |term, _| term.pid()), pid);
    picture(cx, other, "terminal-windows-moved");

    // Drag it back beside the other one, seen in both windows.
    let at = place(cx, window);
    let edge = free(cx, window, &[other], false) - place(cx, other).0;
    let grip = point(px(60.), px(52.));
    drag(cx, other, grip, edge);
    picture(cx, window, "terminal-windows-drop");
    drop_at(cx, other, edge);
    wait_for!(count(1));
    assert_eq!(tabs(&windows(cx)[0]), [1, 1]);
    assert!(typing(cx, &term, window));

    // On the tabs it goes into the group. Then out to the desktop again.
    let start = at.1.width / 2. + px(60.);
    drag(cx, window, point(start, px(52.)), point(px(200.), px(52.)));
    drop_at(cx, window, point(px(200.), px(52.)));
    assert_eq!(tabs(&windows(cx)[0]), [2]);
    picture(cx, window, "terminal-windows-tabs");
    assert!(typing(cx, &second, window));
    // The list of its editors opens there and leads to the other tab.
    dispatch(cx, window, editor_switch::PREVIOUS_GROUP);
    view.read_with(cx, |app, _| assert!(app.picker.is_some()));
    picture(cx, window, "terminal-windows-list");
    strike(cx, window, "enter");
    assert!(typing(cx, &term, window));
    let away = point(-at.0.x - px(40.), -at.0.y - px(40.));
    drag(cx, window, grip, away);
    drop_at(cx, window, away);
    wait_for!(count(2));

    // Into the main window, where it is an editor beside the file.
    let list = windows(cx);
    let own = list[1].window.unwrap();
    let home = free(cx, main, &[own, window], true) - place(cx, own).0;
    drag(cx, own, grip, home);
    draw(cx, "terminal-windows-home");
    drop_at(cx, own, home);
    wait_for!(count(1));
    view.read_with(cx, |app, _| {
        assert_eq!(app.groups.front_window(), MAIN);
        assert!(matches!(app.tabs[app.active], Tab::Terminal(_)));
    });

    // A window closes together with its idle terminal, but a program goes to
    // the main window with its tab.
    let ids = view.read_with(cx, |app, _| app.all_terminals().len());
    assert_eq!(ids, 2);
    press(cx, window, 100., 200.);
    strike(cx, window, "cmd-w");
    wait_for!(count(0));
    wait_for!(|app: &Workbench, _: &App| app.all_terminals().len() == 1);
    run(cx, MOVE_TERMINAL);
    wait_for!(count(1));
    let window = windows(cx)[0].window.unwrap();
    let last = view.read_with(cx, |app, _| {
        terminals::editor::probe::terminal(app, app.all_terminals()[0])
    });
    let sleep = if cfg!(windows) {
        "ping -n 60 127.0.0.1"
    } else {
        "sleep 60"
    };
    last.update(cx, |term, cx| term.run_text(sleep, true, false, cx));
    let busy = last.clone();
    wait_for!(|_: &Workbench, cx: &App| busy.read(cx).is_busy(&[]));
    // A question goes with its window.
    dispatch(cx, window, "workbench.action.terminal.rename");
    view.read_with(cx, |app, _| assert!(app.picker.is_some()));
    dispatch(cx, window, crate::workbench::windows::CLOSE);
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));
    wait_for!(count(0));
    assert!(window.update(cx, |_, _, _| ()).is_err());
    view.read_with(cx, |app, _| {
        assert_eq!(app.all_terminals().len(), 1);
        assert!(matches!(app.tabs[app.active], Tab::Terminal(_)));
    });
    assert!(typing(cx, &last, main));
    draw(cx, "terminal-windows-returned");

    // A terminal of the panel goes there too, and a list asks in its window.
    run(cx, terminals::editor::TO_PANEL);
    view.read_with(cx, |app, _| assert!(app.bottom_visible));
    run(cx, NEW_TERMINAL);
    wait_for!(count(1));
    let window = windows(cx)[0].window.unwrap();
    let third = newest(cx);
    wait_for!(ready(&third));
    dispatch(cx, window, "workbench.action.terminal.rename");
    view.read_with(cx, |app, _| assert!(app.picker.is_some()));
    picture(cx, window, "terminal-windows-rename");
    for part in ["n", "e", "w"] {
        strike(cx, window, part);
    }
    strike(cx, window, "enter");
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));
    picture(cx, window, "");
    let title = windows(cx).remove(0).title;
    assert!(title.contains("new"), "{title}");
    assert!(typing(cx, &third, window));

    // How long both windows take to draw.
    let mut times = vec![];
    for _ in 0..20 {
        let start = std::time::Instant::now();
        picture(cx, main, "");
        let middle = std::time::Instant::now();
        picture(cx, window, "");
        times.push((middle - start, middle.elapsed()));
    }
    times.sort();
    println!("Frames of the main and the other window: {:?}", times[10]);
    println!(
        "Verified terminals in windows of their own, their tabs, groups, keys and questions, dragging between windows, and closing."
    );
}
