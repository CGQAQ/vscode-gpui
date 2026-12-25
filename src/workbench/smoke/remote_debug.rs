//! Debugging and testing in a window for "another computer". The debugger,
//! its program and the tests say on which side they run.
use super::*;
use crate::{
    remote,
    workbench::{distant::Reach, notices::model::Owner},
};
use gpui::AsyncApp;
use host::debug::Status;

/// The folder as the window knows it, and the other side.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), there)
}

pub(super) fn launch(root: &Path, cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, there) = folder();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test");
    let extension = there.join("server/extensions/test.boxed-1.0.0");
    fs::create_dir_all(&extension).unwrap();
    for name in [
        "package.json",
        "extension.cjs",
        "adapter.cjs",
        "program.cjs",
    ] {
        fs::copy(
            fixtures.join("remote-debug").join(name),
            extension.join(name),
        )
        .unwrap();
    }
    let config = |name: &str, more: Value| {
        let mut all = json!({
            "type": "boxed", "request": "launch", "name": name,
            "program": "${workspaceFolder}/app.js"
        });
        let fields = all.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        all
    };
    let files = there.join("files");
    fs::create_dir_all(files.join(".vscode")).unwrap();
    fs::create_dir_all(files.join("sub")).unwrap();
    fs::write(files.join("app.js"), "// over there\nadd(1, 2);\n").unwrap();
    let all = json!({"version": "0.2.0", "configurations": [
        config("Console", json!({"url": "http://localhost:4321/"})),
        config("Terminal", json!({"console": "integratedTerminal", "cwd": "${workspaceFolder}/sub"})),
    ]});
    fs::write(files.join(".vscode/launch.json"), all.to_string()).unwrap();
    // The window has its own folder with a configuration. Nobody may read it.
    fs::create_dir_all(root.join(".vscode")).unwrap();
    let own = json!({"version": "0.2.0", "configurations": [config("Here", json!({}))]});
    fs::write(root.join(".vscode/launch.json"), own.to_string()).unwrap();
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![fixtures.join("remote-fixture")],
        disable_extensions: false,
    }
}

pub(super) async fn exercise(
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
    let (folder, there) = &folder();
    let app_file = &folder.join("app.js");
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let said = |text: &'static str| {
        move |app: &Workbench, _: &App| {
            app.repl
                .output()
                .iter()
                .any(|line| line.text.contains(text))
        }
    };
    let stopped = |app: &Workbench, _: &App| {
        let frame = app.debug.frames.first();
        app.debug.status == Status::Paused
            && frame.is_some_and(|frame| frame.path.as_ref() == Some(app_file) && frame.line == 2)
    };
    let side = |app: &Workbench, _: &App| {
        let mut all = app.debug.variables.values().flatten();
        all.any(|value| value.name == "side" && value.value == "there")
    };
    let choose = |cx: &mut AsyncApp, title: &'static str| {
        let at = view.update(cx, |app, _| {
            let at = app.choices.iter().position(|choice| choice.title == title);
            app.selected = at.unwrap_or_default();
            at
        });
        assert!(at.is_some(), "{title}");
        key(cx, "enter");
    };

    wait_for!(|app: &Workbench, cx: &App| {
        app.distant.reach() == Reach::Here && answers::done(cx) && app.is_loaded("test.boxed")
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.bottom_height = 300.;
            app.open_file(app_file, None, w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(app_file));
    view.update(cx, |app, cx| app.toggle_point(app_file.clone(), 2, cx));

    // The configurations are those over there, and so is the debugger.
    command(cx, "debug.start");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && app.choices.len() > 1);
    view.read_with(cx, |app, _| {
        assert!(!app.choices.iter().any(|choice| choice.title == "Here"));
    });
    draw(cx, "remote-debug-choices");
    choose(cx, "Console");
    wait_for!(stopped);
    wait_for!(side);
    wait_for!(said(
        "The program runs there. app.js begins with // over there"
    ));
    command(cx, "debug.console");
    // Whether a file exists over there is known a little later.
    view.update(cx, |app, cx| {
        let text = format!("at {}:2:1", remote::label(app_file));
        let _ = app.debug_links(&text);
        cx.notify();
    });
    wait_for!(|app: &Workbench, _: &App| {
        let text = format!("at {}:2:1", remote::label(app_file));
        let (links, all) = app.debug_links(&text);
        all && links.len() == 1
    });
    draw(cx, "remote-debug-stopped");

    // The lines of a file over there are between the instructions.
    command(cx, "debug.action.openDisassemblyView");
    wait_for!(|app: &Workbench, _: &App| !app.debug.disassembly.entries.is_empty());
    draw(cx, "");
    wait_for!(|app: &Workbench, cx: &App| {
        app.line_text(app_file, 1, cx) == Ok("add(1, 2);".into())
    });
    draw(cx, "remote-debug-disassembly");
    command(cx, "debug.stopAll");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);

    // A program in a terminal needs a review that names the computer.
    command(cx, "debug.selectAndStart");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && app.choices.len() > 1);
    choose(cx, "Terminal");
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    draw(cx, "remote-debug-review");
    view.update(cx, |app, cx| {
        assert!(app.active_terminal().is_none());
        app.answer_task(app.tasks.reviewing().unwrap(), true, cx)
    });
    wait_for!(|app: &Workbench, cx: &App| {
        app.active_terminal().is_some_and(|term| {
            let term = term.read(cx);
            let text = "Debugged there yes two words clean sub";
            term.is_far() && term.contents().contains(text)
        })
    });
    wait_for!(said("The program has a number: true."));
    wait_for!(stopped);
    draw(cx, "remote-debug-terminal");
    command(cx, "debug.stopAll");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.status == Status::Idle && app.active_terminal().is_none()
    });

    // Tests run there, and the places of their messages are files there.
    command(cx, "testing.runAll");
    let failed = |app: &Workbench, _: &App| {
        let mut all = app.results.runs.messages().into_iter();
        all.any(|subject| {
            let failure = app.results.runs.failure(&subject);
            failure.is_some_and(|failure| {
                let at = failure.location.as_ref().and_then(|at| at.path.as_ref());
                failure.text == "Failed there" && at == Some(app_file)
            })
        })
    };
    wait_for!(failed);
    wait_for!(|app: &Workbench, _: &App| !app.testing.running);
    draw(cx, "remote-debug-tests");

    // Coverage colours the lines of the file over there.
    command(cx, "testing.coverageAll");
    wait_for!(|app: &Workbench, _: &App| app.coverage.files.len() == 1);
    let id = view.read_with(cx, |app, _| {
        assert_eq!(&app.coverage.files[0].file.path, app_file);
        app.coverage.files[0].file.id.clone()
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_coverage(&id, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.coverage.selected(&id));
    wait_for!(|app: &Workbench, _: &App| app.coverage.message.is_none());
    draw(cx, "remote-debug-coverage");

    // After a change over there the numbers belong to an older text.
    fs::write(
        there.join("files/app.js"),
        "// changed there\nadd(1, 2, 3);\n",
    )
    .unwrap();
    wait_for!(|app: &Workbench, _: &App| !app.coverage.selected(&id));

    // A new server doesn't know what the old one ran. Nothing starts before
    // the window is connected again.
    command(cx, "debug.selectAndStart");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && app.choices.len() > 1);
    choose(cx, "Console");
    wait_for!(stopped);
    view.read_with(cx, |app, _| app.execute("remote-test.restart"));
    wait_for!(|app: &Workbench, _: &App| {
        app.distant.reach() == Reach::Lost && app.debug.status == Status::Idle
    });
    let runs = view.read_with(cx, |app, _| app.results.runs.len());
    for id in ["debug.start", "testing.runAll"] {
        command(cx, id);
        view.update(cx, |app, _| {
            let mut all = app.notices.list.items().iter();
            let text = "This window isn't connected to Test: box.";
            assert!(all.any(|notice| notice.text.raw == text), "{id}");
            assert!(app.picker.is_none() && app.debug.status == Status::Idle);
            assert_eq!(app.results.runs.len(), runs);
        });
    }
    draw(cx, "remote-debug-lost");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let id = app.notices.list.owned(Owner::Connection).unwrap();
            let buttons = &app.notices.list.get(id).unwrap().buttons;
            let ix = buttons.iter().position(|button| button.label == "Retry");
            app.press_notice(id, ix.unwrap(), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.distant.reach() == Reach::Here && app.is_loaded("test.boxed")
    });
    command(cx, "debug.start");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && app.choices.len() > 1);
    choose(cx, "Console");
    wait_for!(stopped);
    command(cx, "debug.stopAll");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == Status::Idle);
    println!(
        "Verified debugging and testing in a folder on another computer: its configurations, a debugger and a terminal there, breakpoints, links, instructions, tests and coverage of files there."
    );
}
