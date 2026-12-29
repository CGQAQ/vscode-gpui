//! Long lists while debugging: parts of a hundred values, thousands of values
//! without parts, and an object that is inside of itself.
use super::{debug::values::Pane, *};
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point,
};
use host::debug::Status;

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = breakpoints_probe::launch(root);
    let base = root.with_file_name("counting");
    let long = json!({"variablesReference":2,"namedVariables":1,"indexedVariables":2500,"value":"(2500) […]"});
    let configuration = json!({
        "name":"Lists", "type":"session", "request":"launch",
        "program":base.join("demo.counter"), "stops":true,
        "scopes":{"Locals":{"variablesReference":1}},
        "lists":{
            "1":{"names":["long","me","plain"], "of":{
                "long":long, "me":{"variablesReference":3,"value":"{…}"},
                "plain":{"variablesReference":4,"value":"{…}"},
            }},
            "2":{"names":["length"]},
            "3":{"names":["me"],"of":{"me":{"variablesReference":3,"value":"{…}"}}},
            "4":{"count":3000},
        },
        "inside":{"long":long, "plain":{"variablesReference":4}},
    });
    let file = base.join(".vscode/launch.json");
    let text = json!({"configurations":[configuration]});
    fs::write(file, format!("{text:#}\n")).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/debug-session");
    launch.extensions.push(tests);
    launch
}

fn rows(app: &Workbench) -> Vec<String> {
    let rows = app.debug.shown_values(Pane::Variables).into_iter();
    rows.map(|row| row.trail.join(".")).collect()
}

fn chosen(app: &Workbench) -> String {
    let chosen = app.debug.tree(Pane::Variables).list.chosen.as_ref();
    chosen.map(|trail| trail.join(".")).unwrap_or_default()
}

/// The values below the last line of the console.
fn inside(app: &Workbench) -> Vec<String> {
    let line = app.repl.output().back().unwrap();
    let rows = (1..).map_while(|row| line.inside(row));
    rows.map(|row| row.item.name.clone()).collect()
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
    let at = |cx: &mut AsyncApp| view.read_with(cx, |app, _| chosen(app));
    // Where the chosen row is, and whether all of it is in sight.
    let place = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let list = &app.debug.tree(Pane::Variables).list;
            let (row, area) = (list.place.get().unwrap(), app.debug.scroll.bounds());
            let is_in_sight =
                row.top() > area.top() - px(1.) && row.bottom() < area.bottom() + px(1.);
            assert!(is_in_sight, "{row:?} in {area:?}");
            row
        })
    };

    draw(cx, "");
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| rows(app).len() == 4);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("workbench.debug.action.focusVariablesView"), w, cx);
        })
        .unwrap();
    draw(cx, "");

    // The debugger says how many values there are. They come in parts.
    press(cx, "down");
    assert_eq!(at(cx), "Locals.long");
    press(cx, "right");
    wait_for!(|app: &Workbench, _: &App| rows(app).len() == 4 + 26);
    for _ in 0..3 {
        press(cx, "down");
    }
    assert_eq!(at(cx), "Locals.long.[100..199]");
    press(cx, "right");
    wait_for!(|app: &Workbench, _: &App| rows(app).len() == 4 + 26 + 100);
    press(cx, "right");
    assert_eq!(at(cx), "Locals.long.[100..199].100");
    draw(cx, "debug-lists-parts");
    press(cx, "left");
    press(cx, "left");
    assert_eq!(view.read_with(cx, |app, _| rows(app).len()), 4 + 26);
    press(cx, "left");
    press(cx, "left");

    // An object that is inside of itself opens one step at a time.
    press(cx, "down");
    assert_eq!(at(cx), "Locals.me");
    press(cx, "right");
    wait_for!(|app: &Workbench, _: &App| rows(app).len() == 5);
    for count in 6..18 {
        press(cx, "right");
        press(cx, "right");
        assert_eq!(view.read_with(cx, |app, _| rows(app).len()), count);
    }
    press(cx, "home");
    press(cx, "down");
    press(cx, "down");
    press(cx, "left");
    assert_eq!(view.read_with(cx, |app, _| rows(app).len()), 4);

    // Thousands of values without parts. The keys and the pointer reach all.
    press(cx, "end");
    assert_eq!(at(cx), "Locals.plain");
    press(cx, "right");
    wait_for!(|app: &Workbench, _: &App| rows(app).len() == 3004);
    press(cx, "end");
    draw(cx, "");
    assert_eq!(at(cx), "Locals.plain.2999");
    let row = place(cx);
    draw(cx, "debug-lists-end");
    let above = row.center() - point(px(0.), row.size.height * 2.);
    handle
        .update(cx, |_, w, cx| {
            let down = MouseDownEvent {
                button: MouseButton::Left,
                position: above,
                click_count: 1,
                ..Default::default()
            };
            w.dispatch_event(PlatformInput::MouseDown(down), cx);
            let up = MouseUpEvent {
                button: MouseButton::Left,
                position: above,
                click_count: 1,
                ..Default::default()
            };
            w.dispatch_event(PlatformInput::MouseUp(up), cx);
        })
        .unwrap();
    draw(cx, "");
    assert_eq!(at(cx), "Locals.plain.2997");
    press(cx, "home");
    draw(cx, "");
    place(cx);

    // The same in the console.
    for (word, count) in [("long", 26), ("plain", 3000)] {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.evaluate_in_console(word, w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| {
            let line = app.repl.output().back();
            line.is_some_and(|line| line.tree.is_some() && !line.is_open().unwrap())
        });
        view.update(cx, |app, cx| {
            let last = app.repl.rows().unwrap().keys().last().unwrap();
            app.toggle_console_row(last, cx);
        });
        wait_for!(|app: &Workbench, _: &App| inside(app).len() == count);
        draw(cx, &format!("debug-lists-console-{word}"));
    }

    // A debugger tells about long work. Short work only moves the bar of the view.
    let say = |cx: &mut AsyncApp, event: &str, body: Value| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"session.say","args":[event, body]}));
        });
    };
    let work = |place: host::ProgressPlace| {
        move |app: &Workbench, _: &App| {
            let found = app.progress.values().find(|work| work.place == place);
            let percent = (place == host::ProgressPlace::Notification).then_some(40.);
            found.is_some_and(|work| work.percent == percent)
        }
    };
    say(
        cx,
        "progressStart",
        json!({"progressId":"symbols","title":"Reading symbols","percentage":40,"message":"demo.counter","cancellable":true}),
    );
    wait_for!(work(host::ProgressPlace::View));
    wait_for!(work(host::ProgressPlace::Notification));
    draw(cx, "debug-lists-progress");
    say(cx, "progressEnd", json!({"progressId":"symbols"}));
    wait_for!(|app: &Workbench, _: &App| app.progress.is_empty());

    key(cx, "shift-f5");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    println!(
        "Verified long lists of values in parts and without, an object inside of itself, the same lists in the console, and the progress of a debugger."
    );
}
