//! The wheel, animation, space around the text and the cursor, and scroll
//! bars, in editors, lists and terminals.
use super::*;
use crate::workbench::hovers::surface::Surface as _;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    ScrollDelta, ScrollEvent, point,
};
use gpui_kit::component::input::RopeExt;

const LINES: usize = 200;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("scrolling");
    fs::create_dir_all(&base).unwrap();
    let mut text = String::new();
    for line in 1..LINES {
        if line == 3 {
            text.push_str(&format!("// {}\n", "wide ".repeat(80)));
        } else {
            text.push_str(&format!("let line_{line} = {line};\n"));
        }
    }
    text.push_str("// the end");
    fs::write(base.join("long.rs"), &text).unwrap();
    fs::write(base.join("long.txt"), &text).unwrap();
    // Every second line needs several rows.
    let wide = "wide ".repeat(80);
    let deep: String = (0..LINES).map(|line| format!("{line}\n{wide}\n")).collect();
    for index in 0..4 {
        fs::write(base.join(format!("deep-{index}.txt")), &deep).unwrap();
    }
    for index in 0..120 {
        fs::write(base.join(format!("file-{index:03}.txt")), "").unwrap();
    }
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: true,
        files: vec![base.join("long.rs").into()],
        extensions: Vec::new(),
    }
}

fn editor(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
}

fn line(app: &Workbench, cx: &App) -> f32 {
    f32::from(editor(app).read(cx).line_height().unwrap())
}

/// How far an editor is scrolled, in rows across and down.
fn place(app: &Workbench, cx: &App) -> (f32, f32) {
    let offset = editor(app).read(cx).scroll_offset();
    let line = line(app, cx);
    (-f32::from(offset.x) / line, -f32::from(offset.y) / line)
}

/// How many rows lie between a line and the edges of the editor.
fn room(app: &Workbench, cx: &App, row: usize) -> (f32, f32) {
    let state = editor(app).read(cx);
    let (area, row) = (state.input_bounds(), state.row_bounds(row).unwrap());
    let line = line(app, cx);
    (
        f32::from(row.top() - area.top()) / line,
        f32::from(area.bottom() - row.bottom()) / line,
    )
}

fn near(left: f32, right: f32) -> bool {
    (left - right).abs() < 0.06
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
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, events: Vec<PlatformInput>| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    for event in events {
                        w.dispatch_event(event, cx);
                    }
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let turn = |cx: &mut AsyncApp, at, delta, alt| {
        let modifiers = Modifiers {
            alt,
            ..Default::default()
        };
        let hover = MouseMoveEvent {
            position: at,
            pressed_button: None,
            modifiers,
        };
        let event = ScrollEvent {
            position: at,
            delta,
            modifiers,
            ..Default::default()
        };
        send(
            cx,
            vec![
                PlatformInput::MouseMove(hover),
                PlatformInput::Scroll(event),
            ],
        );
    };
    let click = |cx: &mut AsyncApp, at| {
        let down = MouseDownEvent {
            position: at,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            position: at,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        };
        send(cx, vec![PlatformInput::MouseDown(down)]);
        send(cx, vec![PlatformInput::MouseUp(up)]);
        draw(cx, "");
    };
    let lines = |down: f32| ScrollDelta::Lines(point(0., -down));
    let spot = |cx: &mut AsyncApp| view.read_with(cx, place);
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("long.rs")));
    draw(cx, "");
    draw(cx, "scrolling");
    let middle = view.read_with(cx, |app, cx| editor(app).read(cx).input_bounds().center());

    // The last line can move to the top, or stays above the bottom.
    let last = LINES - 1;
    turn(cx, middle, lines(1000.), false);
    let (above, _) = view.read_with(cx, |app, cx| room(app, cx, last));
    assert!((0. ..1.).contains(&above), "{above}");
    draw(cx, "scrolling-end");
    set(cx, "editor.scrollBeyondLastLine", json!(false));
    let (_, below) = view.read_with(cx, |app, cx| room(app, cx, last));
    assert!((0.9..1.1).contains(&below), "{below}");
    draw(cx, "scrolling-end-tight");
    set(
        cx,
        "editor.scrollbar.ignoreHorizontalScrollbarInContentHeight",
        json!(true),
    );
    turn(cx, middle, lines(1000.), false);
    let (_, below) = view.read_with(cx, |app, cx| room(app, cx, last));
    assert!((-0.1..0.1).contains(&below), "{below}");
    set(cx, "editor.padding.bottom", json!(30));
    turn(cx, middle, lines(1000.), false);
    let (_, below) = view.read_with(cx, |app, cx| room(app, cx, last));
    assert!((1.9..2.1).contains(&below), "{below}");
    set(cx, "editor.padding.bottom", json!(0));
    set(cx, "editor.scrollBeyondLastLine", json!(true));

    // The space above the text.
    run(cx, "scrollEditorTop");
    let first = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            f32::from(editor(app).read(cx).row_bounds(0).unwrap().top())
        })
    };
    let top = first(cx);
    set(cx, "editor.padding.top", json!(24));
    assert_eq!(first(cx) - top, 24.);
    draw(cx, "scrolling-padding");
    set(cx, "editor.padding.top", json!(0));

    // The wheel has a speed, a faster one, and one direction.
    turn(cx, middle, lines(3.), false);
    assert!(near(spot(cx).1, 3.), "{:?}", spot(cx));
    turn(cx, middle, lines(2.), true);
    assert!(near(spot(cx).1, 13.), "{:?}", spot(cx));
    set(cx, "editor.fastScrollSensitivity", json!(2));
    turn(cx, middle, lines(1.), true);
    assert!(near(spot(cx).1, 15.), "{:?}", spot(cx));
    set(cx, "editor.mouseWheelScrollSensitivity", json!(0.5));
    turn(cx, middle, lines(-4.), false);
    assert!(near(spot(cx).1, 13.), "{:?}", spot(cx));
    set(
        cx,
        "[plaintext]",
        json!({"editor.mouseWheelScrollSensitivity": 3}),
    );
    turn(cx, middle, lines(2.), false);
    assert!(near(spot(cx).1, 14.), "{:?}", spot(cx));
    set(cx, "editor.mouseWheelScrollSensitivity", json!(1));
    let height = view.read_with(cx, line);
    let slanted = ScrollDelta::Pixels(point(px(-height), px(-3. * height)));
    turn(cx, middle, slanted, false);
    let (across, down) = spot(cx);
    assert!(near(across, 0.) && near(down, 17.), "{across} {down}");
    set(cx, "editor.scrollPredominantAxis", json!(false));
    turn(cx, middle, slanted, false);
    let (across, down) = spot(cx);
    assert!(near(across, 1.) && near(down, 20.), "{across} {down}");
    set(cx, "editor.scrollPredominantAxis", json!(true));

    // Animation takes a moment, and a second turn adds to the first one.
    set(cx, "editor.smoothScrolling", json!(true));
    turn(cx, middle, lines(10.), false);
    assert!(spot(cx).1 < 29., "{:?}", spot(cx));
    turn(cx, middle, lines(10.), false);
    // A bit too early the rest of the way would be missing.
    wait_for!(|app: &Workbench, cx: &App| (place(app, cx).1 - 40.).abs() < 0.001);
    run(cx, "scrollLineUp");
    run(cx, "scrollLineUp");
    wait_for!(|app: &Workbench, cx: &App| near(place(app, cx).1, 38.));
    // Something else that scrolls ends the animation.
    run(cx, "scrollPageDown");
    set(cx, "editor.smoothScrolling", json!(false));
    run(cx, "scrollEditorTop");
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    draw(cx, "");
    assert!(near(spot(cx).1, 0.), "{:?}", spot(cx));

    // Lines around the cursor. A click does not move the text.
    let caret = |cx: &mut AsyncApp, row: usize| {
        view.update(cx, |app, cx| {
            editor(app).clone().update(cx, |state, cx| {
                let at = state.text().line_start_offset(row);
                state.set_selections(vec![(at..at, false)], cx);
            });
        });
        draw(cx, "");
    };
    let row = |app: &Workbench, cx: &App| editor(app).read(cx).cursor_position().line as usize;
    let is_read = |_: &mut Workbench, w: &mut Window, _: &mut Context<_>| w.is_a11y_active();
    run(cx, "group.first");
    set(cx, "editor.stickyScroll.enabled", json!(false));
    for around in [0, 4] {
        set(cx, "editor.cursorSurroundingLines", json!(around));
        run(cx, "scrollEditorTop");
        caret(cx, 5);
        for _ in 0..45 {
            key(cx, "down");
        }
        draw(cx, "");
        let (at, (_, below)) = view.read_with(cx, |app, cx| {
            let at = row(app, cx);
            (at, room(app, cx, at))
        });
        assert_eq!(at, 50);
        let least = around as f32 - 1.;
        assert!(
            below > least - 0.1 && below < least.max(0.) + 1.1,
            "{around}: {below}"
        );
    }
    let near_top = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = editor(app).read(cx);
            let text = state.input_bounds().left() + state.text_origin_offset().unwrap();
            let line = px(line(app, cx));
            point(text + px(4.), state.input_bounds().top() + line * 1.5)
        })
    };
    let before = spot(cx).1;
    let at = near_top(cx);
    click(cx, at);
    assert!(near(spot(cx).1, before), "{before} {:?}", spot(cx));
    let clicked = view.read_with(cx, row);
    assert!((before as usize..before as usize + 3).contains(&clicked));
    set(cx, "editor.cursorSurroundingLinesStyle", json!("all"));
    caret(cx, 50);
    let before = spot(cx).1;
    let at = near_top(cx);
    click(cx, at);
    assert!(spot(cx).1 < before - 1., "{before} {:?}", spot(cx));
    set(cx, "editor.cursorSurroundingLinesStyle", json!("default"));
    set(cx, "editor.cursorSurroundingLines", json!(0));

    // The text follows the cursor over several frames, to the same places.
    let mut places = Vec::new();
    for smooth in [false, true] {
        set(cx, "editor.smoothScrolling", json!(smooth));
        let mut ends = Vec::new();
        for pages in [false, true] {
            run(cx, "scrollEditorTop");
            wait_for!(|app: &Workbench, cx: &App| near(place(app, cx).1, 0.));
            caret(cx, 5);
            assert!(near(spot(cx).1, 0.), "{:?}", spot(cx));
            if pages {
                for _ in 0..3 {
                    key(cx, "pagedown");
                }
                draw(cx, "");
            } else {
                caret(cx, 120);
                // With a screen reader the first frame is not drawn again.
                if !view.downgrade().update_in(cx, is_read).unwrap() {
                    assert_eq!(spot(cx).1 < 1., smooth, "{:?}", spot(cx));
                }
            }
            let end = match places.get(ends.len()) {
                Some(end) => *end,
                None => spot(cx).1,
            };
            // And then only the next one is on the way.
            draw(cx, "");
            wait_for!(|app: &Workbench, cx: &App| near(place(app, cx).1, end));
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            draw(cx, "");
            assert!(near(spot(cx).1, end), "{end} {:?}", spot(cx));
            let seen = view.read_with(cx, |app, cx| {
                let (above, below) = room(app, cx, row(app, cx));
                above > -0.1 && below > -0.1
            });
            assert!(seen, "{smooth} {pages}");
            ends.push(end);
        }
        places = ends;
    }
    // One line more is not worth an animation.
    let before = spot(cx).1;
    let last = view.read_with(cx, |app, cx| {
        let (_, below) = room(app, cx, row(app, cx));
        row(app, cx) + below.floor().max(0.) as usize
    });
    caret(cx, last);
    caret(cx, last + 1);
    let after = spot(cx).1;
    assert!(after > before && after <= before + 2., "{before} {after}");
    set(cx, "editor.smoothScrolling", json!(false));
    run(cx, "scrollEditorTop");
    caret(cx, 5);

    // A file that opens at a place far down shows it in the middle at once.
    let settings = [(false, "off"), (true, "off"), (false, "on"), (true, "on")];
    for (index, (smooth, wrap)) in settings.into_iter().enumerate() {
        set(cx, "editor.smoothScrolling", json!(smooth));
        set(cx, "editor.wordWrap", json!(wrap));
        let at = Pos {
            line: 300,
            character: 1,
        };
        let window = view.downgrade();
        window
            .update_in(cx, |app, w, cx| {
                let file = app.workspace.root.join(format!("deep-{index}.txt"));
                assert!(app.open_file(&file, Some(at), w, cx));
            })
            .unwrap();
        draw(cx, "");
        // A build for tests shows the top for one frame while it is read.
        if view.downgrade().update_in(cx, is_read).unwrap() {
            draw(cx, "");
        }
        let (above, below) = view.read_with(cx, |app, cx| room(app, cx, at.line));
        assert!((above - below).abs() <= 1.5, "{index}: {above} {below}");
        draw(cx, "");
        let still = view.read_with(cx, |app, cx| room(app, cx, at.line));
        assert_eq!(still, (above, below));
        // A place on the same page leaves the text where it is.
        let next = Pos { line: 302, ..at };
        window
            .update_in(cx, |app, w, cx| {
                let file = app.workspace.root.join(format!("deep-{index}.txt"));
                assert!(app.open_file(&file, Some(next), w, cx));
            })
            .unwrap();
        draw(cx, "");
        let still = view.read_with(cx, |app, cx| room(app, cx, at.line));
        assert_eq!(still, (above, below));
        run(cx, "close");
    }
    set(cx, "editor.smoothScrolling", json!(false));
    set(cx, "editor.wordWrap", json!("off"));

    // A click below the slider jumps there or goes one page on.
    set(cx, "editor.scrollbar.vertical", json!("visible"));
    set(cx, "editor.scrollbar.horizontal", json!("visible"));
    set(cx, "editor.scrollbar.verticalScrollbarSize", json!(30));
    run(cx, "scrollEditorTop");
    // A bar grows to a new width over several frames.
    cx.background_executor()
        .timer(Duration::from_millis(400))
        .await;
    draw(cx, "scrolling-bars");
    let (track, page) = view.read_with(cx, |app, cx| {
        let area = editor(app).read(cx).input_bounds();
        let at = point(area.right() - px(6.), area.top() + area.size.height * 0.7);
        (at, f32::from(area.size.height) / line(app, cx))
    });
    click(cx, track);
    let jumped = spot(cx).1;
    assert!(jumped > page * 2., "{jumped} {page}");
    set(cx, "editor.scrollbar.scrollByPage", json!(true));
    run(cx, "scrollEditorTop");
    click(cx, track);
    assert!(near(spot(cx).1, page), "{page} {:?}", spot(cx));
    set(cx, "editor.scrollbar.vertical", json!("hidden"));
    set(cx, "editor.overviewRulerBorder", json!(false));
    set(cx, "editor.hideCursorInOverviewRuler", json!(true));
    run(cx, "scrollEditorTop");
    click(cx, track);
    assert!(near(spot(cx).1, 0.));
    draw(cx, "scrolling-no-bar");

    // Lists and terminals have settings of their own.
    run(cx, "explorer");
    let tree = |app: &Workbench| {
        let handle = &app.tree_scroll.0.borrow().base_handle;
        (-f32::from(handle.offset().y), handle.bounds().center())
    };
    let (_, list) = view.read_with(cx, |app, _| tree(app));
    // It shows the open file, which is the last one.
    turn(cx, list, lines(-1000.), false);
    turn(cx, list, lines(2.), false);
    let (one, _) = view.read_with(cx, |app, _| tree(app));
    assert!(one > 10., "{one}");
    set(cx, "workbench.list.mouseWheelScrollSensitivity", json!(3));
    turn(cx, list, lines(2.), false);
    let (four, _) = view.read_with(cx, |app, _| tree(app));
    assert!((four - one * 4.).abs() < 2., "{one} {four}");
    turn(cx, middle, lines(2.), false);
    assert!(near(spot(cx).1, 2.), "{:?}", spot(cx));

    // A comparison scrolls like an editor and not like a list.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let long = app.active_path().unwrap().to_owned();
            app.compare_files(long.with_file_name("file-000.txt"), long, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| matches!(app.front_tab(), Some(Tab::Diff(..))));
    draw(cx, "");
    draw(cx, "");
    let compared = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let text = app.front_tab().unwrap().texts().next().unwrap();
            -f32::from(app.pane_of(&text.editor).unwrap().scrolled().1.y)
        })
    };
    turn(cx, middle, lines(-1000.), false);
    turn(cx, middle, lines(1.), false);
    let one = compared(cx);
    assert!(one > 10., "{one}");
    set(cx, "editor.mouseWheelScrollSensitivity", json!(4));
    turn(cx, middle, lines(1.), false);
    let five = compared(cx);
    assert!((five - one * 5.).abs() < 2., "{one} {five}");
    set(cx, "editor.mouseWheelScrollSensitivity", json!(1));
    draw(cx, "scrolling-comparison");
    run(cx, "close");

    run(cx, "terminalNew");
    wait_for!(
        |app: &Workbench, cx: &App| app.active_terminal().is_some_and(|term| !term
            .read(cx)
            .contents()
            .trim()
            .is_empty())
    );
    let inside = view.update(cx, |app, cx| {
        let terminal = app.active_terminal().unwrap().read(cx);
        terminal.print(&"line\r\n".repeat(150));
        terminal.area().center()
    });
    let scrolled = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            app.active_terminal().unwrap().read(cx).scrolled()
        })
    };
    draw(cx, "");
    turn(cx, inside, lines(-3.), false);
    assert_eq!(scrolled(cx), 3);
    turn(cx, inside, lines(-2.), true);
    assert_eq!(scrolled(cx), 13);
    set(
        cx,
        "terminal.integrated.mouseWheelScrollSensitivity",
        json!(2),
    );
    set(cx, "terminal.integrated.smoothScrolling", json!(true));
    turn(cx, inside, lines(-4.), false);
    assert!(scrolled(cx) < 21);
    wait_for!(|app: &Workbench, cx: &App| {
        app.active_terminal().unwrap().read(cx).scrolled() == 21
    });

    // A separate window scrolls by the same settings.
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    set(cx, "editor.mouseWheelScrollSensitivity", json!(4));
    let offset = window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let at = input.read(cx).input_bounds().center();
            let offset = f32::from(input.read(cx).scroll_offset().y);
            w.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position: at,
                    delta: lines(1.),
                    ..Default::default()
                }),
                cx,
            );
            offset
        })
        .unwrap();
    let moved = window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let state = input.read(cx);
            (offset - f32::from(state.scroll_offset().y)) / f32::from(state.line_height().unwrap())
        })
        .unwrap();
    assert!(near(moved, 4.), "{moved}");

    println!(
        "Verified scrolling speed, direction and animation, space around text and cursor, and scroll bars in editors, comparisons, lists and terminals."
    );
}
