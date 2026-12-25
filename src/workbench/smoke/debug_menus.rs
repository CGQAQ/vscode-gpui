//! Menus and buttons in the views of the debugger: threads that wait on their
//! own, programs side by side, what can end them, values, breakpoints and the
//! console.
use super::{debug::values::Pane, *};
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, point,
};
use host::debug::Status;
use menu_key_probe::{items, opened};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("menus");
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let counter = here.join("examples/counter-debug");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let program = base.join("demo.counter");
    fs::copy(counter.join("demo.counter"), &program).unwrap();
    let can = json!({"supportTerminateDebuggee":true, "supportSuspendDebuggee":true});
    let text = json!({"configurations":[
        {"name":"Threads", "type":"threaded", "request":"launch", "frameControl":true},
        {"name":"Server", "type":"session", "request":"attach", "program":program, "stops":true,
            "can":can},
        {"name":"Counter", "type":"counter", "request":"launch", "program":program,
            "stopOnEntry":true},
    ]});
    fs::write(base.join(".vscode/launch.json"), text.to_string()).unwrap();
    let tests = here.join("host/test");
    Launch {
        project: workspace::Project::single(base),
        disable_extensions: false,
        files: vec![program.into()],
        extensions: vec![
            counter,
            tests.join("thread-debug"),
            tests.join("debug-session"),
        ],
    }
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            // Some lists only follow while they are drawn.
            for _ in 0..250 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let send = |cx: &mut AsyncApp, input| {
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(input, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    // The buttons of a row come with the pointer.
    let hover = |cx: &mut AsyncApp, at: (f32, f32)| {
        let position = point(px(at.0), px(at.1));
        let over = MouseMoveEvent {
            position,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseMove(over));
    };
    let press = |cx: &mut AsyncApp, at: (f32, f32), button: MouseButton| {
        hover(cx, at);
        let position = point(px(at.0), px(at.1));
        let down = MouseDownEvent {
            position,
            button,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            position,
            button,
            click_count: 1,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseDown(down));
        send(cx, PlatformInput::MouseUp(up));
    };
    // The menu that a click opens, with what can be chosen in it. The one of a
    // value waits for the debugger.
    macro_rules! menu {
        ($about:expr, $at:expr, $button:ident) => {{
            opened();
            press(cx, $at, MouseButton::$button);
            let mut found = opened();
            for _ in 0..100 {
                if !found.is_empty() {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
                draw(cx, "");
                found = opened();
            }
            let about: Vec<_> = found.iter().map(|(about, _)| about.as_str()).collect();
            assert_eq!(about, [$about]);
            items()
        }};
    }
    let names = |items: &[(String, Box<dyn gpui::Action>)]| {
        let names: Vec<_> = items.iter().map(|item| item.0.as_str()).collect();
        names.join("|")
    };
    let choose = |cx: &mut AsyncApp, items: Vec<(String, Box<dyn gpui::Action>)>, name: &str| {
        let item = items.into_iter().find(|item| item.0 == name);
        let (_, action) = item.unwrap_or_else(|| panic!("no {name}"));
        handle
            .update(cx, |_, w, cx| w.dispatch_action(action, cx))
            .unwrap();
        draw(cx, "");
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let paused = |app: &Workbench| -> Vec<bool> {
        let threads = app.debug.threads.iter();
        threads.map(|thread| thread.paused).collect()
    };
    macro_rules! start {
        ($name:expr) => {{
            command(cx, "debug.selectAndStart");
            wait_for!(|app: &Workbench, _: &App| {
                app.picker.is_some() && app.choices.iter().any(|item| item.title == $name)
            });
            let at = view.read_with(cx, |app, _| {
                let mut choices = app.choices.iter();
                choices.position(|item| item.title == $name).unwrap()
            });
            for _ in 0..at {
                key(cx, "down");
            }
            key(cx, "enter");
        }};
    }
    wait_for!(|app: &Workbench, _: &App| app.host.is_some());
    command(cx, "debug.view");

    // Two threads that run. One of them waits after a click in its row.
    // Its values move the rows down.
    let running = |x: f32| (x, 232.);
    let waiting = |x: f32| (x, 276.);
    start!("Threads");
    wait_for!(|app: &Workbench, _: &App| app.debug.threads.len() == 2);
    hover(cx, running(120.));
    draw(cx, "debug-menus-threads");
    // The steps have to wait until the thread does.
    press(cx, running(248.), MouseButton::Left);
    press(cx, running(229.), MouseButton::Left);
    wait_for!(move |app: &Workbench, _: &App| {
        paused(app) == [false, true] && app.debug.value_rows(Pane::Variables).len() == 2
    });
    hover(cx, waiting(120.));
    draw(cx, "debug-menus-paused");
    let items = menu!("thread", waiting(120.), Right);
    assert_eq!(
        names(&items),
        "Continue|Continue This Thread|Step Over|Step Into|Step Out"
    );
    choose(cx, items, "Step Over");
    wait_for!(move |app: &Workbench, _: &App| paused(app) == [false, false]);
    assert_eq!(names(&menu!("thread", (120., 209.), Right)), "Pause");
    let items = menu!("thread", running(120.), Right);
    assert_eq!(names(&items), "Pause");
    choose(cx, items, "Pause");
    wait_for!(move |app: &Workbench, _: &App| {
        paused(app) == [false, true] && app.debug.value_rows(Pane::Variables).len() == 2
    });
    // The debugger can restart only the first frame.
    let items = menu!("frame", (120., 298.), Right);
    assert_eq!(names(&items), "Restart Frame|Copy Call Stack");
    let items = menu!("frame", (120., 320.), Right);
    assert_eq!(names(&items), "Copy Call Stack");
    press(cx, waiting(229.), MouseButton::Left);
    wait_for!(move |app: &Workbench, _: &App| paused(app) == [false, false]);

    // Another program, which was there before the debugger. Without the debugger
    // it can go on, wait or end.
    start!("Server");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.sessions.len() == 2 && app.debug.status == Status::Paused
    });
    hover(cx, (120., 128.));
    draw(cx, "debug-menus-sessions");
    let items = menu!("session", (120., 128.), Right);
    assert_eq!(
        names(&items),
        "Restart|Disconnect|Disconnect and Suspend|Stop"
    );
    let items = menu!("debug-leave", (610., 52.), Left);
    assert_eq!(names(&items), "Disconnect and Suspend|Stop");
    choose(cx, items, "Stop");
    wait_for!(|app: &Workbench, _: &App| app.debug.sessions.len() == 1);
    command(cx, "debug.stop");
    wait_for!(|app: &Workbench, _: &App| app.debug.sessions.is_empty());

    // Values. The debugger says how it can watch them.
    start!("Counter");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.status == Status::Paused && app.debug.value_rows(Pane::Variables).len() > 2
    });
    let items = menu!("value", (120., 183.), Right);
    assert_eq!(names(&items), "Copy Value|Copy as Expression|Add to Watch");
    let items = menu!("value", (120., 161.), Right);
    assert_eq!(
        names(&items),
        "Set Value|Copy Value|Copy as Expression|Add to Watch|Break on Value Read|\
        Break on Value Change|Break on Value Access"
    );
    choose(cx, items, "Break on Value Read");
    wait_for!(|app: &Workbench, _: &App| app.debug.data.len() == 1);
    let items = menu!("value", (120., 161.), Right);
    choose(cx, items, "Add to Watch");
    command(cx, "debug.toggle");
    command(cx, "debug.functionAdd");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    for ch in ["p", "r", "i", "n", "t", "enter"] {
        key(cx, ch);
    }
    wait_for!(|app: &Workbench, _: &App| app.debug.functions.len() == 1);
    draw(cx, "debug-menus-values");
    assert_eq!(
        names(&menu!("value", (120., 240.), Right)),
        "Add Expression|Copy Expression|Edit Expression|Set Value|Copy Value|Copy All|\
        Remove All Expressions|Break on Value Read|Break on Value Change|\
        Break on Value Access"
    );
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    set(cx, "debug.breakpointsView.presentation", json!("tree"));

    // Breakpoints. The one of a function has a menu of its own for conditions.
    let all = "Remove All Breakpoints|Enable All Breakpoints|Disable All Breakpoints|\
        Reapply All Breakpoints";
    for (y, own) in [
        (
            354.,
            "Edit Function Condition…|Edit Hit Count…|Remove Breakpoint",
        ),
        (383., "Edit Condition…|Edit Hit Count…|Remove Breakpoint"),
        (414., "Remove Breakpoints in File"),
        (436., "Edit Condition…|Remove Breakpoint"),
    ] {
        let items = menu!("breakpoint", (120., y), Right);
        assert_eq!(names(&items), format!("{own}|{all}"));
    }
    draw(cx, "debug-menus-tree");
    let items = menu!("breakpoint", (263., 354.), Left);
    assert_eq!(names(&items), "Edit Condition…|Edit Hit Count…");
    press(cx, (285., 436.), MouseButton::Left);
    wait_for!(|app: &Workbench, _: &App| app.debug.points.is_empty());

    let items = menu!("console", (400., 538.), Right);
    assert_eq!(
        names(&items),
        "Copy|Copy All|Paste|Collapse All|Clear Console|Debug Console: Focus Find"
    );
    choose(cx, items, "Clear Console");
    wait_for!(|app: &Workbench, _: &App| app.repl.output().is_empty());
    command(cx, "debug.stop");
    wait_for!(|app: &Workbench, _: &App| app.debug.sessions.is_empty());
    println!(
        "Verified buttons and menus of threads, programs, frames, values, breakpoints and console lines while debugging, and the menu beside Stop."
    );
}
