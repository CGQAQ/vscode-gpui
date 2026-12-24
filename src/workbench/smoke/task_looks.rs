//! Passwords for tasks, terminals that are used again or stand side by side,
//! and what happens when a task already runs.
use super::*;
use gpui::AsyncApp;

fn task(label: &str, script: &str, args: &[&str], fields: Value) -> Value {
    let mut words = vec!["-e", script, "--"];
    words.extend(args);
    let mut task = json!({"label":label,"type":"process","command":"node","args":words});
    let fields = fields.as_object().unwrap().clone();
    task.as_object_mut().unwrap().extend(fields);
    task
}

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    fs::create_dir_all(root.join(".vscode")).unwrap();
    let serve = "console.log(process.argv[1] + ' is up'); setInterval(() => {}, 500)";
    let side = |label: &str, icon: &str, color: &str| {
        let fields = json!({"presentation":{"group":"site"},"icon":{"id":icon,"color":color}});
        task(label, serve, &[label], fields)
    };
    let check = "console.log('test.js:1:1: error: Too short')";
    let looks = json!({"reveal":"never","revealProblems":"onProblem","panel":"new"});
    let tasks = [
        task(
            "Sign in",
            "console.log('A password of ' + process.argv[1].length + ' letters')",
            &["${input:secret}"],
            json!({}),
        ),
        task(
            "Fail",
            "console.log(['No', 'luck'].join(' ')); process.exitCode = 3",
            &[],
            json!({}),
        ),
        side("Server", "server", "terminal.ansiGreen"),
        side("Client", "browser", "terminal.ansiYellow"),
        task(
            "Check",
            check,
            &[],
            json!({"problemMatcher":"$gcc","presentation":looks}),
        ),
    ];
    let inputs =
        json!([{"id":"secret","type":"promptString","description":"Password","password":true}]);
    let text = json!({"version":"2.0.0","tasks":tasks,"inputs":inputs}).to_string();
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
    let run = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| {
            let id = "workbench.action.tasks.runTask";
            app.send(json!({"type":"command","id":id,"args":[name]}));
        });
    };
    let answer = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| {
            app.answer_task(app.tasks.reviewing().unwrap(), true, cx)
        });
    };
    let reviews = |app: &Workbench, _: &App| app.tasks.reviewing().is_some();
    let shows = |text: &'static str| {
        move |app: &Workbench, cx: &App| {
            let term = app.active_terminal();
            term.is_some_and(|term| term.read(cx).contents().contains(text))
        }
    };
    let text = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            app.active_terminal().unwrap().read(cx).contents()
        })
    };
    let count = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.terminal_ids().len());

    let started = view
        .downgrade()
        .update_in(cx, |app, w, cx| app.start_host(w, cx));
    assert!(started.unwrap());
    // Nobody sees the password, neither here nor in the review.
    run(cx, "Sign in");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    for letter in ["m", "o", "o", "n"] {
        key(cx, letter);
    }
    draw(cx, "task-looks-password");
    key(cx, "enter");
    wait_for!(reviews);
    draw(cx, "task-looks-review");
    answer(cx);
    wait_for!(shows("press any key to close it"));
    let first = text(cx);
    assert!(first.contains("Executing task: "), "{first}");
    assert!(first.contains("A password of 4 letters"), "{first}");
    assert!(first.contains("${input:secret}"), "{first}");
    assert!(!first.contains("moon"), "{first}");
    assert_eq!(count(cx), 1);

    // The next one goes on below the text, and tells how it failed.
    run(cx, "Fail");
    wait_for!(reviews);
    answer(cx);
    wait_for!(shows("terminated with exit code: 3."));
    let both = view.read_with(cx, |app, cx| {
        app.active_terminal().unwrap().read(cx).all_text()
    });
    for part in ["A password of 4 letters", "No luck", "exit code: 3."] {
        assert_eq!(both.matches(part).count(), 1, "{part}: {both}");
    }
    assert!(both.find("letters").unwrap() < both.find("No luck").unwrap());
    draw(cx, "task-looks-again");
    assert_eq!(count(cx), 1);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_bottom(Bottom::Terminal, w, cx);
        })
        .unwrap();
    draw(cx, "");
    key(cx, "x");
    wait_for!(|app: &Workbench, _: &App| app.active_terminal().is_none());

    // Two of a group are side by side, with icons of their own.
    for (name, up) in [("Server", "Server is up"), ("Client", "Client is up")] {
        run(cx, name);
        wait_for!(reviews);
        answer(cx);
        wait_for!(shows(up));
    }
    assert_eq!(count(cx), 2);
    draw(cx, "task-looks-pair");
    assert_eq!(
        view.read_with(cx, |app, _| app.terminals.visible().len()),
        2
    );

    // One is there already, so the user chooses if it ends.
    run(cx, "Server");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && app.choices.len() == 1);
    draw(cx, "task-looks-limit");
    key(cx, "enter");
    wait_for!(reviews);
    answer(cx);
    wait_for!(|app: &Workbench, _: &App| app.tasks.count_running() == 2);
    view.read_with(cx, |app, _| {
        let id = "workbench.action.tasks.terminate";
        app.send(json!({"type":"command","id":id,"args":["terminateAll"]}));
    });
    wait_for!(|app: &Workbench, _: &App| !app.tasks.busy());

    // A problem brings up its view.
    run(cx, "Check");
    wait_for!(reviews);
    answer(cx);
    wait_for!(|app: &Workbench, _: &App| app.bottom_visible && app.bottom == Bottom::Problems);
    draw(cx, "task-looks-problem");
    println!(
        "Verified a password of a task, one terminal for several tasks, two side by side, a second run and a view for problems."
    );
}
