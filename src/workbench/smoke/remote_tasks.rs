//! Tasks of a window for "another computer". Their programs print on which
//! side they run, so one of this computer would show up at once.
use super::*;
use crate::{
    remote,
    workbench::{distant::Reach, terminals::profiles},
};
use gpui::AsyncApp;

/// The folder as the window knows it, and where it really is.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let real = there.join("files");
    let path = real.to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), real)
}

pub(super) fn launch(root: &Path, cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, there) = folder();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    let node = std::env::var("CODE_GPUI_NODE").expect("a program that both sides have");
    let shell = fixture.join("shell.mjs");
    let shell = shell.to_str().unwrap().replace('\\', "/");
    let pattern = json!({"regexp": "^(.+):(\\d+): (.*)$", "file": 1, "line": 2, "message": 3});
    let matcher =
        json!({"owner": "box", "fileLocation": ["relative", "${cwd}"], "pattern": pattern});
    let tasks = json!({"version": "2.0.0", "tasks": [
        {
            "label": "Pack", "type": "shell", "command": "pack ${env:CODE_GPUI_SIDE}",
            "group": {"kind": "build", "isDefault": true}, "problemMatcher": []
        },
        {
            "label": "Check", "type": "process", "command": node, "args": [shell, "for ${workspaceFolderBasename}"],
            "options": {"cwd": "${workspaceFolder}/deep"},
            "group": {"kind": "test", "isDefault": true}, "problemMatcher": matcher
        },
        {
            "label": "Watch", "type": "shell", "command": "watch ${env:CODE_GPUI_SIDE}",
            "problemMatcher": [], "runOptions": {"runOn": "folderOpen"}
        }
    ]});
    fs::create_dir_all(there.join("deep")).unwrap();
    fs::create_dir_all(there.join(".vscode")).unwrap();
    fs::write(there.join("deep/notes.txt"), "one\ntwo\nthree\n").unwrap();
    fs::write(there.join(".vscode/tasks.json"), tasks.to_string()).unwrap();
    // The window has its own folder with tasks. Nobody may read them.
    fs::create_dir_all(root.join(".vscode")).unwrap();
    let own = json!({"version": "2.0.0", "tasks": [{
        "label": "Here", "type": "process", "command": "here",
        "group": {"kind": "build", "isDefault": true}
    }]});
    fs::write(root.join(".vscode/tasks.json"), own.to_string()).unwrap();
    // Both sides have the same system here, and so the same names of settings.
    let settings = json!({
        (profiles::key("defaultProfile")): "Usual",
        (profiles::key("profiles")): { "Usual": {"path": node, "args": [shell, "usual"]} },
    });
    let profile = root.with_file_name("remote-tasks-profile");
    fs::create_dir_all(&profile).unwrap();
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![fixture],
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let answer = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| {
            app.answer_task(app.tasks.reviewing().unwrap(), true, cx)
        });
    };
    let said = |text: &'static str| {
        move |app: &Workbench, _: &App| {
            let log = app.channels.items.get("tasks");
            log.is_some_and(|log| log.text().contains(text))
        }
    };
    let term = |app: &Workbench| app.active_terminal().cloned();
    let says = |text: &'static str| {
        move |app: &Workbench, cx: &App| {
            term(app).is_some_and(|term| term.read(cx).contents().contains(text))
        }
    };
    let type_in = |cx: &mut AsyncApp, text: &str| {
        view.update(cx, |app, cx| {
            term(app).unwrap().update(cx, |term, cx| {
                term.run_text(text, true, false, cx);
            });
        });
    };

    wait_for!(|app: &Workbench, cx: &App| {
        app.distant.reach() == Reach::Here && answers::done(cx) && app.is_settled()
    });
    view.update(cx, |app, cx| {
        app.bottom_height = 420.;
        cx.notify();
    });
    let choose = |cx: &mut AsyncApp, title: &'static str| {
        let row = view.read_with(cx, |app, _| {
            let mut rows = app.choices.iter();
            let row = rows.position(|row| row.title == title);
            row.unwrap_or_else(|| {
                let rows: Vec<_> = app.choices.iter().map(|row| row.title.clone()).collect();
                panic!("{title} is not in {rows:?}")
            })
        });
        view.downgrade()
            .update_in(cx, |app, w, cx| app.choose(row, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let lists = |app: &Workbench, _: &App| matches!(app.picker, Some(Picker::TaskConfig(_)));

    // One that starts with the folder waits until the user has seen it.
    wait_for!(|app: &Workbench, _: &App| app.pending_folder_tasks() == 1);
    run(cx, tasks::MANAGE);
    draw(cx, "remote-tasks-waiting");
    choose(cx, "Review Watch");
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    answer(cx);
    wait_for!(says("watch there"));
    type_in(cx, "exit 0");
    wait_for!(said("#1 Watch ended."));
    view.read_with(cx, |app, _| assert_eq!(app.pending_folder_tasks(), 0));

    // The usual shell over there gets the line, with a variable that only that side has.
    run(cx, "buildTask");
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    draw(cx, "remote-tasks-review");
    answer(cx);
    wait_for!(says("there 80x24 usual -c"));
    wait_for!(says("pack there"));
    view.read_with(cx, |app, cx| {
        let term = term(app).unwrap();
        assert!(term.read(cx).is_far() && term.read(cx).pid().is_none());
    });
    type_in(cx, "exit 3");
    wait_for!(said("#2 Pack ended with exit code 3."));

    // A program of its own, and an error in a file over there.
    run(cx, "testTask");
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    answer(cx);
    // The panel is open already, so the program gets its real size at once.
    wait_for!(|app: &Workbench, cx: &App| {
        let text = term(app).map(|term| term.read(cx).contents());
        let mut lines = text.iter().flat_map(|text| text.lines());
        lines.any(|line| line.starts_with("there ") && line.trim_end().ends_with(" for files"))
    });
    type_in(cx, "print notes.txt:2: This is wrong.");
    let notes = &folder.join("deep").join("notes.txt");
    wait_for!(|app: &Workbench, _: &App| {
        let mut all = app.problems.iter();
        all.any(|problem| &problem.path == notes && problem.message == "This is wrong.")
    });
    draw(cx, "remote-tasks");
    type_in(cx, "exit 0");
    wait_for!(said("#3 Check ended."));
    run(cx, "problems");
    draw(cx, "remote-tasks-problems");

    // A key can name its task, and another one stops it.
    let press = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.invoke_binding(id, Some(json!("Check")), None, w, cx);
            })
            .unwrap();
    };
    press(cx, "workbench.action.tasks.runTask");
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    answer(cx);
    wait_for!(said("#4 Check started."));
    wait_for!(|app: &Workbench, cx: &App| {
        term(app).is_some_and(|term| term.read(cx).number().is_some())
    });
    press(cx, "workbench.action.tasks.terminate");
    wait_for!(said("#4 Check was cancelled."));

    // The dialogs change the file over there.
    let file = there.join(".vscode/tasks.json");
    let read = || -> Value { serde_json::from_slice(&fs::read(&file).unwrap()).unwrap() };
    let wanted = folder.join(".vscode").join("tasks.json");
    run(cx, tasks::DEFAULT_BUILD);
    wait_for!(lists);
    draw(cx, "remote-tasks-default");
    choose(cx, "Watch");
    choose(cx, "Save Task Configuration");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(wanted.as_path()));
    let group = json!({"kind": "build", "isDefault": true});
    assert_eq!(read()["tasks"][2]["group"], group);
    assert_eq!(read()["tasks"][0]["group"]["isDefault"], false);
    // The tab shows what another program writes, and so does the next dialog.
    let other =
        json!({"version": "2.0.0", "tasks": [{"label": "Other", "type": "shell", "command": "a"}]});
    fs::write(&file, other.to_string()).unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs[app.active].doc();
        doc.is_some_and(|doc| doc.text.contains("Other"))
    });
    run(cx, tasks::DEFAULT_TEST);
    wait_for!(lists);
    choose(cx, "Other");
    choose(cx, "Save Task Configuration");
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs[app.active].doc();
        doc.is_some_and(|doc| doc.text.contains("isDefault"))
    });
    let group = json!({"kind": "test", "isDefault": true});
    assert_eq!(read()["tasks"][0]["group"], group);

    // A new file with tasks is over there, too.
    run(cx, "close");
    fs::remove_file(&file).unwrap();
    run(cx, tasks::CONFIGURE);
    wait_for!(lists);
    choose(cx, "Create Shell Task…");
    for text in ["Fresh", "echo Hello"] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = app.query.clone();
                query.update(cx, |query, cx| query.replace_all(text, w, cx));
            })
            .unwrap();
        key(cx, "enter");
        draw(cx, "");
    }
    assert!(!file.exists());
    choose(cx, "Save Task Configuration");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(wanted.as_path()));
    assert_eq!(read()["tasks"][0]["command"], "echo Hello");
    draw(cx, "remote-tasks-file");
    println!(
        "Verified tasks of a folder on another computer: one that starts with the folder, the usual shell and a program there, errors in files there, an end by a key, the dialogs for default tasks, and a new file with tasks."
    );
}
