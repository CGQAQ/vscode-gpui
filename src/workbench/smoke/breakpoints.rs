//! Breakpoints that are set beside the text, inside of a line, by commands
//! and in their list, and a program that stops at them.
use super::{
    debug::{
        edit::{Entry, Part},
        list::Row,
    },
    *,
};
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};
use gpui_kit::component::input::{GutterColumn, InputHitArea, RopeExt as _};
use host::debug::{Breakpoint, Status};

pub(super) fn launch(root: &Path) -> Launch {
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/counter-debug");
    let base = root.with_file_name("counting");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    for name in ["demo.counter", ".vscode/launch.json"] {
        fs::copy(sample.join(name), base.join(name)).unwrap();
    }
    fs::write(base.join("words.txt"), "one\ntwo\n").unwrap();
    let file = base.join("words.txt");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![sample],
    }
}

fn lines(app: &Workbench) -> Vec<(usize, Option<usize>)> {
    let points = app.debug.points.iter();
    points.map(|point| (point.line, point.column)).collect()
}

fn at(app: &Workbench, line: usize, column: Option<usize>) -> &Breakpoint {
    let mut points = app.debug.points.iter();
    points
        .find(|point| point.line == line && point.column == column)
        .unwrap_or_else(|| panic!("{:?}", lines(app)))
}

fn cursor(app: &Workbench, cx: &App) -> Pos {
    app.tabs[app.active].doc().unwrap().current_selection(cx).1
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
    let base = root.with_file_name("counting");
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
    let open = |cx: &mut AsyncApp, name: &str, line: usize, character: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&base.join(name), Some(Pos { line, character }), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, position: Point<Pixels>, button, modifiers| {
        handle
            .update(cx, |_, w, cx| {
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
    // The column for breakpoints beside a line, counted from 1.
    let beside = |cx: &mut AsyncApp, line: usize, button, modifiers| {
        draw(cx, "");
        let position = view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].doc().unwrap().editor.read(cx);
            let row = editor.row_bounds(line - 1).unwrap();
            let mut places = (0..100).map(|x| point(row.origin.x + px(x as f32), row.center().y));
            let is_icon = |place: &Point<Pixels>| {
                matches!(
                    editor.hit_test(*place).map(|hit| hit.area),
                    Some(InputHitArea::Gutter {
                        column: Some(GutterColumn::Icons),
                        ..
                    })
                )
            };
            places.find(is_icon).unwrap()
        });
        press(cx, position, button, modifiers);
    };
    // The icon before a character of a line, both counted from 1.
    let inside = |cx: &mut AsyncApp, line: usize, column: usize, button| {
        draw(cx, "");
        let position = view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].doc().unwrap().editor.read(cx);
            let offset = editor.text().line_start_offset(line - 1) + column - 1;
            let place = editor.range_to_bounds(&(offset..offset)).unwrap();
            point(place.left() - px(7.), place.center().y)
        });
        press(cx, position, button, Modifiers::default());
    };
    let asks = |cx: &mut AsyncApp, kind: &str, line: usize| {
        view.read_with(cx, |app, _| {
            let widget = app.debug.widget.as_ref();
            let widget = widget.unwrap_or_else(|| panic!("Expected {kind}"));
            assert_eq!((widget.field.label(), widget.line), (kind, line));
        });
    };
    let write = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = app.debug.widget.as_ref().unwrap().input.clone();
                input.update(cx, |input, cx| input.set_value(text, w, cx));
            })
            .unwrap();
        key(cx, "enter");
        draw(cx, "");
    };
    let is_closed = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.debug.widget.is_none());
    let point_lines = |cx: &mut AsyncApp| view.read_with(cx, |app, _| lines(app));
    let (left, middle) = (MouseButton::Left, MouseButton::Middle);
    let plain = Modifiers::default();

    // A language without a debugger has no breakpoints.
    wait_for!(
        |app: &Workbench, _: &App| app.debug.languages.as_deref() == Some(&["counter".to_owned()])
    );
    draw(cx, "");
    command(cx, "debug.toggle");
    let toast = view.update(cx, |app, _| app.toast.take());
    assert!(
        toast
            .unwrap()
            .1
            .contains("debug.allowBreakpointsEverywhere")
    );
    beside(cx, 1, left, plain);
    assert_eq!(point_lines(cx), []);
    set(cx, "debug.allowBreakpointsEverywhere", json!(true));
    beside(cx, 1, left, plain);
    assert_eq!(point_lines(cx), [(1, None)]);
    command(cx, "debug.toggle");
    assert_eq!(point_lines(cx), []);
    set(cx, "debug.allowBreakpointsEverywhere", json!(false));

    // Clicks beside the text.
    open(cx, "demo.counter", 0, 0);
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs[app.active].doc().unwrap().language() == "counter"
    });
    beside(cx, 2, left, plain);
    beside(cx, 3, middle, plain);
    asks(cx, "Log Message", 3);
    write(cx, "Count {count}");
    for (value, kind) in [
        ("conditionalBreakpoint", "Expression"),
        ("triggeredBreakpoint", "Wait for Breakpoint"),
    ] {
        set(cx, "debug.gutterMiddleClickAction", json!(value));
        beside(cx, 4, middle, plain);
        asks(cx, kind, 4);
        key(cx, "escape");
        assert!(is_closed(cx));
    }
    set(cx, "debug.gutterMiddleClickAction", json!("none"));
    beside(cx, 4, middle, plain);
    assert!(is_closed(cx));
    beside(cx, 4, left, Modifiers::alt());
    asks(cx, "Expression", 4);
    write(cx, "count == 7");
    assert_eq!(point_lines(cx), [(2, None), (3, None), (4, None)]);
    view.read_with(cx, |app, _| {
        let log = at(app, 3, None).log_message.as_deref();
        assert_eq!(log, Some("Count {count}"));
        let condition = at(app, 4, None).condition.as_deref();
        assert_eq!(condition, Some("count == 7"));
    });
    beside(cx, 4, left, Modifiers::shift());
    assert!(!view.read_with(cx, |app, _| at(app, 4, None).enabled));
    beside(cx, 4, left, Modifiers::shift());
    assert!(view.read_with(cx, |app, _| at(app, 4, None).enabled));

    // One breakpoint waits for another one.
    open(cx, "demo.counter", 4, 0);
    command(cx, "editor.debug.action.triggerByBreakpoint");
    asks(cx, "Wait for Breakpoint", 5);
    let (rows, chosen) = view.read_with(cx, |app, cx| {
        let (rows, chosen) = app.widget_entries(Part::Triggers, cx);
        let text = |row: &Entry| format!("{} {}", row.label, row.detail);
        (rows.iter().map(text).collect::<Vec<_>>(), chosen)
    });
    // A log point never stops, so nothing can wait for it.
    let wanted = ["None ", "demo.counter: 2 add 5", "demo.counter: 4 sub 3"];
    for (row, wanted) in rows.iter().zip(wanted) {
        assert!(row.starts_with(wanted), "{rows:?}");
    }
    // The first one is the choice already. The list has the keyboard.
    assert_eq!((rows.len(), chosen), (3, Some(1)));
    draw(cx, "breakpoint-trigger");
    command(cx, "breakpointWidget.action.acceptInput");
    assert!(is_closed(cx));
    view.read_with(cx, |app, _| {
        let trigger = at(app, 5, None).triggered_by.as_ref();
        assert_eq!(trigger, Some(&at(app, 2, None).id));
    });

    // Commands for the line of the cursor.
    open(cx, "demo.counter", 2, 0);
    command(cx, "editor.debug.action.editBreakpoint");
    asks(cx, "Log Message", 3);
    let text = view.read_with(cx, |app, cx| {
        let input = &app.debug.widget.as_ref().unwrap().input;
        input.read(cx).value().to_string()
    });
    assert_eq!(text, "Count {count}");
    draw(cx, "breakpoint-edit");
    key(cx, "escape");
    assert!(is_closed(cx));
    for (id, line) in [
        ("editor.debug.action.goToNextBreakpoint", 4),
        ("editor.debug.action.goToNextBreakpoint", 5),
        ("editor.debug.action.goToNextBreakpoint", 2),
        ("editor.debug.action.goToPreviousBreakpoint", 5),
    ] {
        command(cx, id);
        assert_eq!(view.read_with(cx, |app, cx| cursor(app, cx).line) + 1, line);
    }
    open(cx, "demo.counter", 1, 4);
    key(cx, "shift-f9");
    draw(cx, "");
    assert_eq!(point_lines(cx)[..2], [(2, None), (2, Some(5))]);

    // The program stops at them, and at the last one because of the first.
    set(cx, "debug.showBreakpointsInOverviewRuler", json!(true));
    wait_for!(|app: &Workbench, _: &App| app.host.is_some());
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| {
        let mut choices = app.choices.iter();
        choices.any(|item| item.title == "Debug Counter")
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.status == Status::Paused && at(app, 2, None).verified == Some(true)
    });
    view.read_with(cx, |app, _| {
        assert!(at(app, 5, None).pending);
        assert_eq!(at(app, 5, None).verified, None);
    });
    draw(cx, "");
    // The debugger can also stop before the number on line 4.
    let free = |app: &Workbench, cx: &App| {
        let editor = app.tabs[app.active].doc().unwrap().editor.entity_id();
        app.point_spaces(editor, cx).len() == 3
    };
    wait_for!(free);
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    draw(cx, "breakpoints-inline");
    inside(cx, 4, 5, left);
    assert!(point_lines(cx).contains(&(4, Some(5))));
    draw(cx, "");
    inside(cx, 4, 5, left);
    assert!(!point_lines(cx).contains(&(4, Some(5))));
    set(cx, "debug.showInlineBreakpointCandidates", json!(false));
    assert!(!view.read_with(cx, free));
    let stopped = |line: usize| {
        move |app: &Workbench, _: &App| {
            app.debug.status == Status::Paused
                && app.debug.frames.first().is_some_and(|f| f.line == line)
        }
    };
    key(cx, "f5");
    wait_for!(stopped(2));
    wait_for!(|app: &Workbench, _: &App| at(app, 5, None).verified == Some(true));
    key(cx, "f5");
    wait_for!(stopped(4));
    let logged = view.read_with(cx, |app, _| {
        let mut output = app.repl.output().iter();
        output.any(|line| line.text.contains("Count 7"))
    });
    assert!(logged);

    // A line above them takes them along. The debugger doesn't know the new
    // text, so none of them counts until it is as before.
    let first = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                editor.update(cx, |state, cx| {
                    state.set_selected_range(0..0, cx);
                    state.insert(text, w, cx);
                });
                app.changed(app.active, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let works = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let points = app.debug.points.iter();
            points.map(|point| point.works()).collect::<Vec<_>>()
        })
    };
    let before = point_lines(cx);
    assert_eq!(works(cx), [Some(true); 5]);
    first(cx, "\n");
    let below: Vec<_> = before.iter().map(|(line, at)| (line + 1, *at)).collect();
    assert_eq!(point_lines(cx), below);
    assert_eq!(works(cx), [Some(false); 5]);
    draw(cx, "breakpoints-moved");
    command(cx, "undo");
    assert_eq!(point_lines(cx), before);
    wait_for!(|app: &Workbench, _: &App| {
        app.debug
            .points
            .iter()
            .all(|point| point.works() == Some(true))
    });

    // The list, its keys and its commands.
    command(cx, "debug.view");
    let choose = |cx: &mut AsyncApp, line: usize, column: Option<usize>| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let row = Row::Source(at(app, line, column).id.clone());
                app.choose_point(row, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    choose(cx, 2, Some(5));
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    draw(cx, "breakpoints-list");
    key(cx, "space");
    assert!(!view.read_with(cx, |app, _| at(app, 2, Some(5)).enabled));
    let remove = if cfg!(target_os = "macos") {
        "cmd-backspace"
    } else {
        "delete"
    };
    key(cx, remove);
    assert_eq!(point_lines(cx), [2, 3, 4, 5].map(|line| (line, None)));
    let chosen = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| match &app.debug.list.chosen {
            Some(Row::Source(id)) => {
                let mut points = app.debug.points.iter();
                points.find(|point| &point.id == id).unwrap().line
            }
            row => panic!("{row:?}"),
        })
    };
    assert_eq!(chosen(cx), 3);
    key(cx, "end");
    assert_eq!(chosen(cx), 5);
    key(cx, "up");
    assert_eq!(chosen(cx), 4);
    key(cx, "enter");
    draw(cx, "");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(!app.points_focused(w));
            assert_eq!(cursor(app, cx).line, 3);
        })
        .unwrap();
    choose(cx, 5, None);
    let groups = |app: &Workbench| app.groups.len();
    let before = view.read_with(cx, |app, _| groups(app));
    key(cx, "alt-enter");
    draw(cx, "");
    assert_eq!(view.read_with(cx, |app, _| groups(app)), before + 1);
    key(cx, "cmd-w");
    draw(cx, "");

    // All off: the program runs to its end.
    let switch_all = "workbench.debug.viewlet.action.toggleBreakpointsActivatedAction";
    command(cx, switch_all);
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.is_inactive && at(app, 5, None).verified.is_none()
    });
    draw(cx, "breakpoints-off");
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    command(cx, switch_all);
    assert!(!view.read_with(cx, |app, _| app.debug.is_inactive));

    // A text is not lost without a question.
    cx.update(answers::install);
    let ask = |cx: &mut AsyncApp, button| {
        let question = "This logpoint has a message that will get lost on remove. \
            Consider disabling the logpoint instead.";
        cx.update(|cx| answers::expect(cx, question, button));
    };
    open(cx, "demo.counter", 0, 0);
    ask(cx, "Disable Logpoint");
    beside(cx, 3, left, plain);
    wait_for!(|app: &Workbench, _: &App| !at(app, 3, None).enabled);
    beside(cx, 3, left, Modifiers::shift());
    ask(cx, "Remove Logpoint");
    beside(cx, 3, left, plain);
    wait_for!(|app: &Workbench, _: &App| lines(app) == [2, 4, 5].map(|line| (line, None)));
    assert!(cx.update(|cx| answers::done(cx)));
    cx.update(|cx| cx.reset_prompt_builder());
    let enabled = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let mut points = app.debug.points.iter();
            points.all(|point| point.enabled)
        })
    };
    command(cx, "workbench.debug.viewlet.action.disableAllBreakpoints");
    assert!(!enabled(cx));
    command(cx, "workbench.debug.viewlet.action.enableAllBreakpoints");
    assert!(enabled(cx));
    command(cx, "workbench.debug.viewlet.action.removeAllBreakpoints");
    assert_eq!(point_lines(cx), []);
    wait_for!(|app: &Workbench, _: &App| app.debug.points.is_empty());
    println!(
        "Verified breakpoints beside and inside of lines, in commands and in their list, one that waits for another, and all of them off."
    );
}
