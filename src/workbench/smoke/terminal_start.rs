//! Where terminals start and open, and what happens when they are closed or
//! end by themselves. Every shell and program here is a short one.
use super::{terminals::profiles, *};
use gpui::AsyncApp;

const NEW: &str = "terminalNew";
const KILL: &str = "workbench.action.terminal.kill";
const KILL_ALL: &str = "workbench.action.terminal.killAll";

/// A program that ends by itself soon.
const PROGRAM: &str = if cfg!(windows) {
    "ping -n 20 127.0.0.1 >nul\r"
} else {
    "sleep 20\r"
};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("start");
    for folder in ["sub", "other"] {
        fs::create_dir_all(base.join(folder)).unwrap();
        fs::write(base.join(folder).join(format!("in-{folder}.txt")), "").unwrap();
    }
    let profile = root.with_file_name("terminal-start-profile");
    fs::create_dir(&profile).unwrap();
    // The prompt tells the folder. Other systems know it by themselves.
    #[cfg(windows)]
    let shell = json!({
        "path": std::env::var("ComSpec").unwrap(), "args": ["/d", "/q"],
        "env": {"PROMPT": "$e]9;9;$p$e\\$p$g"}
    });
    #[cfg(unix)]
    let shell = json!({"path": "/bin/sh", "env": {"PS1": "> "}});
    let settings = json!({
        "terminal.integrated.cwd": "${workspaceFolder}/sub",
        (profiles::key("defaultProfile")): "Fixture",
        (profiles::key("profiles")): {"Fixture": shell},
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch::from_args([
        "--disable-extensions".into(),
        base.join("sub/in-sub.txt").into_os_string(),
        base.into_os_string(),
    ])
    .unwrap()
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
    cx.update(answers::install);
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            let name = format!("terminal.integrated.{name}");
            app.write_preference(false, &name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // Those in the panel have a number.
    let panel = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let names = app.terminal_names().into_iter();
            names.filter(|(_, name)| name.contains(": ")).count()
        })
    };
    let shell = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| match app.tabs.get(app.active) {
            Some(Tab::Terminal(page)) => app.editor_terminal(page).unwrap().clone(),
            _ => app.active_terminal().unwrap().clone(),
        })
    };
    let root = view.read_with(cx, |app, _| app.workspace.project.folders[0].path.clone());
    let starts = |term: &Entity<Terminal>, cx: &mut AsyncApp, folder: &str| {
        let first = term.read_with(cx, |term, _| term.first_folder().map(Path::to_owned));
        let folder = folder.split('/').filter(|part| !part.is_empty());
        assert_eq!(
            first,
            Some(folder.fold(root.clone(), |dir, part| dir.join(part)))
        );
    };
    let send = |term: &Entity<Terminal>, cx: &mut AsyncApp, text: &str| {
        term.update(cx, |term, cx| term.send_text(text.to_owned(), cx));
    };
    let ask = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let busy = |term: &Entity<Terminal>, cx: &App| term.read(cx).is_busy(&[]);
    let says = |term: &Entity<Terminal>, cx: &App, text: &str| {
        // A narrow terminal breaks long lines.
        term.read(cx).contents().replace('\n', "").contains(text)
    };

    // The setting for the folder, and shells beside another one.
    run(cx, NEW);
    let first = shell(cx);
    starts(&first, cx, "sub");
    send(&first, cx, if cfg!(windows) { "dir /b\r" } else { "ls\r" });
    wait_for!(|_: &Workbench, cx: &App| says(&first, cx, "in-sub.txt"));
    send(&first, cx, "cd ../other\r");
    let other = root.join("other");
    wait_for!(|_: &Workbench, cx: &App| first
        .read(cx)
        .current_folder()
        .is_some_and(|folder| folder.canonicalize().unwrap() == other.canonicalize().unwrap()));
    run(cx, "terminalSplitPanel");
    let second = shell(cx);
    assert_ne!(first.entity_id(), second.entity_id());
    let place = second.read_with(cx, |term, _| term.first_folder().unwrap().to_owned());
    assert_eq!(place.canonicalize().unwrap(), other.canonicalize().unwrap());
    set(cx, "splitCwd", json!("workspaceRoot"));
    run(cx, "terminalSplitPanel");
    starts(&shell(cx), cx, "");
    run(cx, KILL);
    run(cx, KILL);
    assert_eq!(shell(cx).entity_id(), first.entity_id());
    set(cx, "splitCwd", json!("initial"));
    run(cx, "terminalSplitPanel");
    starts(&shell(cx), cx, "sub");
    draw(cx, "terminal-start-split");
    run(cx, KILL_ALL);
    assert_eq!(panel(cx), 0);
    assert!(!view.read_with(cx, |app, _| app.bottom_visible));
    set(cx, "cwd", json!("missing"));
    run(cx, NEW);
    assert_eq!(panel(cx), 0);
    let toast = |cx: &mut AsyncApp| {
        let toast = view.update(cx, |app, _| app.toast.take());
        toast.map(|(_, text)| text.to_string())
    };
    let text = toast(cx).unwrap();
    assert!(text.contains("Starting directory (cwd)") && text.contains("does not exist"));
    set(cx, "cwd", json!(""));

    // An editor, which asks only while a program runs.
    set(cx, "defaultLocation", json!("editor"));
    run(cx, NEW);
    let term = shell(cx);
    starts(&term, cx, "");
    assert_eq!(panel(cx), 0);
    let editors = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let terminals = app
                .tabs
                .iter()
                .filter(|tab| matches!(tab, Tab::Terminal(_)));
            terminals.count()
        })
    };
    assert_eq!(editors(cx), 1);
    assert!(!cx.update(|cx| busy(&term, cx)));
    send(&term, cx, PROGRAM);
    wait_for!(|_: &Workbench, cx: &App| busy(&term, cx));
    let question = "Do you want to terminate running processes?";
    for (button, left) in [("Cancel", 1), ("Terminate", 0)] {
        ask(cx, question, button);
        run(cx, "workbench.action.terminal.killEditor");
        wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
        wait_for!(|app: &Workbench, _: &App| {
            let terminals = app
                .tabs
                .iter()
                .filter(|tab| matches!(tab, Tab::Terminal(_)));
            terminals.count() == left
        });
    }
    run(cx, NEW);
    run(cx, "close");
    assert_eq!(editors(cx), 0, "nothing runs, so nothing is asked");
    set(cx, "defaultLocation", json!("view"));

    // The panel asks only if it is told to.
    set(cx, "confirmOnKill", json!("panel"));
    run(cx, NEW);
    let idle = shell(cx);
    run(cx, NEW);
    let term = shell(cx);
    assert_ne!(idle.entity_id(), term.entity_id());
    send(&term, cx, PROGRAM);
    wait_for!(|_: &Workbench, cx: &App| busy(&term, cx));
    let question = "Do you want to terminate the active terminal session?";
    ask(cx, question, "Cancel");
    run(cx, KILL);
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    assert_eq!(panel(cx), 2);
    ask(cx, question, "Terminate");
    run(cx, KILL_ALL);
    wait_for!(|app: &Workbench, _: &App| app.terminal_names().is_empty());
    set(cx, "confirmOnKill", json!("editor"));

    // Shells that end by themselves.
    let end = async |cx: &mut AsyncApp, code: u32| {
        run(cx, NEW);
        let term = shell(cx);
        // Later than a shell that could not start.
        for _ in 0..15 {
            draw(cx, "");
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
        send(&term, cx, &format!("exit {code}\r"));
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .terminal_names()
            .is_empty());
        draw(cx, "");
    };
    // It has a button, so it is more than a plain message.
    let alert = |cx: &mut AsyncApp| {
        let texts = view.update(cx, |app, _| app.notices.list.clear());
        let mut texts = texts.into_iter().map(|notice| notice.text.shown);
        texts.find(|text| text.starts_with("The terminal process \""))
    };
    alert(cx);
    end(cx, 3).await;
    draw(cx, "terminal-ended");
    let text = alert(cx).unwrap();
    assert!(text.ends_with("terminated with exit code: 3."), "{text}");
    assert!(!view.read_with(cx, |app, _| app.bottom_visible));
    set(cx, "showExitAlert", json!(false));
    end(cx, 4).await;
    assert_eq!(alert(cx), None);
    let logged = |app: &Workbench| app.output.iter().any(|line| line.ends_with("code: 4."));
    assert!(view.read_with(cx, |app, _| logged(app)));
    set(cx, "showExitAlert", json!(true));
    set(cx, "hideOnLastClosed", json!(false));
    end(cx, 0).await;
    assert_eq!(alert(cx), None);
    assert!(view.read_with(cx, |app, _| app.bottom_visible));
    draw(cx, "terminal-panel-empty");

    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_settings(Some("terminal.integrated.cwd"), w, cx)
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "terminal-start-settings");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_settings(Some("terminal.integrated.ignoreProcessNames"), w, cx)
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "terminal-start-names");

    // The window asks as well.
    let leaves = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.should_close(w, cx))
            .unwrap()
    };
    run(cx, NEW);
    let term = shell(cx);
    set(cx, "confirmOnExit", json!("always"));
    ask(cx, question, "Cancel");
    assert!(!leaves(cx));
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    assert_eq!(panel(cx), 1);
    set(cx, "confirmOnExit", json!("hasChildProcesses"));
    send(&term, cx, PROGRAM);
    wait_for!(|_: &Workbench, cx: &App| busy(&term, cx));
    ask(cx, question, "Terminate");
    // The app can end together with its last window, so nothing may follow.
    println!(
        "Verified where terminals start, split and open, questions before a running program is stopped, and shells that end by themselves."
    );
    assert!(!leaves(cx));
    let gone = |cx: &mut AsyncApp| view.downgrade().update_in(cx, |_, _, _| ()).is_err();
    for _ in 0..100 {
        if gone(cx) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    assert!(gone(cx) && cx.update(|cx| answers::done(cx)));
}
