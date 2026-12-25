//! Drives the actual Run and Debug controls through GPUI's keyboard dispatch.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::debug::{DataEdit, DataField};
use super::*;
use gpui::{App, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point, px};
use gpui_kit::component::input::{GutterColumn, InputHitArea};

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut gpui::AsyncApp,
) {
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/counter-debug");
    let program = root.join("demo.counter");
    std::fs::create_dir_all(root.join(".vscode")).unwrap();
    let mut launch = crate::jsonc::read(&sample.join(".vscode/launch.json"), Value::Null).unwrap();
    launch["configurations"][0]["preLaunchTask"] = json!("Prepare debugger");
    launch["configurations"][0]["postDebugTask"] = json!("Finish debugger");
    std::fs::write(root.join(".vscode/launch.json"), launch.to_string()).unwrap();
    std::fs::write(root.join(".vscode/tasks.json"), json!({
        "version": "2.0.0",
        "tasks": [
            {"label":"Prepare debugger","type":"process","command":"node","args":["-e","console.log('Before launch')"]},
            {"label":"Finish debugger","type":"process","command":"node","args":["-e","console.log('After stop')"]}
        ]
    }).to_string()).unwrap();
    std::fs::copy(sample.join("demo.counter"), &program).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.toast = None;
            app.open_file(
                &program,
                Some(Pos {
                    line: 2,
                    character: 0,
                }),
                w,
                cx,
            );
        })
        .unwrap();
    let key = |cx: &mut gpui::AsyncApp, key: &'static str| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(smoke::keystroke(key, cx), cx)
            })
            .unwrap();
    };
    macro_rules! wait {
        ($condition:expr) => {{
            // A busy computer needs its time.
            for _ in 0..375 {
                if view.read_with(cx, |app, _| ($condition)(app)) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
            }
            view.read_with(cx, |app, cx: &App| {
                assert!(
                    ($condition)(app),
                    "{}: {:?} {:?} points={:?}, status={:?}, doc={:?}",
                    stringify!($condition),
                    app.repl.output(),
                    app.output,
                    app.debug.points,
                    app.debug.status,
                    app.tabs
                        .get(app.active)
                        .and_then(Tab::doc)
                        .map(|doc| (doc.selection, doc.current_selection(cx)))
                );
            });
        }};
    }

    // The extension names the language of the file.
    wait!(|app: &Workbench| app.tabs[app.active].doc().map(Document::language) == Some("counter"));
    key(cx, "f9");
    wait!(|app: &Workbench| app.debug.points.iter().any(|bp| bp.line == 3));
    for (command, value) in [
        ("debug.condition", "count == 7"),
        ("debug.hitCondition", "1"),
        ("debug.logMessage", "Count {count}"),
        ("debug.logMessage", ""),
    ] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd(command), w, cx);
                let input = app.debug.widget.as_ref().unwrap().input.clone();
                if value.is_empty() {
                    assert_eq!(input.read(cx).value().as_ref(), "Count {count}");
                }
                input.update(cx, |q, cx| q.set_value(value, w, cx));
            })
            .unwrap();
        key(cx, "enter");
        wait!(
            |app: &Workbench| app.debug.points.iter().any(|bp| bp.line == 3
                && match command {
                    "debug.condition" => bp.condition.as_deref() == Some(value),
                    "debug.hitCondition" => bp.hit_condition.as_deref() == Some(value),
                    _ => bp.log_message.as_deref().unwrap_or_default() == value,
                })
        );
    }
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("debug.watchAdd"), w, cx);
            assert!(matches!(&app.picker, Some(Picker::Debug(_))));
        })
        .unwrap();
    for ch in ["c", "o", "u", "n", "t", "enter"] {
        key(cx, ch);
    }
    let watching = |app: &Workbench, expected: &str| {
        app.debug
            .watches
            .first()
            .is_some_and(|watch| watch.name == "count" && watch.value == expected)
    };
    wait!(|app: &Workbench| watching(app, "Not available"));
    key(cx, "f5");
    wait!(|app: &Workbench| app.picker.is_some()
        && app.choices.iter().any(|item| item.title == "Debug Counter"));
    key(cx, "enter");
    wait!(|app: &Workbench| app.tasks.reviewing().is_some());
    view.update(cx, |app, cx| {
        assert!(app.debug.status == host::debug::Status::Idle);
        app.answer_task(app.tasks.reviewing().unwrap(), true, cx);
    });
    wait!(|app: &Workbench| !app.tasks.busy() && app.tasks.contains("Before launch"));
    let count = |app: &Workbench| {
        app.debug
            .variables
            .get(&1)
            .and_then(|items| items.first())
            .map(|item| item.value.clone())
    };
    wait!(|app: &Workbench| count(app).as_deref() == Some("0") && watching(app, "0"));
    key(cx, "f10");
    wait!(|app: &Workbench| count(app).as_deref() == Some("2") && watching(app, "2"));
    key(cx, "f5");
    wait!(|app: &Workbench| count(app).as_deref() == Some("7") && watching(app, "7"));
    view.read_with(cx, |app, _| {
        assert_eq!(app.debug.reason.as_deref(), Some("breakpoint"));
        assert_eq!(app.debug.frames[0].line, 3);
        assert_eq!(app.tabs[app.active].doc().unwrap().selection.1.line, 2);
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("debug.evaluate"), w, cx);
        })
        .unwrap();
    let menu = |app: &Workbench| {
        app.repl
            .menu
            .as_ref()
            .is_some_and(|m| m.items.first().is_some_and(|i| i.label == "count"))
    };
    key(cx, "c");
    key(cx, "o");
    wait!(menu);
    key(cx, "escape");
    view.read_with(cx, |app, cx| {
        assert!(app.repl.menu.is_none());
        assert_eq!(app.repl.input.read(cx).value().as_ref(), "co");
    });
    key(cx, "ctrl-space");
    wait!(menu);
    handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.render_to_image()
                .unwrap()
                .save("target/smoke/debug-console.png")
                .unwrap();
        })
        .unwrap();
    key(cx, "tab");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.repl.input.read(cx).value().as_ref(), "count");
        assert!(app.repl.menu.is_none());
    });
    key(cx, "enter");
    wait!(|app: &Workbench| app.repl.output().back().is_some_and(|v| v == "7"));
    key(cx, "up");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.repl.input.read(cx).value().as_ref(), "count")
    });
    key(cx, "down");
    view.read_with(cx, |app, cx| {
        assert!(app.repl.input.read(cx).value().is_empty())
    });
    println!(
        "Verified inline debug console, adapter suggestions, Tab, Escape, evaluation and history."
    );
    handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.render_to_image()
                .unwrap()
                .save("target/smoke/debug.png")
                .unwrap();
        })
        .unwrap();
    for (parent, value) in [(Some(1), "23"), (None, "7")] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.edit_debug_value(parent, "count", w, cx);
                assert!(matches!(&app.picker, Some(Picker::Debug(_))));
                app.query.update(cx, |q, cx| q.set_value(value, w, cx));
            })
            .unwrap();
        key(cx, "enter");
        wait!(|app: &Workbench| count(app).as_deref() == Some(value) && watching(app, value));
    }
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let target = app
                .debug
                .data_target(Some(1), &app.debug.variables[&1][0])
                .unwrap();
            app.add_data(&target, w, cx);
        })
        .unwrap();
    wait!(|app: &Workbench| app.picker.is_some()
        && app
            .choices
            .iter()
            .any(|item| item.title == "Break on Value Change"));
    key(cx, "enter");
    wait!(|app: &Workbench| app
        .debug
        .data
        .first()
        .is_some_and(|bp| bp.verified == Some(true)
            && bp.access_type == Some(host::debug::AccessType::Write)));
    let id = view.read_with(cx, |app, _| app.debug.data[0].id.clone());
    let edit = |cx: &mut gpui::AsyncApp, field| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.edit_data(&DataEdit::at(&id, field), w, cx);
                if field == DataField::Condition {
                    assert!(matches!(&app.picker, Some(Picker::Debug(_))));
                    app.query
                        .update(cx, |q, cx| q.set_value("count == 4", w, cx));
                }
            })
            .unwrap();
    };
    edit(cx, DataField::Enabled);
    wait!(|app: &Workbench| !app.debug.data[0].enabled);
    edit(cx, DataField::Enabled);
    wait!(|app: &Workbench| app.debug.data[0].verified == Some(true));
    edit(cx, DataField::Condition);
    key(cx, "enter");
    wait!(
        |app: &Workbench| app.debug.data[0].condition.as_deref() == Some("count == 4")
            && app.debug.data[0].verified == Some(true)
    );
    key(cx, "f5");
    wait!(
        |app: &Workbench| app.debug.reason.as_deref() == Some("data breakpoint")
            && count(app).as_deref() == Some("4")
            && watching(app, "4")
    );
    view.read_with(cx, |app, _| assert_eq!(app.debug.frames[0].line, 5));
    handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.render_to_image()
                .unwrap()
                .save("target/smoke/data-breakpoints.png")
                .unwrap();
        })
        .unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let row = debug::list::Row::Data(id.clone());
            app.row_command(debug::list::REMOVE, &row, w, cx);
        })
        .unwrap();
    wait!(|app: &Workbench| app.debug.data.is_empty() && app.debug.points.len() == 1);
    println!(
        "Verified native data breakpoint creation, access choice, condition, pause and removal."
    );
    key(cx, "shift-f5");
    wait!(
        |app: &Workbench| app.debug.status == host::debug::Status::Idle
            && watching(app, "Not available")
    );
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("debug.watchClear"), w, cx);
            assert!(app.debug.watches.is_empty());
        })
        .unwrap();
    wait!(|app: &Workbench| app.tasks.reviewing().is_some());
    view.update(cx, |app, cx| {
        app.answer_task(app.tasks.reviewing().unwrap(), true, cx)
    });
    wait!(|app: &Workbench| !app.tasks.busy() && app.tasks.contains("After stop"));
    // The editor knows the place of a line only once it was drawn.
    let mut laid_out = false;
    for _ in 0..375 {
        laid_out = handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let app = view.read(cx);
                let doc = app.tabs[app.active].doc();
                doc.is_some_and(|doc| doc.editor.read(cx).row_bounds(2).is_some())
            })
            .unwrap();
        if laid_out {
            break;
        }
        let executor = cx.background_executor();
        executor.timer(Duration::from_millis(40)).await;
    }
    assert!(laid_out, "line 3 isn't on the screen");
    // Click the actual icon column to clear the breakpoint set with F9.
    cx.update(|cx| {
        smoke::answers::install(cx);
        smoke::answers::expect(
            cx,
            "This breakpoint has a condition that will get lost on remove. Consider disabling the breakpoint instead.",
            "Remove Breakpoint",
        );
    });
    handle
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let app = view.read(cx);
            let editor = app.tabs[app.active].doc().unwrap().editor.read(cx);
            let row = editor.row_bounds(2).unwrap();
            let position = (0..100)
                .map(|x| point(row.origin.x + px(x as f32), row.center().y))
                .find(|p| {
                    matches!(
                        editor.hit_test(*p).map(|hit| hit.area),
                        Some(InputHitArea::Gutter {
                            column: Some(GutterColumn::Icons),
                            ..
                        })
                    )
                })
                .expect("breakpoint icon column");
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
        })
        .unwrap();
    wait!(|app: &Workbench| app.debug.points.is_empty());
    cx.update(|cx| cx.reset_prompt_builder());
    key(cx, "cmd-w");
}
