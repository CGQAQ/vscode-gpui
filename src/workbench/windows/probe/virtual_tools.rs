//! Tasks, a debugger and tests of an extension for a folder that another
//! extension provides. No program of this computer runs for it.
use super::{
    computers::able,
    starting::call,
    virtual_folders::{at, keys, open, package, package_of, row, run, said, shown},
    *,
};
use crate::{host::debug::Status, installed, remote, workbench::terminals::sessions::probe};

const FOLDER: &str = "drawer:/";
const TODAY: &str = "drawer:/notes/today.txt";
const TASKS: &str = "drawer:/.vscode/tasks.json";
const LAUNCH: &str = "drawer:/.vscode/launch.json";

fn titles(app: &Workbench) -> Vec<&str> {
    app.choices.iter().map(|row| &*row.title).collect()
}

/// Chooses a row of the list that comes. No other one of these is in it.
async fn choose(cx: &mut AsyncApp, title: &'static str, never: &[&'static str]) {
    let item = shown(cx, FOLDER, title, |app, _| {
        app.picker.is_some() && titles(app).contains(&title)
    })
    .await;
    with(cx, &item, |app, _, _| {
        let all = titles(app);
        assert!(!all.iter().any(|title| never.contains(title)), "{all:?}");
        app.selected = all.iter().position(|row| *row == title).unwrap();
    });
    keys(cx, &item, &["enter"]);
}

/// Somebody reads what a task does, and lets it run.
async fn agree(cx: &mut AsyncApp, picture: &str) {
    let item = shown(cx, FOLDER, "the question", |app, _| {
        app.tasks.reviewing().is_some()
    })
    .await;
    draw(cx, &item, picture);
    with(cx, &item, |app, _, cx| {
        app.answer_task(app.tasks.reviewing().unwrap(), true, cx)
    });
}

fn writes(text: &'static str) -> impl Fn(&Workbench, &App) -> bool {
    move |app, cx| {
        let term = app.active_terminal();
        term.is_some_and(|term| term.read(cx).contents().contains(text))
    }
}

fn point(app: &Workbench) -> bool {
    let mut points = app.debug.points.iter();
    points.any(|point| point.path == at(app, TODAY) && point.line == 2)
}

pub(super) async fn exercise(cx: &mut AsyncApp) {
    // The folder has extensions of its own. The one with its files comes there
    // from the first window.
    let folder = remote::provided::folder(FOLDER).unwrap();
    let tools = package_of("host/test/provided-tools-fixture");
    for (name, data, set) in [
        ("drawers", package(), installed::without_folder()),
        ("tools", tools, installed::for_workspace(&folder)),
    ] {
        let set = set.unwrap();
        fs::create_dir_all(&set).unwrap();
        fs::write(set.join(format!("test.{name}.vsix")), data).unwrap();
    }
    cx.update(|cx| start(able(), Default::default(), true, None, cx));
    drop(count(cx, 1, "the first window").await);
    let args = ["-r", "--folder-uri", FOLDER].map(Into::into);
    drop(call(cx, "", args.into()).await);
    let item = shown(cx, FOLDER, "the folder and its tools", |app, _| {
        row(app, "drawer:/notes") && app.is_loaded("test.tools")
    })
    .await;

    // Only a task that an extension runs itself is offered.
    let tasks = json!({"version": "2.0.0", "tasks": [
        {"type": "tools", "label": "Shopping", "file": "notes/today.txt", "problemMatcher": "$tools"},
        {"type": "shell", "label": "Build", "command": "make"}
    ]});
    run(cx, &item, "change", json!([TASKS, tasks.to_string()]));
    let config = json!({"configurations": [{
        "type": "tools", "request": "launch", "name": "Shop",
        "program": "/notes/today.txt", "preLaunchTask": "Shopping"
    }]});
    run(cx, &item, "change", json!([LAUNCH, config.to_string()]));
    command(cx, &item, "runTask");
    choose(cx, "Shopping", &["Build", "shell"]).await;
    agree(cx, "virtual-tools-review").await;
    let text = "notes/today.txt:2: Buy Bread";
    shown(cx, FOLDER, "what the task says", writes(text)).await;
    shown(cx, FOLDER, "its problems", |app, _| {
        let path = at(app, TODAY);
        let problems = app.problems.iter();
        problems.filter(|problem| problem.path == path).count() == 2
    })
    .await;
    open(cx, &item, TODAY);
    shown(cx, FOLDER, "the file", |app, _| {
        app.active_path() == Some(&at(app, TODAY))
    })
    .await;
    draw(cx, &item, "virtual-tools-task");
    command(cx, &item, tasks::CONFIGURE);
    choose(cx, "Shopping", &[]).await;
    shown(cx, FOLDER, "the file with tasks", |app, _| {
        app.active_path() == Some(&at(app, TASKS))
    })
    .await;

    // The debugger stops at a line of the file.
    open(cx, &item, TODAY);
    with(cx, &item, |app, _, cx| {
        app.toggle_point(at(app, TODAY), 2, cx);
    });
    command(cx, &item, "debug.start");
    choose(cx, "Shop", &[]).await;
    agree(cx, "").await;
    let stopped = |app: &Workbench, _: &App| {
        let frame = app.debug.frames.first();
        let here = frame.is_some_and(|frame| {
            frame.path.as_deref() == Some(&*at(app, TODAY)) && frame.line == 2
        });
        let mut values = app.debug.variables.values().flatten();
        app.debug.status == Status::Paused
            && here
            && values.any(|value| value.name == "line" && value.value == "Bread")
    };
    shown(cx, FOLDER, "the debugger", stopped).await;
    command(cx, &item, "debug.console");
    shown(cx, FOLDER, "its words", |app, _| {
        let mut lines = app.repl.output().iter();
        lines.any(|line| line.text.contains("Line 2 is Bread."))
    })
    .await;
    draw(cx, &item, "virtual-tools-debug");
    command(cx, &item, "debug.continue");
    shown(cx, FOLDER, "the end", |app, _| {
        app.debug.status == Status::Idle
    })
    .await;

    // Tests say where they fail, and which lines they reach.
    run(cx, &item, "change", json!([TODAY, "Milk\nJam\n"]));
    shown(cx, FOLDER, "the other text", |app, _| {
        app.active_path() == Some(&at(app, TODAY)) && texts(app).contains(&"Milk\nJam\n".into())
    })
    .await;
    command(cx, &item, "testing.runAll");
    shown(cx, FOLDER, "a test that fails", |app, _| {
        let mut all = app.results.runs.messages().into_iter();
        !app.testing.running
            && all.any(|subject| {
                let failure = app.results.runs.failure(&subject);
                failure.is_some_and(|failure| {
                    let at = failure.location.as_ref().and_then(|at| at.path.as_ref());
                    failure.text == "There is no bread." && at == Some(&self::at(app, TODAY))
                })
            })
    })
    .await;
    with(cx, &item, |app, w, cx| {
        app.show_side(Sidebar::Testing, w, cx)
    });
    draw(cx, &item, "virtual-tools-tests");
    command(cx, &item, "testing.coverageAll");
    shown(cx, FOLDER, "the lines that a test reaches", |app, _| {
        app.coverage.files.len() == 1
    })
    .await;
    let id = with(cx, &item, |app, w, cx| {
        let file = &app.coverage.files[0].file;
        assert_eq!(file.path, at(app, TODAY));
        let id = file.id.clone();
        app.open_coverage(&id, w, cx);
        id
    });
    shown(cx, FOLDER, "their colors", move |app, _| {
        app.coverage.selected(&id) && app.coverage.message.is_none()
    })
    .await;
    draw(cx, &item, "virtual-tools-coverage");

    // An extension can write a terminal, and nothing starts a shell.
    let before = with(cx, &item, |app, _, _| {
        drop(app.notices.list.clear());
        app.execute("tools.terminal");
        probe::count(app)
    });
    let text = "Nobody started a program.";
    shown(cx, FOLDER, "a terminal of an extension", writes(text)).await;
    with(cx, &item, |app, _, _| {
        assert_eq!(probe::count(app), before + 1);
        app.send(json!({"type": "command", "id": "tools.terminal", "args": [true]}));
    });
    shown(cx, FOLDER, "what the extension may not do", |app, _| {
        said(
            app,
            "Extensions can't start a shell in a virtual folder yet.",
        )
    })
    .await;
    draw(cx, &item, "virtual-tools-terminal");
    with(cx, &item, |app, _, _| {
        assert_eq!(probe::count(app), before + 1)
    });

    // Changes of an extension, without a repository of Git.
    with(cx, &item, |app, w, cx| {
        app.show_side(Sidebar::Git, w, cx);
        app.execute("tools.changes");
    });
    let row = |app: &Workbench| {
        let entry = app.scm.entries.get(&app.scm.active?)?;
        let group = entry.model.groups.first()?;
        let row = group.resources.first()?;
        let here = row.path == at(app, TODAY) && row.folder == "notes";
        here.then_some((group.handle, row.handle))
    };
    shown(cx, FOLDER, "changes of an extension", move |app, _| {
        row(app).is_some()
    })
    .await;
    with(cx, &item, |app, _, _| {
        let (group, resource) = row(app).unwrap();
        app.send(
            json!({"type":"scm", "op":"resource", "handle":app.scm.active,
            "group":group, "resource":resource}),
        );
    });
    shown(cx, FOLDER, "what is different", |app, _| {
        matches!(app.front_tab(), Some(Tab::Diff(diff, _))
            if diff.title == "today.txt (Changes)" && diff.new_text() == "Milk\nJam\n")
    })
    .await;
    draw(cx, &item, "virtual-tools-changes");

    // Breakpoints come back with the next start.
    drop(item);
    cx.update(super::super::quit);
    restart(cx, true, able()).await;
    shown(cx, FOLDER, "the breakpoint after a restart", |app, _| {
        point(app) && app.is_loaded("test.tools")
    })
    .await;
    println!(
        "Verified tools of extensions in a folder of another one: a task and its problems, a debugger, tests with their places and lines, a terminal without a shell, changes of an extension, and a breakpoint after a restart."
    );
}
