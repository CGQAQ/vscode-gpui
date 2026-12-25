//! The lines of the Debug Console: some that grow, repeat and fold, copies, a
//! filter, a search, long ones, suggestions, and a view that stays in place.
use super::*;
use gpui::{AsyncApp, MouseButton, MouseDownEvent, PlatformInput, point};
use host::debug::Status;

pub(super) fn launch(root: &Path) -> Launch {
    let launch = debug_session_probe::launch(root);
    let base = root.with_file_name("counting");
    let text = json!({"configurations":[
        {"name":"Printer","type":"session","request":"launch","program":base.join("demo.counter"),
            "stops":true,"can":{"supportsCompletionsRequest":true},
            "answers":{},"completions":[{"label":"total","type":"variable","start":0,"length":2}]},
    ]});
    fs::write(base.join(".vscode/launch.json"), format!("{text:#}\n")).unwrap();
    launch
}

/// The text of the rows on the screen, with a number for one that repeats.
fn shown(app: &Workbench) -> Vec<String> {
    let keys: Vec<_> = app.repl.rows().unwrap().keys().collect();
    keys.into_iter()
        .map(|(id, row)| match app.repl.line(id).unwrap() {
            line if row > 0 => line.inside(row).unwrap().item.said(),
            line if line.count > 1 => format!("{} ×{}", line.text, line.count),
            line => line.text.to_string(),
        })
        .collect()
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
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for id in keys {
            key(cx, id);
        }
        draw(cx, "");
    };
    let print = |cx: &mut AsyncApp, bodies: Vec<Value>| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"session.print","args":bodies}));
        });
    };
    let text = |text: &str| json!({"output":text,"category":"stdout"});
    let rows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| shown(app));
    let ends = |line: &'static str| {
        move |app: &Workbench, _: &App| app.repl.output().back().is_some_and(|l| l == line)
    };
    let typed = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| app.repl.input.read(cx).value().to_string())
    };
    let place = |cx: &mut AsyncApp, index: usize| {
        view.read_with(cx, |app, _| {
            app.repl
                .rows()
                .unwrap()
                .list
                .bounds_for_item(index)
                .unwrap()
        })
    };
    let mouse = |cx: &mut AsyncApp, at: gpui::Point<gpui::Pixels>, scroll: Option<(f32, f32)>| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    let button = MouseButton::Left;
                    let event = gpui::MouseMoveEvent {
                        position: at,
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseMove(event), cx);
                    if let Some((x, y)) = scroll {
                        let event = gpui::ScrollEvent {
                            position: at,
                            delta: gpui::ScrollDelta::Lines(point(x, y)),
                            ..Default::default()
                        };
                        w.dispatch_event(PlatformInput::Scroll(event), cx);
                        return;
                    }
                    let down = MouseDownEvent {
                        button,
                        position: at,
                        click_count: 1,
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseDown(down), cx);
                    let up = gpui::MouseUpEvent {
                        button,
                        position: at,
                        click_count: 1,
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseUp(up), cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };

    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| app.choices.iter().any(|item| item.title == "Printer"));
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.status == Status::Paused && app.repl.enabled()
    });
    command(cx, "debug.evaluate");

    // A line grows until it ends, and one that repeats is there once.
    let long = "word ".repeat(80);
    let mut bodies: Vec<_> = ["Loading", ".", ".", ".\n"].into_iter().map(text).collect();
    bodies.extend((0..4).map(|_| text("tick\n")));
    bodies.push(json!({"group":"start","output":"Requests\n"}));
    bodies.push(text("GET /cats 200\nGET /dogs 404\n"));
    bodies.push(json!({"group":"startCollapsed","output":"Headers\n"}));
    bodies.extend([
        text("accept: all\n"),
        json!({"group":"end"}),
        json!({"group":"end"}),
    ]);
    bodies.extend([text(&format!("{long}\n")), text("ready\n")]);
    print(cx, bodies);
    wait_for!(ends("ready"));
    draw(cx, "debug-lines");
    let long = long.as_str();
    let all = [
        "Loading...",
        "tick ×4",
        "Requests",
        "GET /cats 200",
        "GET /dogs 404",
        "Headers",
        long,
        "ready",
    ];
    assert_eq!(rows(cx), all);
    let tall = place(cx, 6).size.height;
    assert!(tall > place(cx, 7).size.height * 1.5);

    // Rows are chosen with the mouse and keys, and copied.
    let row = place(cx, 3);
    mouse(cx, row.origin + point(px(60.), row.size.height / 2.), None);
    press(cx, &["shift-down", "cmd-c"]);
    let copied = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| app.clipboard_text(cx));
    assert_eq!(copied(cx).as_deref(), Some("GET /cats 200\nGET /dogs 404"));
    // So do Shift and a click, and the mouse with its button held.
    let choose = |cx: &mut AsyncApp, from: usize, to: usize, drags: bool| {
        let at = [from, to].map(|index| place(cx, index).origin + point(px(90.), px(5.)));
        mouse(cx, at[0], None);
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    let down = |position, shift| {
                        PlatformInput::MouseDown(MouseDownEvent {
                            button: MouseButton::Left,
                            position,
                            click_count: 1,
                            modifiers: gpui::Modifiers {
                                shift,
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                    };
                    let (first, shift) = if drags { (at[0], false) } else { (at[1], true) };
                    w.dispatch_event(down(first, shift), cx);
                    let pressed_button = drags.then_some(MouseButton::Left);
                    let event = gpui::MouseMoveEvent {
                        position: at[1],
                        pressed_button,
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseMove(event), cx);
                    let up = gpui::MouseUpEvent {
                        button: MouseButton::Left,
                        position: at[1],
                        click_count: 1,
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseUp(up), cx);
                });
            })
            .unwrap();
        draw(cx, "");
        view.read_with(cx, |app, _| app.repl.visible_text(true))
    };
    let ticks = "tick\ntick\ntick\ntick";
    let three = format!("{ticks}\nRequests\nGET /cats 200");
    assert_eq!(choose(cx, 1, 3, false), three);
    assert_eq!(choose(cx, 4, 3, true), "GET /cats 200\nGET /dogs 404");
    press(cx, &["down", "down", "right"]);
    assert_eq!(rows(cx)[6], "accept: all");
    for count in [8, 9] {
        let row = place(cx, 5);
        mouse(cx, row.origin + point(px(80.), row.size.height / 2.), None);
        assert_eq!(rows(cx).len(), count);
    }
    command(cx, "debug.collapseRepl");
    assert_eq!(
        rows(cx),
        ["Loading...", "tick ×4", "Requests", long, "ready"]
    );
    command(cx, "debug.copyConsole");
    let copy = copied(cx).unwrap();
    assert!(copy.starts_with(&format!("Loading...\n{ticks}\nRequests\nword")));
    assert!(copy.ends_with("\nready"));

    // The filter leaves lines out, and Escape brings them back.
    press(cx, &["escape", "cmd-f"]);
    press(cx, &["t", "i", "c", "k"]);
    assert_eq!(rows(cx), ["tick ×4"]);
    let counts = view.read_with(cx, |app, _| app.repl.filter_counts());
    assert_eq!(counts, Some((1, 5)));
    draw(cx, "debug-lines-filter");
    press(cx, &["escape"]);
    assert_eq!(rows(cx).len(), 5);
    press(cx, &["escape", "x"]);
    assert_eq!(typed(cx), "x");
    press(cx, &["backspace"]);

    // The search goes from one line to the next and starts again.
    press(cx, &["cmd-alt-f", "r", "e"]);
    let found = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.repl.found().unwrap());
    assert_eq!(found(cx), (Some(0), 2));
    press(cx, &["enter"]);
    assert_eq!(found(cx), (Some(1), 2));
    draw(cx, "debug-lines-find");
    press(cx, &["enter"]);
    assert_eq!(found(cx), (Some(0), 2));
    press(cx, &["escape"]);
    view.read_with(cx, |app, _| assert!(!app.repl.is_finding));
    press(cx, &["f3"]);
    view.read_with(cx, |app, _| assert!(app.repl.is_finding));
    press(cx, &["escape"]);

    // Long lines go on to the right without wrapping.
    set(cx, "debug.console.wordWrap", json!(false));
    let row = place(cx, 3);
    assert!(row.size.height < tall / 1.5);
    mouse(cx, row.origin + point(px(60.), px(5.)), Some((-9., 0.)));
    assert!(place(cx, 3).origin.x < row.origin.x);
    draw(cx, "debug-lines-wide");
    set(cx, "debug.console.wordWrap", json!(true));

    // What was typed before is suggested. Enter evaluates what is there.
    press(cx, &["t", "o", "p", "enter"]);
    wait_for!(ends("top"));
    press(cx, &["t", "o"]);
    let items = |app: &Workbench| {
        let menu = app.repl.menu.as_ref();
        let items = menu.map(|menu| menu.items.iter().map(|item| item.label.clone()));
        items.map(Iterator::collect::<Vec<_>>).unwrap_or_default()
    };
    wait_for!(|app: &Workbench, _: &App| items(app) == ["total", "top"]);
    draw(cx, "debug-lines-suggestions");
    press(cx, &["enter"]);
    wait_for!(ends("to"));
    set(cx, "debug.console.acceptSuggestionOnEnter", json!("on"));
    press(cx, &["t", "o"]);
    wait_for!(
        |app: &Workbench, _: &App| items(app) == ["total", "to", "top"]
            || items(app) == ["total", "top"]
    );
    press(cx, &["enter"]);
    assert_eq!(typed(cx), "total");
    set(cx, "debug.console.historySuggestions", json!(false));
    press(cx, &["cmd-a", "t", "o"]);
    wait_for!(|app: &Workbench, _: &App| items(app) == ["total"]);
    press(cx, &["escape"]);
    cx.update(|cx| clipboard::put(gpui::ClipboardItem::new_string("p + 1".into()), cx));
    command(cx, "debug.replPaste");
    assert_eq!(typed(cx), "top + 1");
    command(cx, "repl.action.acceptInput");
    wait_for!(ends("top + 1"));

    // New lines move the view only while it shows the end.
    let many = |from: usize| {
        let lines = (from..from + 300).map(|n| format!("line {n}\n"));
        text(&lines.collect::<String>())
    };
    print(cx, vec![many(0)]);
    wait_for!(ends("line 299"));
    draw(cx, "");
    let top = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rows = app.repl.rows().unwrap();
            let top = rows.list.logical_scroll_top().item_ix;
            (rows.key(top), rows.list.is_following_tail())
        })
    };
    let (end, follows) = top(cx);
    assert!(follows);
    let middle = view.read_with(cx, |app, _| {
        app.repl.rows().unwrap().list.viewport_bounds().center()
    });
    mouse(cx, middle, Some((0., 9.)));
    let (above, follows) = top(cx);
    assert!(!follows && above < end, "{above:?} {end:?}");
    set(cx, "debug.console.maximumLines", json!(500));
    print(cx, vec![many(300)]);
    wait_for!(ends("line 599"));
    draw(cx, "");
    assert_eq!(top(cx), (above, false));
    assert_eq!(view.read_with(cx, |app, _| app.repl.output().len()), 500);
    draw(cx, "debug-lines-place");
    set(cx, "debug.console.collapseIdenticalLines", json!(false));
    print(cx, vec![text("tock\ntock\n")]);
    wait_for!(ends("tock"));
    assert_eq!(rows(cx)[498..], ["tock", "tock"]);
    press(cx, &["shift-f5"]);
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    draw(cx, "");
    assert_eq!(rows(cx).len(), 500);
    println!(
        "Verified console lines that grow, repeat and fold, copies, a filter, a search, long lines, suggestions, and a view that stays in place."
    );
}
