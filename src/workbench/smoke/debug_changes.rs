//! Values while a program goes on: marks for the ones that have changed, links
//! to files and to the place of a function, and the colors of the debugger.
use super::{debug::values::Pane, *};
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput,
    point,
};
use host::debug::{Status, Variable};

/// The values at one stop.
fn values(root: &Path, count: u32) -> Value {
    let file = root.with_file_name("counting").join("words.txt");
    json!({
        "1":{"names":["box","count","file","run","shade","same","[[Prototype]]"], "of":{
            "box":{"variablesReference":2 + count,"value":"{…}"},
            "count":{"value":count.to_string(),"type":"number"},
            "file":{"value":format!("\"{}:2\"", file.display())},
            "run":{"value":"ƒ run() { return this.count + 1; }","valueLocationReference":8},
            "shade":{"value":format!("\u{1b}[31mred {count}\u{1b}[0m and \u{1b}[1;32mgreen\u{1b}[0m")},
            "same":{"value":"true"},
            "[[Prototype]]":{"value":"Object","presentationHint":{"visibility":"internal"}},
        }},
        (2 + count).to_string():{"names":["width","height"],"of":{
            "width":{"value":(count * 10).to_string()}, "height":{"value":"4"},
        }},
    })
}

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = breakpoints_probe::launch(root);
    let base = root.with_file_name("counting");
    let configuration = json!({
        "name":"Changes", "type":"session", "request":"launch",
        "program":base.join("demo.counter"), "stops":true,
        "can":{"supportsANSIStyling":true},
        "scopes":{"Locals":{"variablesReference":1}},
        "lists":values(root, 1),
        "inside":{"run":{"result":"ƒ run()","valueLocationReference":8}, "count":{"result":"1"}},
        "places":{"8":{"source":{"path":base.join("demo.counter")},"line":4,"column":3}},
    });
    let file = base.join(".vscode/launch.json");
    let text = json!({"configurations":[configuration]});
    fs::write(file, format!("{text:#}\n")).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/debug-session");
    launch.extensions.push(tests);
    launch
}

fn found<'a>(app: &'a Workbench, name: &str) -> Option<&'a Variable> {
    let rows = app.debug.value_rows(Pane::Variables).into_iter();
    let mut rows = rows.filter(|row| row.item.name == name);
    rows.next().map(|row| row.item)
}

/// The names of the values with a mark.
fn changed(app: &Workbench) -> Vec<&str> {
    let rows = app.debug.value_rows(Pane::Variables).into_iter();
    let rows = rows.filter(|row| row.item.changed);
    rows.map(|row| row.item.name.as_str()).collect()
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
    let press = |cx: &mut AsyncApp, id: &'static str| {
        key(cx, id);
        draw(cx, "");
    };
    let shows = |app: &Workbench, name: &str, value: &str| {
        found(app, name).is_some_and(|item| item.value == value)
    };
    let step = |cx: &mut AsyncApp, count: u32| {
        let lists = values(root, count);
        let watched = json!({
            "run":{"result":"ƒ run()","valueLocationReference":8}, "count":{"result":count.to_string()},
        });
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"session.become",
                "args":[{"lists":lists,"inside":watched}]}));
        });
    };
    let line = |app: &Workbench, cx: &App| {
        let editor = app.tabs.get(app.active)?.source_editor()?;
        Some(editor.read(cx).cursor_position().line)
    };
    let opened = |app: &Workbench, cx: &App, name: &str, at: u32| {
        let path = app.active_path();
        path.is_some_and(|path| path.ends_with(name)) && line(app, cx) == Some(at)
    };

    draw(cx, "");
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| shows(app, "count", "1"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.add_watch("count", cx);
            app.command(&Cmd("workbench.debug.action.focusVariablesView"), w, cx);
        })
        .unwrap();
    draw(cx, "");
    press(cx, "down");
    press(cx, "right");
    wait_for!(|app: &Workbench, _: &App| shows(app, "width", "10"));
    view.read_with(cx, |app, _| {
        assert_eq!(changed(app), Vec::<&str>::new());
        // Escape sequences are only for the eyes.
        let shade = found(app, "shade").unwrap();
        assert_eq!(shade.value, "red 1 and green");
        assert!(shade.raw.is_some());
        assert!(found(app, "[[Prototype]]").unwrap().quiet);
    });

    // The program goes on. An open value stays open, and has marks too.
    step(cx, 2);
    wait_for!(|app: &Workbench, _: &App| shows(app, "width", "20"));
    wait_for!(|app: &Workbench, _: &App| app.debug.watches[0].value == "2");
    view.read_with(cx, |app, _| {
        assert_eq!(changed(app), ["width", "count", "shade"]);
        assert!(app.debug.watches[0].changed);
    });
    let shines = cx.background_executor().timer(Duration::from_millis(1200));
    shines.await;
    draw(cx, "debug-changes");
    // The next time only what has changed since.
    step(cx, 2);
    wait_for!(|app: &Workbench, _: &App| shows(app, "width", "20") && changed(app).is_empty());

    // A value of a function leads to its lines, with the key for links. The
    // editor has the keyboard after a stop and after a link.
    let focus = |cx: &mut AsyncApp| {
        let command = Cmd("workbench.debug.action.focusVariablesView");
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&command, w, cx))
            .unwrap();
        draw(cx, "");
    };
    focus(cx);
    press(cx, "end");
    for (name, steps, file, at) in [("run", 3, "demo.counter", 3), ("file", 1, "words.txt", 1)] {
        focus(cx);
        for _ in 0..steps {
            press(cx, "up");
        }
        let spot = view.read_with(cx, |app, _| {
            let list = &app.debug.tree(Pane::Variables).list;
            assert_eq!(list.chosen.as_ref().unwrap().last().unwrap(), name);
            let row = list.place.get().unwrap();
            point(row.left() + px(110.), row.center().y)
        });
        let click = |cx: &mut AsyncApp, modifiers: Modifiers| {
            handle
                .update(cx, |_, w, cx| {
                    let down = MouseDownEvent {
                        button: MouseButton::Left,
                        position: spot,
                        modifiers,
                        click_count: 1,
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseDown(down), cx);
                    let up = MouseUpEvent {
                        button: MouseButton::Left,
                        position: spot,
                        modifiers,
                        click_count: 1,
                    };
                    w.dispatch_event(PlatformInput::MouseUp(up), cx);
                })
                .unwrap();
            draw(cx, "");
        };
        click(cx, Modifiers::default());
        assert!(!view.read_with(cx, |app, cx| opened(app, cx, file, at)));
        let link = cx.update(|cx| Modifiers::secondary_key(cx));
        click(cx, link);
        wait_for!(|app: &Workbench, cx: &App| opened(app, cx, file, at));
    }
    draw(cx, "debug-changes-file");

    // Also in the console.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.evaluate_in_console("run", w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let line = app.repl.output().back();
        line.is_some_and(|line| line.text == "ƒ run()")
    });
    draw(cx, "debug-changes-console");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let links = app.repl.output().back().unwrap().links.get().unwrap();
            assert_eq!(links.len(), 1);
            let target = links[0].1.clone();
            app.open_debug_link(&target, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| opened(app, cx, "demo.counter", 3));

    key(cx, "shift-f5");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    println!(
        "Verified values of a program that goes on: marks for changes, links to files and functions, colors, and quiet names."
    );
}
