//! The hover of a value while the program is paused: a list with what is inside
//! of it, simple values, and the hover of the language while Alt is down.
use super::{debug::values::Pane, *};
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, ModifiersChangedEvent, MouseMoveEvent, PlatformInput,
    point,
};
use host::debug::Status;

const TEXT: &str = "box text shade none\n";

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = breakpoints_probe::launch(root);
    let base = root.with_file_name("counting");
    fs::write(base.join("words.txt"), TEXT.to_owned() + &"\n".repeat(12)).unwrap();
    let sides: Vec<_> = (1..=30).map(|side| format!("side{side}")).collect();
    let configuration = json!({
        "name":"Hover", "type":"session", "request":"launch",
        "program":base.join("demo.counter"), "stops":true,
        "can":{"supportsANSIStyling":true, "supportsEvaluateForHovers":true},
        "frames":[{"id":1, "name":"main", "line":1, "column":1, "source":{"path":base.join("words.txt")}}],
        "scopes":{"Locals":{"variablesReference":1}},
        "lists":{
            "1":{"names":["box"], "of":{"box":{"variablesReference":2, "value":"Box {…}"}}},
            "2":{"names":["name","sides"], "of":{
                "name":{"value":"\"A box\"", "evaluateName":"box.name"},
                "sides":{"value":"(30) […]", "variablesReference":3},
            }},
            "3":{"names":sides},
        },
        "inside":{
            "box":{"result":"Box {name: \"A box\", sides: Array(30)}", "variablesReference":2},
            "text":{"result":"\"Only a text with ``` in it\""},
            "shade":{"result":"\u{1b}[31mred\u{1b}[0m and https://example.org/"},
        },
        "unknown":["none"],
    });
    let file = base.join(".vscode/launch.json");
    let text = json!({"configurations":[configuration]});
    fs::write(file, format!("{text:#}\n")).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/debug-session");
    launch.extensions.push(tests);
    launch
}

fn names(app: &Workbench) -> Vec<&str> {
    let rows = app.debug.value_rows(Pane::Hover).into_iter();
    rows.map(|row| row.item.name.as_str()).collect()
}

/// What the hover shows instead of the text of the language.
fn value(app: &Workbench) -> Option<&str> {
    let item = app.hovers.card.as_ref()?.value()?;
    Some(item.value.as_str())
}

fn says(app: &Workbench, text: &str) -> bool {
    value(app).is_none() && hovers_probe::says(app) == [text]
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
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
    let press = |cx: &mut AsyncApp, id: &'static str| {
        key(cx, id);
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(event, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    // The middle of a letter in the first line.
    let mouse = |cx: &mut AsyncApp, character: usize| {
        draw(cx, "");
        let position = view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].source_editor().unwrap().read(cx);
            let bounds = editor.range_to_bounds(&(character..character + 1)).unwrap();
            let height = editor.line_height().unwrap();
            point(bounds.center().x, bounds.top() + height / 2.)
        });
        let event = MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: Modifiers::default(),
        };
        send(cx, PlatformInput::MouseMove(event));
    };
    let hold = |cx: &mut AsyncApp, modifiers: Modifiers| {
        let event = ModifiersChangedEvent {
            modifiers,
            capslock: Default::default(),
        };
        send(cx, PlatformInput::ModifiersChanged(event));
    };

    draw(cx, "");
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| !app.debug.value_rows(Pane::Variables).is_empty());
    wait_for!(|app: &Workbench, _: &App| {
        app.active_path()
            .is_some_and(|path| path.ends_with("words.txt"))
    });

    // An object is a list. What is inside of it opens there too.
    mouse(cx, 1);
    wait_for!(|app: &Workbench, _: &App| names(app) == ["name", "sides"]);
    draw(cx, "debug-hover-list");
    let show = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.native_command("editor.debug.action.showDebugHover", &Value::Null, w, cx)
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    show(cx);
    let focused = |cx: &mut AsyncApp| {
        handle
            .update(cx, |_, w, cx| view.read(cx).values_focused(Pane::Hover, w))
            .unwrap()
    };
    assert!(focused(cx));
    press(cx, "down");
    press(cx, "down");
    press(cx, "right");
    wait_for!(|app: &Workbench, _: &App| names(app).len() == 32);
    press(cx, "end");
    draw(cx, "debug-hover-open");
    view.read_with(cx, |app, _| {
        let chosen = app.debug.tree(Pane::Hover).list.chosen.as_ref();
        assert_eq!(chosen.unwrap().join("."), "sides.side30");
        // The list has scrolled to the row.
        let (row, area) = (&app.debug.hover.list.place, &app.debug.hover_scroll);
        let (row, area) = (row.get().unwrap(), area.bounds());
        assert!(row.top() >= area.top() && row.bottom() <= area.bottom() + px(1.));
        // The lists of the view are as before.
        assert_eq!(app.debug.value_rows(Pane::Variables).len(), 2);
    });
    press(cx, "home");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("debug.addToWatchExpressions"), w, cx)
        })
        .unwrap();
    assert!(view.read_with(cx, |app, _| {
        app.debug.watches.iter().any(|row| row.name == "box.name")
    }));
    assert!(focused(cx));
    press(cx, "escape");
    view.read_with(cx, |app, _| {
        assert!(app.hovers.card.is_none() && names(app).is_empty())
    });
    assert!(!focused(cx));

    // A simple value stands alone, as it is.
    mouse(cx, 5);
    let text = "\"Only a text with ``` in it\"";
    wait_for!(|app: &Workbench, _: &App| value(app) == Some(text));
    draw(cx, "debug-hover-text");

    // While Alt is down, the language has the word.
    hold(cx, Modifiers::alt());
    wait_for!(|app: &Workbench, _: &App| says(app, "The word text"));
    draw(cx, "debug-hover-alt");
    hold(cx, Modifiers::default());
    assert!(view.read_with(cx, |app, _| app.hovers.card.is_none()));
    mouse(cx, 10);
    wait_for!(|app: &Workbench, _: &App| value(app) == Some("red and https://example.org/"));
    draw(cx, "debug-hover-shade");

    // The debugger knows nothing, so the language has the word.
    mouse(cx, 16);
    wait_for!(|app: &Workbench, _: &App| says(app, "The word none"));

    key(cx, "shift-f5");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    println!(
        "Verified the hover of a paused program: a list that opens, simple values, colors, and the language with Alt."
    );
}
