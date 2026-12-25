//! A cursor that steps over the spaces of an indentation as if they were tabs,
//! with keys, commands and the mouse.
use super::{pairs_probe::*, *};
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};

const KEY: &str = "editor.stickyTabStops";

/// The place of a byte of the text, a little to the right of its left edge.
fn spot(state: &EditorState, at: usize) -> Point<Pixels> {
    let area = state.range_to_bounds(&(at..at)).unwrap();
    point(area.left() + px(1.), area.center().y)
}

fn down(position: Point<Pixels>, modifiers: Modifiers) -> PlatformInput {
    PlatformInput::MouseDown(MouseDownEvent {
        position,
        button: MouseButton::Left,
        modifiers,
        click_count: 1,
        first_mouse: false,
    })
}

fn over(position: Point<Pixels>, pressed: bool) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent {
        position,
        pressed_button: pressed.then_some(MouseButton::Left),
        modifiers: Modifiers::default(),
    })
}

fn up(position: Point<Pixels>, modifiers: Modifiers) -> PlatformInput {
    PlatformInput::MouseUp(MouseUpEvent {
        position,
        button: MouseButton::Left,
        modifiers,
        click_count: 1,
    })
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
    let base = root.with_file_name("pairs");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let active = |cx: &mut AsyncApp| view.read_with(cx, |app, _| editor(app).clone());
    let place = |cx: &mut AsyncApp, target: &Entity<EditorState>, marked: &str| {
        let (text, ranges) = parse(marked);
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.focus(&target.focus_handle(cx), cx);
                target.update(cx, |state, cx| {
                    state.replace_all(text, w, cx);
                    state.set_selections(ranges, cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let check_in = |cx: &mut AsyncApp,
                    target: &Entity<EditorState>,
                    before: &str,
                    steps: &[(&'static str, &str)]| {
        place(cx, target, before);
        for (name, after) in steps {
            // A name with a dot is a command of a key or an extension.
            match name.strip_prefix('.') {
                Some(id) => view
                    .downgrade()
                    .update_in(cx, |app, w, cx| {
                        assert!(app.move_cursor(id, &Value::Null, false, w, cx));
                    })
                    .unwrap(),
                None => key(cx, name),
            }
            draw(cx, "");
            let text = target.read_with(cx, |state, _| shown(state));
            assert_eq!(text, *after, "{before:?} {name}");
        }
    };
    let check = |cx: &mut AsyncApp, before: &str, steps: &[(&'static str, &str)]| {
        let target = active(cx);
        check_in(cx, &target, before, steps);
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let click = |cx: &mut AsyncApp, target: &Entity<EditorState>, at: usize, keys: Modifiers| {
        let at = target.read_with(cx, |state, _| spot(state, at));
        for event in [over(at, false), down(at, keys), up(at, keys)] {
            send(cx, event);
        }
        target.read_with(cx, |state, _| shown(state))
    };
    let drag = |cx: &mut AsyncApp, target: &Entity<EditorState>, from: usize, to: usize| {
        let none = Modifiers::default();
        let [from, to] = [from, to].map(|at| target.read_with(cx, |state, _| spot(state, at)));
        for event in [
            over(from, false),
            down(from, none),
            over(to, true),
            up(to, none),
        ] {
            send(cx, event);
        }
        target.read_with(cx, |state, _| shown(state))
    };

    wait_for!(|app: &Workbench, cx: &App| app.is_loaded("fixture.pairs")
        && app
            .active_path()
            .is_some_and(|path| path.ends_with("main.js"))
        && editor(app).read(cx).text().len() == 6);
    run(cx, "workbench.action.focusActiveEditorGroup");

    // Without the setting every space counts.
    let none = Modifiers::default();
    let deep = "        abc|";
    check(cx, "        |abc", &[("left", "       | abc")]);
    let target = active(cx);
    assert_eq!(click(cx, &target, 3, none), "   |     abc");

    set(cx, KEY, json!(true));
    check(
        cx,
        "        |abc",
        &[
            ("left", "    |    abc"),
            ("left", "|        abc"),
            ("right", "    |    abc"),
            ("right", "        |abc"),
            ("right", "        a|bc"),
            ("left", "        |abc"),
            ("shift-left", "    ‹    ›abc"),
            ("shift-right", "        |abc"),
            (".cursorLeft", "    |    abc"),
            (".cursorRightSelect", "    ‹    ›abc"),
            ("left", "    |    abc"),
        ],
    );
    // A step that is not complete is only spaces.
    check(
        cx,
        "|      de",
        &[
            ("right", "    |  de"),
            ("right", "     | de"),
            ("right", "      |de"),
            ("left", "     | de"),
            ("left", "    |  de"),
        ],
    );
    check(
        cx,
        "x\n\t |y",
        &[
            ("left", "x\n\t| y"),
            ("left", "x\n|\t y"),
            ("left", "x|\n\t y"),
        ],
    );
    check(
        cx,
        "        |ab\nc|d",
        &[
            ("left", "    |    ab\n|cd"),
            ("left", "|        ab|\ncd"),
            ("right", "    |    ab\n|cd"),
        ],
    );
    check(cx, "  ‹  ›    ab", &[("left", "  |      ab")]);

    // The mouse finds the nearest stop.
    place(cx, &target, "        abc|\n      de");
    for (at, after) in [
        (1, "|        abc"),
        (3, "    |    abc"),
        (5, "    |    abc"),
        (7, "        |abc"),
        (9, "        a|bc"),
    ] {
        assert_eq!(click(cx, &target, at, none), format!("{after}\n      de"));
    }
    assert_eq!(click(cx, &target, 17, none), "        abc\n     | de");
    assert_eq!(click(cx, &target, 14, none), "        abc\n|      de");
    let alt = Modifiers::alt();
    assert_eq!(click(cx, &target, 3, alt), "    |    abc\n|      de");
    assert_eq!(click(cx, &target, 9, none), "        a|bc\n      de",);
    let shift = Modifiers::shift();
    assert_eq!(click(cx, &target, 3, shift), "    ‹    a›bc\n      de");
    click(cx, &target, 11, none);
    assert_eq!(drag(cx, &target, 5, 15), "    ‹    abc\n    ›  de");
    draw(cx, "stops");
    click(cx, &target, 11, none);
    assert_eq!(drag(cx, &target, 15, 7), "        ‹abc\n    ›  de");
    // It also drops text there.
    place(cx, &target, "        ‹abc›\n        de");
    assert_eq!(drag(cx, &target, 9, 17), "        \n    ‹abc›    de",);

    // One language can differ, and a separate window and a cell are the same.
    set(cx, "[javascript]", json!({KEY: false}));
    check(cx, "        |abc", &[("left", "       | abc")]);
    set(cx, "[javascript]", json!({"editor.tabSize": 2}));
    let path = base.join("main.rs");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("main.rs"))
        && editor(app).read(cx).text().len() == 6);
    draw(cx, "");
    let target = active(cx);
    place(cx, &target, deep);
    run(cx, auxiliary::MOVE);
    // The new window draws itself.
    wait_for!(|app: &Workbench, cx: &App| {
        let there = app.text_window();
        there.is_some_and(|(_, input)| input.read(cx).range_to_bounds(&(7..7)).is_some())
    });
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    let dispatch = |cx: &mut AsyncApp, event: PlatformInput| {
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(event, cx);
            })
            .unwrap();
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    };
    // Places are only known once the new window has drawn its text.
    window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    let at = input.read_with(cx, |state, _| spot(state, 7));
    for event in [over(at, false), down(at, none), up(at, none)] {
        dispatch(cx, event);
    }
    assert_eq!(input.read_with(cx, |state, _| shown(state)), "        |abc");
    for (name, after) in [
        ("left", "    |    abc"),
        ("shift-right", "    ‹    ›abc"),
        ("home", "|        abc"),
        ("right", "    |    abc"),
    ] {
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(keystroke(name, cx), cx);
            })
            .unwrap();
        let text = input.read_with(cx, |state, _| shown(state));
        assert_eq!(text, after, "{name}");
    }
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(auxiliary::RESTORE), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_none());
    draw(cx, "");

    let cell = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Notebook(book)) => book.code().next().map(|(editor, _)| editor.clone()),
        _ => None,
    };
    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| cell(app).is_some());
    draw(cx, "");
    let cell = view.read_with(cx, |app, _| cell(app).unwrap());
    check_in(
        cx,
        &cell,
        "    |ab",
        &[
            ("left", "  |  ab"),
            ("left", "|    ab"),
            ("right", "  |  ab"),
        ],
    );
    assert_eq!(click(cx, &cell, 1, none), "|    ab");
    assert_eq!(click(cx, &cell, 4, none), "    |ab");
    draw(cx, "stops-cell");
    println!(
        "Verified a cursor that steps over spaces as if they were tabs, with keys, commands, clicks and drags, in every kind of editor."
    );
}
