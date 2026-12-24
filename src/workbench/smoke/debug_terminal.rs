//! The only process approved here is a local, in-tree Node fixture.
use super::*;
use host::debug::Status;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![file.to_owned().into()],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/debug-terminal-fixture"),
        ],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut gpui::AsyncApp,
    draw: impl Fn(&mut gpui::AsyncApp, &str),
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("gpui.debug-terminal-fixture"));
    let command = |cx: &mut gpui::AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    for attempt in 0..4 {
        command(cx, "debug.start");
        wait_until!(view, cx, |app: &Workbench, _: &App| app.picker.is_some()
            && app
                .choices
                .iter()
                .any(|choice| choice.title == "Reviewed terminal"));
        key(cx, "enter");
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .tasks
            .reviewing()
            .is_some());
        let review = view.read_with(cx, |app, _| {
            assert!(app.active_terminal().is_none());
            app.tasks.reviewing().unwrap()
        });
        if attempt == 0 {
            draw(cx, "debug-terminal-review");
            view.update(cx, |app, cx| app.answer_task(review, false, cx));
            wait_until!(view, cx, |app: &Workbench, _: &App| app.debug.status
                == Status::Running
                && app.output.iter().any(|s| s.contains("\"succeeded\":false")));
        } else if attempt > 1 {
            view.update(cx, |app, cx| app.answer_task(review, true, cx));
            wait_until!(view, cx, |app: &Workbench, cx: &App| {
                let Some(term) = app.active_terminal() else {
                    return false;
                };
                let Some(pid) = term.read(cx).pid() else {
                    return false;
                };
                app.debug.status == Status::Running
                    && term
                        .read(cx)
                        .contents()
                        .contains(&format!("Fixture ready {pid}"))
                    && app
                        .output
                        .iter()
                        .any(|s| s.contains(&format!("\"processId\":{pid}")))
            });
            if attempt == 2 {
                view.read_with(cx, |app, _| assert!(!app.may_move_terminal()));
                draw(cx, "debug-terminal");
                view.update(cx, |app, cx| {
                    app.active_terminal()
                        .unwrap()
                        .update(cx, |term, cx| term.send_text("\r".into(), cx));
                });
                wait_until!(view, cx, |app: &Workbench, cx: &App| app
                    .active_terminal()
                    .is_some_and(|t| t.read(cx).pid().is_none()
                        && t.read(cx).contents().contains("Fixture complete")));
            }
        }
        #[cfg(unix)]
        let process = view.read_with(cx, |app, cx| {
            app.active_terminal().and_then(|t| t.read(cx).pid())
        });
        command(cx, "debug.stopAll");
        wait_until!(view, cx, |app: &Workbench, _: &App| app.debug.status
            == Status::Idle
            && app.active_terminal().is_none()
            && !app.tasks.busy());
        #[cfg(unix)]
        if let Some(pid) = process {
            wait_until!(view, cx, |_: &Workbench, _: &App| {
                // SAFETY: signal zero only queries the disposable fixture PID.
                unsafe {
                    libc::kill(pid as i32, 0) == -1
                        && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
                }
            });
        }
        view.update(cx, |app, cx| {
            app.answer_task(review, true, cx);
            assert!(app.active_terminal().is_none());
        });
    }
    // One outside of the app needs the same review. The check does not open it.
    view.update(cx, |app, _| app.output.clear());
    command(cx, "debug.start");
    let outside = |choice: &picker::Choice| choice.title == "Terminal outside";
    wait_until!(view, cx, |app: &Workbench, _: &App| app.picker.is_some()
        && app.choices.iter().any(outside));
    view.update(cx, |app, _| {
        app.selected = app.choices.iter().position(outside).unwrap();
    });
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .tasks
        .reviewing()
        .is_some());
    draw(cx, "debug-terminal-outside");
    view.update(cx, |app, cx| {
        let review = app.tasks.reviewing().unwrap();
        app.answer_task(review, true, cx);
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| app.debug.status
        == Status::Running
        && (app.output.iter())
            .any(|s| s.contains("\"succeeded\":true,\"body\":{}")));
    view.update(cx, |app, _| {
        assert!(app.active_terminal().is_none());
        let [program] = &app.explorer.shown[..] else {
            panic!("{:?}", app.explorer.shown);
        };
        assert!(program.file_stem().is_some_and(|name| name == "node"));
    });
    command(cx, "debug.stopAll");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.debug.status
        == Status::Idle);
    println!(
        "Verified reviewed DAP terminal declines, cancellation, literal args, working directory, environment, process ID, input, exit and stop, and one outside of the app."
    );
}
