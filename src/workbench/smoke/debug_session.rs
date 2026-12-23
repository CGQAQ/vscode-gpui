//! The life of a program: editors that are saved first, a restart that keeps
//! the console, a focus that stays, a program that goes on without the
//! debugger, and what the window does at the end.
use super::*;
use gpui::AsyncApp;
use host::debug::Status;

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = breakpoints_probe::launch(root);
    let base = root.with_file_name("counting");
    let program = base.join("demo.counter");
    let file = base.join(".vscode/launch.json");
    let text = json!({"configurations":[
        {"name":"Debug Counter","type":"counter","request":"launch","program":program,"stopOnEntry":true},
        {"name":"Server","type":"session","request":"attach","program":program,"stops":true,
            "can":{"supportSuspendDebuggee":true,"supportsTerminateThreadsRequest":true}},
    ]});
    fs::write(file, format!("{text:#}\n")).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/debug-session");
    launch.extensions.push(tests);
    launch
}

fn count(app: &Workbench) -> Option<&str> {
    let mut rows = app.debug.value_rows(debug::values::Pane::Variables);
    rows.retain(|row| row.trail == ["Locals", "count"]);
    rows.pop().map(|row| row.item.value.as_str())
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
    let base = root.with_file_name("counting");
    let program = base.join("demo.counter");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let start = Pos {
                    line: 0,
                    character: 0,
                };
                app.open_file(&program, Some(start), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let is_offered =
        |cx: &mut AsyncApp, id: &'static str| view.read_with(cx, |app, _| app.debug.offers(id));
    let has = |value: &'static str| move |app: &Workbench, _: &App| count(app) == Some(value);
    let idle = |app: &Workbench, _: &App| app.debug.status == Status::Idle;
    let line = || {
        fs::read_to_string(&program)
            .unwrap()
            .lines()
            .next()
            .map(str::to_owned)
    };

    // The text on the screen is what runs.
    open(cx);
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs[app.active].doc().unwrap().language() == "counter"
    });
    key(cx, "1");
    view.read_with(cx, |app, _| assert!(app.tabs[app.active].dirty()));
    key(cx, "delete");
    for ch in ["a", "end", "0"] {
        key(cx, ch);
    }
    draw(cx, "");
    key(cx, "home");
    key(cx, "delete");
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| {
        app.choices.iter().any(|item| item.title == "Debug Counter")
    });
    assert_eq!(line().as_deref(), Some("add 20"));
    key(cx, "enter");
    wait_for!(has("0"));
    key(cx, "f10");
    wait_for!(has("20"));

    // A restart keeps the console and what is typed in it, without the output.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.evaluate_in_console("count", w, cx);
            let input = app.repl.input.clone();
            input.update(cx, |input, cx| input.set_value("program", w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.repl.output().back().is_some_and(|l| l == "20"));
    draw(cx, "debug-session");
    let old = view.read_with(cx, |app, _| app.debug.session_id.clone());
    open(cx);
    key(cx, "end");
    key(cx, "backspace");
    key(cx, "cmd-shift-f5");
    wait_for!(|app: &Workbench, cx: &App| {
        app.debug.sessions.len() == 1
            && app.debug.session_id != old
            && count(app) == Some("0")
            && !app.repl.output().iter().any(|line| line == "20")
            && app.repl.input.read(cx).value() == "program"
    });
    assert_eq!(line().as_deref(), Some("add 2"));

    // The focus stays where it is, or moves to the line of the stop.
    let in_editor = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap();
                editor.read(cx).focus_handle(cx).is_focused(w)
            })
            .unwrap()
    };
    set(cx, "debug.focusEditorOnBreak", json!(false));
    command(cx, "workbench.debug.action.focusCallStackView");
    key(cx, "f10");
    wait_for!(has("2"));
    draw(cx, "");
    assert!(!in_editor(cx));
    set(cx, "debug.focusEditorOnBreak", json!(true));
    command(cx, "workbench.debug.action.focusCallStackView");
    key(cx, "f10");
    wait_for!(has("7"));
    draw(cx, "");
    assert!(in_editor(cx));

    // The window asks before its program ends.
    assert!(!is_offered(cx, "debug.disconnect"));
    cx.update(answers::install);
    set(cx, "debug.confirmOnExit", json!("always"));
    let question = "There is an active debug session, are you sure you want to stop it?";
    cx.update(|cx| answers::expect(cx, question, "Cancel"));
    let closes = view
        .downgrade()
        .update_in(cx, |app, w, cx| app.should_close(w, cx))
        .unwrap();
    assert!(!closes);
    draw(cx, "");
    assert!(cx.update(|cx| answers::done(cx)));
    cx.update(|cx| cx.reset_prompt_builder());
    set(cx, "debug.confirmOnExit", json!("never"));
    view.read_with(cx, |app, _| {
        assert_eq!(app.debug.status, Status::Paused);
        assert_eq!(app.debug_exit_question(), None);
    });

    // The Explorer comes back only when the setting says so.
    command(cx, "debug.view");
    key(cx, "shift-f5");
    wait_for!(idle);
    view.read_with(cx, |app, _| assert_eq!(app.sidebar, Sidebar::Debug));
    set(cx, "debug.openExplorerOnEnd", json!(true));

    // A program that ran before goes on without the debugger. The key of a
    // restart does nothing before it starts.
    draw(cx, "");
    key(cx, "cmd-shift-f5");
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| {
        app.picker.is_some() && app.choices.iter().any(|item| item.title == "Server")
    });
    for ch in ["s", "e", "r", "v", "enter"] {
        key(cx, ch);
    }
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.status == Status::Paused && app.debug.threads.len() == 2
    });
    assert!(is_offered(cx, "debug.disconnect") && is_offered(cx, "debug.disconnectAndSuspend"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.choose_stack_row(debug::stack::StackRow::Thread(2), w, cx);
        })
        .unwrap();
    assert!(is_offered(cx, "debug.terminateThread"));
    draw(cx, "debug-session-attached");
    command(cx, "debug.terminateThread");
    wait_for!(|app: &Workbench, _: &App| app.debug.threads.len() == 1);
    command(cx, "debug.disconnect");
    wait_for!(|app: &Workbench, cx: &App| idle(app, cx) && app.sidebar == Sidebar::Explorer);

    // launch.json opens at the configuration that ran last.
    command(cx, "debug.configure");
    wait_for!(|app: &Workbench, cx: &App| {
        let doc = app.tabs[app.active].doc().unwrap();
        let line = doc.current_selection(cx).1.line;
        doc.path
            .as_ref()
            .is_some_and(|p| p.ends_with("launch.json"))
            && doc
                .text
                .lines()
                .nth(line)
                .is_some_and(|l| l.contains("Server"))
    });
    draw(cx, "debug-session-launch");
    println!(
        "Verified editors that are saved first, a restart in the same console, the focus at a stop, a program left running, and launch.json."
    );
}
