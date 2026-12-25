//! The list of tasks: what ran last, the tasks of the file and those of
//! extensions, the question how to read the output of a task, unsaved files
//! before it and the notification after it.
use super::*;
use gpui::AsyncApp;

const TASKS: &str = r#"{
    // Chores of this house
    "version": "2.0.0",
    "tasks": [
        {
            "label": "Bake the bread", "type": "process", "command": "node", "args": ["-e", "console.log('Fresh ' + 'bread')"],
            "detail": "Flour, water and salt", "icon": { "id": "flame", "color": "terminal.ansiYellow" }, "problemMatcher": []
        },
        {
            "label": "Sweep the floor", "type": "process", "command": "node", "args": ["-e", "console.log('Swept ' + 'clean')"]
        }
    ]
}
"#;
const NOTHING: &str = "Never scan the task output for this task";

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::write(root.join(".vscode/tasks.json"), TASKS).unwrap();
    let settings = json!({"task.saveBeforeRun":"prompt","task.notifyWindowOnTaskCompletion":0,"task.verboseLogging":true});
    fs::write(
        settings::profile().unwrap().join("settings.json"),
        settings.to_string(),
    )
    .unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![file.to_owned().into()],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/tasks-extension"),
        ],
    }
}

/// The rows with their groups.
fn rows(app: &Workbench) -> Vec<(&str, &str)> {
    let Some(Picker::Extension {
        items: Some(items), ..
    }) = &app.picker
    else {
        return vec![];
    };
    let row = |row: &Choice| {
        let item = items.iter().find(|item| item.handle == row.index)?;
        Some((item.group.as_deref().unwrap_or_default(), &*item.label))
    };
    app.choices.iter().filter_map(row).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    file: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    cx.update(answers::install_all);
    let tasks = root.join(".vscode/tasks.json");
    let run = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("runTask"), w, cx))
            .unwrap();
    };
    let has = |group: &'static str, label: &'static str| {
        move |app: &Workbench, _: &App| rows(app).contains(&(group, label))
    };
    let choose = |cx: &mut AsyncApp, label: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let row = app.choices.iter().position(|row| row.title == label);
                app.choose(row.unwrap(), w, cx);
            })
            .unwrap();
    };
    let approve = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| {
            app.answer_task(app.tasks.reviewing().unwrap(), true, cx)
        });
    };
    let reviews = |app: &Workbench, _: &App| app.tasks.reviewing().is_some();
    let told = |app: &Workbench| app.tasks.told.len();

    // No extension had to start for its row.
    run(cx);
    wait_for!(has("contributed", "gpui-greeting"));
    view.read_with(cx, |app, _| {
        let wanted = [
            ("configured", "Bake the bread"),
            ("configured", "Sweep the floor"),
        ];
        assert_eq!(rows(app)[..2], wanted);
        assert_eq!(rows(app).last().unwrap().1, "Show All Tasks...");
    });
    draw(cx, "task-list");

    // Its file gets the answer, and nothing else changes there.
    choose(cx, "Sweep the floor");
    wait_for!(has("associate", "Go problems"));
    draw(cx, "task-list-question");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].text().unwrap().editor.clone();
            editor.update(cx, |editor, cx| editor.replace("changed ", w, cx));
        })
        .unwrap();
    draw(cx, "");
    let save = if cfg!(windows) { "&Save" } else { "Save" };
    cx.update(|cx| answers::expect(cx, "Save all editors?", save));
    choose(cx, NOTHING);
    wait_for!(reviews);
    assert!(fs::read_to_string(file).unwrap().contains("changed "));
    let text = fs::read_to_string(&tasks).unwrap();
    assert_eq!(text.matches(r#""problemMatcher": []"#).count(), 2);
    assert!(text.starts_with("{\n    // Chores of this house\n"));
    approve(cx);
    wait_for!(
        |app: &Workbench, _: &App| !app.tasks.busy() && app.active_path() == Some(tasks.as_path())
    );
    draw(cx, "task-list-answer");

    // The next time it is at the top. The kind of the extension has a list of its own.
    run(cx);
    wait_for!(has("recently used", "Sweep the floor"));
    draw(cx, "task-list-recent");
    choose(cx, "gpui-greeting");
    wait_for!(|app: &Workbench, _: &App| rows(app).iter().any(|row| row.1.starts_with("Go back")));
    view.read_with(cx, |app, _| assert!(rows(app).len() > 1, "{:?}", rows(app)));
    draw(cx, "task-list-kind");
    let last = view.read_with(cx, |app, _| app.choices.last().unwrap().title.clone());
    choose(cx, &last);
    wait_for!(has("configured", "Bake the bread"));

    // Somebody who uses another program hears of the end.
    let (before, away) = view
        .downgrade()
        .update_in(cx, |app, w, _| (told(app), !app.is_in_use(w)))
        .unwrap();
    choose(cx, "Bake the bread");
    wait_for!(reviews);
    approve(cx);
    wait_for!(|app: &Workbench, _: &App| {
        let log = app.channels.items.get("tasks");
        !app.tasks.busy() && log.is_some_and(|log| log.text().contains("#2 Bake the bread ended."))
    });
    view.read_with(cx, |app, _| {
        assert_eq!(told(app), before + usize::from(away));
        if away {
            let text = app.tasks.told.last().unwrap();
            assert!(text.starts_with(r#"Task "Bake the bread" finished in "#));
        }
        let log = app.channels.items["tasks"].text();
        assert!(
            log.contains("[info] Task Event kind: processStarted"),
            "{log}"
        );
    });
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified the list of tasks, its question about the output, saved files, the last tasks and the notification at the end."
    );
}
