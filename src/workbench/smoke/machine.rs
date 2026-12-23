//! A program of a small machine that traps: the box below the line, the
//! filters for exceptions, modes, and breakpoints as a tree.
use super::{debug::list::Row, *};
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput,
};
use host::debug::Status;

const PROGRAM: &str = "\
set a 5
add a 2
set b 1
trap low battery
print a
add b 3
print b
nop
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("machine");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    fs::write(base.join("demo.machine"), PROGRAM).unwrap();
    fs::write(base.join("other.machine"), "nop\n\nprint x\n").unwrap();
    let program = base.join("demo.machine");
    fs::write(
        base.join(".vscode/launch.json"),
        json!({"version":"0.2.0", "configurations":[
            {"name":"Demo", "type":"machine", "request":"launch", "program":program}
        ]})
        .to_string(),
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![program.into()],
        extensions: vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/machine-debug")],
    }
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
    let base = root.with_file_name("machine");
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let choose = |cx: &mut AsyncApp, row: Row| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.choose_point(row, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let click = |cx: &mut AsyncApp, position: gpui::Point<gpui::Pixels>| {
        handle
            .update(cx, |_, w, cx| {
                let (button, modifiers) = (MouseButton::Left, Modifiers::default());
                w.dispatch_event(
                    PlatformInput::MouseMove(gpui::MouseMoveEvent {
                        position,
                        pressed_button: None,
                        modifiers,
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position,
                        modifiers,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position,
                        modifiers,
                        click_count: 1,
                    }),
                    cx,
                );
            })
            .unwrap();
        draw(cx, "");
    };
    let stopped = |line: usize| {
        move |app: &Workbench, _: &App| {
            app.debug.status == Status::Paused
                && app.debug.frames.first().is_some_and(|f| f.line == line)
        }
    };
    let choice = |title: &'static str| {
        move |app: &Workbench, _: &App| {
            app.picker.is_some() && app.choices.iter().any(|item| item.title == title)
        }
    };
    wait_for!(|app: &Workbench, _: &App| {
        app.host.is_some() && app.debug.languages.as_deref() == Some(&["machine".to_owned()])
    });
    draw(cx, "");

    // The program stops where it traps, with a box below the line.
    key(cx, "f5");
    wait_for!(choice("Demo"));
    key(cx, "enter");
    wait_for!(stopped(4));
    wait_for!(|app: &Workbench, _: &App| app.debug.exception_box.is_some());
    for _ in 0..3 {
        draw(cx, "");
    }
    let text = view.read_with(cx, |app, _| {
        app.debug.exception_box.as_ref().unwrap().text()
    });
    assert!(
        text.starts_with(
            "Exception has occurred: Trap\nlow battery\nTrap: low battery\n    at main ("
        ),
        "{text}"
    );
    let has_focus = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| {
                let shown = app.debug.exception_box.as_ref();
                shown.is_some_and(|shown| shown.focus.is_focused(w))
            })
            .unwrap()
    };
    assert!(has_focus(cx));
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    draw(cx, "exception-box");
    // The line below moved down by exactly the rows of the box.
    view.read_with(cx, |app, cx| {
        let editor = app.tabs[app.active].editor().unwrap();
        let (line, rows) = app.exception_rows(editor).unwrap();
        assert_eq!(line, 3);
        let state = editor.read(cx);
        let gap = state.row_bounds(4).unwrap().top() - state.row_bounds(3).unwrap().bottom();
        let height = state.line_height().unwrap();
        assert!(
            (gap - height * rows as f32).abs() < px(1.),
            "{gap:?} {rows}"
        );
        assert!(rows >= 5, "{rows}");
    });
    // Only the file and the page in the text are links.
    let links = view.read_with(cx, |app, _| {
        app.debug.exception_box.as_ref().unwrap().links.len()
    });
    assert_eq!(links, 2);
    // Its keyboard goes back to the text.
    key(cx, "escape");
    draw(cx, "");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.debug.exception_box.is_none());
            let editor = app.tabs[app.active].editor().unwrap();
            assert!(editor.focus_handle(cx).is_focused(w));
            assert!(app.editor_gaps(editor, cx).is_empty());
        })
        .unwrap();
    // The frame that threw brings it back, and Escape in the text closes it too.
    view.read_with(cx, |app, _| app.select_debug_frame(1));
    wait_for!(|app: &Workbench, _: &App| app.debug.exception_box.is_some());
    for _ in 0..3 {
        draw(cx, "");
    }
    let copy = view.read_with(cx, |app, _| {
        let areas = app.debug.exception_box.as_ref().unwrap().areas();
        let area = *areas.borrow().values().next().unwrap();
        gpui::point(area.right() - px(42.), area.top() + px(24.))
    });
    click(cx, copy);
    let copied = view.read_with(cx, |app, cx| app.clipboard_text(cx));
    assert_eq!(copied.as_deref(), Some(text.as_str()));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    draw(cx, "");
    key(cx, "escape");
    draw(cx, "");
    assert!(view.read_with(cx, |app, _| app.debug.exception_box.is_none()));

    // Filters: one command for all of them, and they stay after the program.
    command(cx, "debug.toggleExceptionBreakpoints");
    wait_for!(choice("Overflows"));
    draw(cx, "exception-filters-pick");
    key(cx, "down");
    key(cx, "space");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.debug.exceptions.iter().all(|filter| filter.enabled));
    command(cx, "debug.view");
    choose(cx, Row::Exception("trap".into()));
    command(cx, "debug.editBreakpointMode");
    wait_for!(choice("Hardware"));
    draw(cx, "breakpoint-mode");
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.exceptions[0].mode.as_deref() == Some("hardware")
    });
    key(cx, "shift-f5");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.status == Status::Idle && app.debug.exceptions.len() == 2
    });
    choose(cx, Row::Exception("overflow".into()));
    key(cx, "space");
    wait_for!(|app: &Workbench, _: &App| !app.debug.exceptions[1].enabled);

    // Breakpoints as a tree.
    let add = |cx: &mut AsyncApp, name: &str, line: usize| {
        let path = base.join(name);
        view.update(cx, |app, cx| app.toggle_point(path, line, cx));
    };
    add(cx, "demo.machine", 2);
    add(cx, "demo.machine", 6);
    add(cx, "other.machine", 2);
    add(cx, "other.machine", 3);
    let id = view.read_with(cx, |app, _| app.debug.points[1].id.clone());
    choose(cx, Row::Source(id));
    command(cx, "debug.editBreakpointMode");
    wait_for!(choice("Hardware"));
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.points[1].mode.as_deref() == Some("hardware")
    });
    draw(cx, "breakpoints-flat");
    command(
        cx,
        "workbench.debug.viewlet.action.toggleBreakpointsPresentation",
    );
    let rows = view.read_with(cx, |app, cx| {
        let points = app.debug.points.iter();
        let texts: Vec<_> = points.map(|point| app.point_text(point, cx)).collect();
        assert_eq!(texts, ["add a 2", "add b 3", "(empty line)", "print x"]);
        app.debug.rows()
    });
    assert_eq!(rows.len(), 2 + 2 + 4);
    let demo = Row::File(base.join("demo.machine"));
    assert_eq!(rows[2], demo);
    choose(cx, demo.clone());
    draw(cx, "breakpoints-tree");
    key(cx, "left");
    draw(cx, "");
    assert_eq!(view.read_with(cx, |app, _| app.debug.rows().len()), 6);
    key(cx, "space");
    draw(cx, "breakpoints-tree-closed");
    let on = |app: &Workbench| {
        let points = app.debug.points.iter();
        points.map(|point| point.enabled).collect::<Vec<_>>()
    };
    assert_eq!(
        view.read_with(cx, |app, _| on(app)),
        [false, false, true, true]
    );
    key(cx, "right");
    key(cx, "down");
    key(cx, "space");
    assert_eq!(
        view.read_with(cx, |app, _| on(app)),
        [true, false, true, true]
    );
    draw(cx, "breakpoints-tree-mixed");
    choose(cx, Row::File(base.join("other.machine")));
    let remove = if cfg!(target_os = "macos") {
        "cmd-backspace"
    } else {
        "delete"
    };
    key(cx, remove);
    assert_eq!(view.read_with(cx, |app, _| app.debug.points.len()), 2);
    println!(
        "Verified a box for an exception with its keys and copy, filters after the program, modes, and breakpoints as a tree."
    );
}
