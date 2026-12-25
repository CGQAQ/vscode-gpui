//! Tasks of the user, their log, the groups clean and rebuild, and running the
//! task of a terminal again.
use super::*;
use gpui::AsyncApp;

fn task(label: &str, code: i32, fields: Value) -> Value {
    let script = format!("console.log('This is {label}'); process.exitCode = {code}");
    let mut task = json!({"label":label,"type":"process","command":"node","args":["-e",script],"problemMatcher":[]});
    let fields = fields.as_object().unwrap().clone();
    task.as_object_mut().unwrap().extend(fields);
    task
}

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    fs::create_dir_all(root.join(".vscode")).unwrap();
    let tasks = [
        task(
            "Sweep",
            2,
            json!({"group":"clean","presentation":{"reveal":"never"}}),
        ),
        task("Again", 0, json!({"group":"rebuild"})),
    ];
    let text = json!({"version":"2.0.0","tasks":tasks}).to_string();
    fs::write(root.join(".vscode/tasks.json"), text).unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![file.to_owned().into()],
        extensions: vec![],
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let native = |cx: &mut AsyncApp, id: &'static str| {
        let done = view
            .downgrade()
            .update_in(cx, |app, w, cx| app.native_command(id, &Value::Null, w, cx));
        assert!(done.unwrap());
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

    // The file of the user begins without tasks.
    run(cx, tasks::USER);
    let path = settings::profile().unwrap().join("tasks.json");
    let path = workspace::canonicalize(path).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), tasks::EMPTY);
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(path.as_path()));
        assert!(!app.task_command_listed(tasks::WORKSPACE));
        assert!(!app.task_command_listed(tasks::RERUN));
    });
    draw(cx, "user-tasks");
    let own = task("Greet", 0, json!({"presentation":{"panel":"new"}}));
    let text = json!({"version":"2.0.0","tasks":[own]}).to_string();
    fs::write(&path, text).unwrap();

    // They run beside the ones of the folder.
    run(cx, "runTask");
    wait_for!(|app: &Workbench, _: &App| app.choices.len() >= 3);
    draw(cx, "user-task-list");
    let greet = view.read_with(cx, |app, _| {
        let row = app.choices.iter().position(|row| row.title == "Greet");
        let row = row.unwrap();
        assert_eq!(app.choices[row].detail, "User");
        row
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.choose(greet, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    answer(cx);
    wait_for!(said("#1 Greet ended."));

    // Tasks of a group. This one fails.
    run(cx, "cleanTask");
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 1);
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    answer(cx);
    wait_for!(said("#2 Sweep ended with exit code 2."));
    run(cx, "rebuildTask");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    view.read_with(cx, |app, _| assert_eq!(app.choices[0].title, "Again"));
    key(cx, "escape");

    // The log is in Output, with a file and a level of its own.
    native(cx, tasks::LOG);
    let text = view.read_with(cx, |app, cx| {
        assert_eq!(app.channels.label(), "Tasks");
        let editor = app.channels.editor.as_ref().unwrap();
        editor.read(cx).value().to_string()
    });
    assert!(text.contains("[info] #1 Greet started.\n"), "{text}");
    assert!(text.contains("[error] #2 Sweep ended"), "{text}");
    draw(cx, "task-log");

    // The terminal in front runs its own task again, not the last one.
    run(cx, "terminal");
    view.read_with(cx, |app, cx| {
        let front = app.active_terminal().unwrap().read(cx);
        assert!(front.contents().contains("This is Greet"));
        assert!(app.task_command_listed(tasks::RERUN));
    });
    key(cx, "ctrl-shift-r");
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    draw(cx, "rerun-terminal-task");
    answer(cx);
    wait_for!(said("#3 Greet ended."));

    // Problems have a second name among the tasks.
    native(cx, "workbench.action.tasks.toggleProblems");
    view.read_with(cx, |app, _| {
        assert!(app.bottom_visible && app.bottom == Bottom::Problems);
    });
    native(cx, tasks::RERUN);
    view.read_with(cx, |app, _| {
        let (_, text) = app.toast.as_ref().unwrap();
        assert!(text.contains("no task"), "{text}");
    });
    println!(
        "Verified tasks of the user, the groups clean and rebuild, the log and running the task of a terminal again."
    );
}
