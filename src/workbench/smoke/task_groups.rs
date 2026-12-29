//! Groups of tasks: servers side by side, a watcher that goes on after the
//! task that needed it, and a program that uses the one that runs.
use super::*;
use gpui::AsyncApp;
use host::debug::Status;

const TASKS: &str = r#"{
    "version": "2.0.0",
    "tasks": [
        {
            "label": "API server", "type": "process", "command": "node", "isBackground": true, "problemMatcher": [],
            "args": ["-e", "console.log('Listening at ' + 'port 4000'); setInterval(() => {}, 1000)"]
        },
        {
            "label": "Web server", "type": "process", "command": "node", "isBackground": true, "problemMatcher": [],
            "args": ["-e", "console.log('Listening at ' + 'port 3000'); setInterval(() => {}, 1000)"]
        },
        { "label": "Develop", "dependsOn": ["API server", "Web server"] },
        {
            "label": "Watch", "type": "process", "command": "node", "isBackground": true,
            "args": ["-e", "console.log('Compiled ' + 'once'); setInterval(() => {}, 1000)"],
            "problemMatcher": {
                "pattern": "$gcc",
                "background": { "activeOnStart": true, "beginsPattern": "^Compiling", "endsPattern": "^Compiled" }
            }
        },
        {
            "label": "Check", "type": "process", "command": "node", "args": ["-e", "console.log('All ' + 'good')"],
            "dependsOn": "Watch", "problemMatcher": []
        }
    ]
}
"#;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::write(root.join(".vscode/tasks.json"), TASKS).unwrap();
    let program = json!({"name":"App", "type":"inline", "request":"launch", "program":file,
        "preLaunchTask":"Watch"});
    let text = json!({"version":"0.2.0", "configurations":[program]}).to_string();
    fs::write(root.join(".vscode/launch.json"), text).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test");
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![file.to_owned().into()],
        extensions: vec![tests.join("inline-debug")],
    }
}

/// How often a text stands in the terminals.
fn count(app: &Workbench, text: &str, cx: &App) -> usize {
    let texts = app.terminal_texts(cx);
    texts.iter().map(|all| all.matches(text).count()).sum()
}

fn runs(app: &Workbench) -> Vec<&str> {
    app.tasks.running()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let run = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| {
            let id = "workbench.action.tasks.runTask";
            app.send(json!({"type":"command","id":id,"args":[name]}));
        });
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let show_tasks = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_bottom(Bottom::Tasks, w, cx))
            .unwrap();
    };
    let start = |cx: &mut AsyncApp| view.update(cx, |app, cx| app.start_launch(cx));
    let status = |status: Status| move |app: &Workbench, _: &App| app.debug.status == status;

    command(cx, "debug.view");
    wait_for!(|app: &Workbench, _: &App| {
        let launch = app.debug.launch.as_ref();
        launch.is_some_and(|launch| launch.name == "App") && app.debug.can_launch
    });
    // Neither server says when it is ready, and both run.
    run(cx, "Develop");
    wait_for!(|app: &Workbench, cx: &App| {
        count(app, "Listening at port 4000", cx) == 1
            && count(app, "Listening at port 3000", cx) == 1
    });
    view.read_with(cx, |app, _| assert_eq!(runs(app), ["Develop"]));
    draw(cx, "task-groups-servers");
    command(cx, "stopTask");
    wait_for!(|app: &Workbench, _: &App| !app.tasks.busy());

    // The watcher serves the task, and goes on by itself.
    run(cx, "Check");
    wait_for!(|app: &Workbench, cx: &App| {
        count(app, "All good", cx) == 1 && runs(app) == ["Watch"]
    });
    show_tasks(cx);
    draw(cx, "task-groups-goes-on");

    // The program finds it, and leaves it.
    for _ in 0..2 {
        start(cx);
        wait_for!(status(Status::Running));
        command(cx, "debug.stop");
        wait_for!(status(Status::Idle));
        view.read_with(cx, |app, cx| {
            assert_eq!(runs(app), ["Watch"]);
            assert_eq!(count(app, "Compiled once", cx), 1);
        });
    }
    command(cx, "stopTask");
    wait_for!(|app: &Workbench, _: &App| !app.tasks.busy());

    // Without one the program starts it, and the next start has it already.
    start(cx);
    wait_for!(status(Status::Running));
    show_tasks(cx);
    draw(cx, "task-groups-program");
    view.read_with(cx, |app, _| assert_eq!(runs(app), ["Watch"]));
    command(cx, "debug.stop");
    wait_for!(status(Status::Idle));
    view.read_with(cx, |app, _| assert_eq!(runs(app), ["Watch"]));
    command(cx, "stopTasks");
    wait_for!(|app: &Workbench, _: &App| !app.tasks.busy());
    println!(
        "Verified servers side by side, a watcher that goes on after its task, and programs that use it again."
    );
}
