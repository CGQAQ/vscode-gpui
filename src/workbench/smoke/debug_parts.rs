//! Parts of the debugger's views: Run before there is a configuration, the
//! widget below a line that has a breakpoint, and a thread that closes.
use super::{
    debug::{
        edit::{CLOSE, Choice, Part},
        stack::{COLLAPSE, StackRow},
        welcome,
    },
    view_locations::Inner,
    *,
};
use gpui::AsyncApp;
use host::debug::{Breakpoint, Status};

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = breakpoints_probe::launch(root);
    let base = root.with_file_name("counting");
    fs::remove_file(base.join(".vscode/launch.json")).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/debug-session");
    launch.extensions.push(tests);
    launch
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let base = root.with_file_name("counting");
    let update =
        |cx: &mut AsyncApp, run: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| run(app, w, cx))
                .unwrap();
            draw(cx, "");
        };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let execute = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    let open = |cx: &mut AsyncApp, name: &str, line: usize| {
        update(cx, &|app, w, cx| {
            let place = Pos { line, character: 0 };
            app.open_file(&base.join(name), Some(place), w, cx);
            app.focus_editor(w, cx);
        });
    };

    // Run says what is missing for a start.
    let run = Inner::Run;
    command(cx, "debug.view");
    wait_for!(|app: &Workbench, _: &App| app.debug.debuggers.is_some() && app.inner_open(run));
    let links = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| app.empty_views.links.borrow_mut().clear());
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let links = app.empty_views.links.borrow();
            links.keys().cloned().collect::<Vec<_>>()
        })
    };
    let (start, configure) = ("command:debug.start", "command:debug.configure");
    assert_eq!(links(cx), [configure, start, "command:open"]);
    draw(cx, "run-view");
    open(cx, "demo.counter", 2);
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs[app.active].doc().unwrap().language() == "counter"
    });
    assert_eq!(links(cx), [configure, start]);
    execute(cx, "workbench.debug.welcome.toggleVisibility");
    wait_for!(|app: &Workbench, _: &App| !app.inner_shown(run));
    assert!(links(cx).is_empty());
    // Its first button gets the keyboard.
    execute(cx, "workbench.debug.welcome.focus");
    wait_for!(|app: &Workbench, _: &App| app.inner_open(run));
    press(cx, "enter");
    // A button starts when the key goes up.
    update(cx, &|_, w, cx| {
        w.defer(cx, |w, cx| {
            let keystroke = gpui::Keystroke::parse("enter").unwrap();
            let up = gpui::KeyUpEvent { keystroke };
            w.dispatch_event(gpui::PlatformInput::KeyUp(up), cx);
        });
    });
    // Only one debugger knows the language, so there is nothing to choose.
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Paused);
    assert!(view.read_with(cx, |app, _| app.picker.is_none()));
    draw(cx, "run-started");
    command(cx, "debug.stop");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    command(cx, "debug.view");
    update(cx, &|app, _, cx| {
        app.toggle_debug_section(welcome::SECTION, cx)
    });
    assert!(links(cx).is_empty());
    update(cx, &|app, _, cx| {
        app.toggle_debug_section(welcome::SECTION, cx)
    });

    // The widget makes room below the line, also for more lines.
    let typed = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let input = &app.debug.widget.as_ref().unwrap().input;
            input.read(cx).value().to_string()
        })
    };
    let rows = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let editor = &app.debug.widget.as_ref().unwrap().editor;
            app.editor_gaps(editor, cx)
        })
    };
    let is_open = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.debug.widget.is_some());
    let in_editor = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap();
                editor.focus_handle(cx).is_focused(w)
            })
            .unwrap()
    };
    let points = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.debug.points.clone());
    open(cx, "demo.counter", 2);
    command(cx, "debug.condition");
    assert_eq!(rows(cx), [(2, 2)]);
    draw(cx, "breakpoint-widget");
    press(cx, "a");
    press(cx, "shift-enter");
    press(cx, "b");
    assert_eq!((typed(cx).as_str(), rows(cx)), ("a\nb", vec![(2, 3)]));
    draw(cx, "breakpoint-widget-lines");
    // Each kind has its own text. The list has keys.
    update(cx, &|app, w, cx| {
        let widget = app.debug.widget.as_ref().unwrap();
        w.focus(&widget.focus[Part::Fields as usize].clone(), cx);
    });
    press(cx, "down");
    assert_eq!((typed(cx).as_str(), rows(cx)), ("", vec![(2, 2)]));
    press(cx, "2");
    update(cx, &|app, w, cx| {
        let first = app.widget_entries(Part::Fields, cx).0.swap_remove(0);
        assert!(matches!(first.choice, Choice::Field(_)));
        app.choose_in_widget(&first.choice, w, cx);
    });
    assert_eq!(typed(cx), "a\nb");
    press(cx, "enter");
    assert!(!is_open(cx) && in_editor(cx));
    let made = points(cx);
    let texts = |point: &Breakpoint| (point.condition.clone(), point.hit_condition.clone());
    assert_eq!((made.len(), made[0].line), (1, 3));
    assert_eq!(texts(&made[0]), (Some("a\nb".into()), Some("2".into())));
    execute(cx, "workbench.debug.viewlet.action.toggleBreakpoint");
    wait_for!(|app: &Workbench, _: &App| !app.debug.points[0].enabled);

    // It goes with its breakpoint, its file, and Escape in the text around it.
    command(cx, "editor.debug.action.editBreakpoint");
    assert_eq!(typed(cx), "a\nb");
    command(cx, "workbench.debug.viewlet.action.removeAllBreakpoints");
    draw(cx, "");
    assert!(!is_open(cx) && in_editor(cx));
    command(cx, "debug.logMessage");
    open(cx, "words.txt", 0);
    draw(cx, "");
    assert!(!is_open(cx));
    open(cx, "demo.counter", 3);
    command(cx, "debug.hitCondition");
    update(cx, &|app, w, cx| app.focus_editor(w, cx));
    assert!(is_open(cx));
    press(cx, "escape");
    assert!(!is_open(cx));
    command(cx, "debug.condition");
    command(cx, CLOSE);
    assert!(!is_open(cx) && points(cx).is_empty());
    // Without a text it is a breakpoint like any other.
    command(cx, "debug.condition");
    press(cx, "enter");
    assert_eq!(
        points(cx).iter().map(texts).collect::<Vec<_>>(),
        [(None, None)]
    );
    command(cx, "workbench.debug.viewlet.action.removeAllBreakpoints");

    // A configuration takes the place of Run. A thread hides its frames.
    let text = json!({"configurations":[{"name":"Server","type":"session","request":"attach",
        "program":base.join("demo.counter"),"stops":true}]});
    fs::write(base.join(".vscode/launch.json"), format!("{text:#}\n")).unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.refresh_launch();
        app.debug.launch.is_some() && !app.inner_shown(run)
    });
    command(cx, "debug.view");
    update(cx, &|app, _, cx| app.start_launch(cx));
    wait_for!(|app: &Workbench, _: &App| {
        let debug = &app.debug;
        debug.status == Status::Paused && debug.threads.len() == 2 && debug.frames.len() == 1
    });
    command(cx, "workbench.debug.action.focusCallStackView");
    let stack = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            (
                app.debug.stack_rows().len(),
                app.debug.stack.chosen.clone().unwrap(),
            )
        })
    };
    let [first, second] = [1, 2].map(StackRow::Thread);
    assert_eq!(stack(cx), (3, StackRow::Frame(1)));
    draw(cx, "call-stack-open");
    command(cx, COLLAPSE);
    assert_eq!(stack(cx), (2, first.clone()));
    draw(cx, "call-stack-closed");
    press(cx, "right");
    assert_eq!(stack(cx), (3, first.clone()));
    press(cx, "right");
    assert_eq!(stack(cx), (3, StackRow::Frame(1)));
    press(cx, "left");
    press(cx, "left");
    assert_eq!(stack(cx), (2, first));
    press(cx, "down");
    assert_eq!(stack(cx), (2, second));
    press(cx, "up");
    press(cx, "space");
    assert_eq!(stack(cx).0, 3);
    command(cx, "debug.disconnect");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    println!(
        "Verified the view Run, the widget for a breakpoint with its kinds, lines and ways to close, and threads of the call stack that close."
    );
}
