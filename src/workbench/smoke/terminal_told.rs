//! What programs, tasks and the terminal itself tell: messages with buttons,
//! signs of tasks, all about a terminal by a key, and why a suggestion is
//! there. Also a copied file as a path, and variables of the shell.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use crate::{
    host::terminals::TaskState as State,
    terminal::{Terminal, integration},
    workbench::{
        smoke::terminal_suggest_probe::{letter, scripts},
        terminals::profiles,
    },
};
use gpui::{App, AsyncApp, ClipboardEntry, ClipboardItem, ExternalPaths};
use std::fs;

const TASK: &str = "\
setTimeout(() => {
  console.log('main.c:3:1: error: unknown name');
  console.log('main.c:5:1: warning: never used');
}, 1500);";

pub(in crate::workbench) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("told");
    for name in [".vscode", "source"] {
        fs::create_dir_all(base.join(name)).unwrap();
    }
    fs::write(base.join("main.c"), "int main() {\n  return 0;\n}\n").unwrap();
    fs::write(base.join("check.js"), TASK).unwrap();
    let matcher = json!({"owner": "c", "fileLocation": "relative", "pattern": {
        "regexp": "^(.*):(\\d+):(\\d+): (warning|error): (.*)$",
        "file": 1, "line": 2, "column": 3, "severity": 4, "message": 5,
    }});
    let task = json!({"label": "Check the code", "type": "process", "command": "node",
        "args": ["check.js"], "problemMatcher": matcher});
    let tasks = json!({"version": "2.0.0", "tasks": [task]});
    fs::write(base.join(".vscode/tasks.json"), tasks.to_string()).unwrap();
    let profile = root.with_file_name("terminal-told-profile");
    let home = profile.join("home");
    fs::create_dir_all(&home).unwrap();
    integration::SCRIPTS.set(scripts(&home)).unwrap();
    let env = json!({"HOME": home, "HISTFILE": home.join("history"), "VIRTUAL_ENV": "the shell"});
    #[cfg(windows)]
    let shell = json!({
        "path": PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        "args": ["-NoLogo", "-NoProfile"], "env": env,
    });
    #[cfg(unix)]
    let shell = json!({"path": "/bin/bash", "args": ["--norc"], "env": env});
    let settings = json!({
        (profiles::key("defaultProfile")): "First",
        (profiles::key("profiles")): {"First": shell},
        "terminal.integrated.shellIntegration.environmentReporting": true,
        "terminal.integrated.tabs.hideCondition": "never",
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        files: vec![base.join("main.c").into()],
        extensions: vec![],
        disable_extensions: false,
    }
}

fn messages(app: &Workbench) -> Vec<&str> {
    let list = app.notices.list.toasts();
    list.map(|item| item.text.shown.as_str()).collect()
}

pub(in crate::workbench) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            view.read_with(cx, |app, cx| {
                let output = &app.output;
                assert!(
                    ($condition)(app, cx),
                    "{}: {output:?}",
                    stringify!($condition)
                );
            });
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    view.update(cx, |app, cx| {
        app.bottom_height = 330.;
        cx.notify();
    });
    run(cx, "terminalNew");
    let (id, term) = view.read_with(cx, |app, _| {
        (
            app.current_terminal_id().unwrap(),
            app.active_terminal().unwrap().clone(),
        )
    });
    let ready = |term: &Entity<Terminal>, cx: &App| {
        let typed = term.read(cx).typed_text();
        typed.is_some_and(|text| text.is_empty())
    };
    wait_for!(|_: &Workbench, cx: &App| ready(&term, cx));

    // The shell tells its variables.
    wait_for!(|_: &Workbench, cx: &App| {
        let vars = term.read(cx).variables();
        vars.is_some_and(|vars| {
            vars.get("VIRTUAL_ENV")
                .is_some_and(|text| text == "the shell")
        })
    });

    // A program shows a message, changes it and gives it buttons.
    let print = |cx: &mut AsyncApp, text: &str| {
        term.update(cx, |term, cx| term.show_data(text, cx));
        draw(cx, "");
    };
    print(cx, "\x1b]99;i=build:d=0;The build is done\x1b\\");
    assert!(view.read_with(cx, |app, _| messages(app).is_empty()));
    print(cx, "\x1b]99;i=build:d=0:p=body;12 files\x1b\\");
    print(
        cx,
        "\x1b]99;i=build:p=buttons;Open the log\u{2028}Again\x1b\\",
    );
    wait_for!(|app: &Workbench, _: &App| messages(app).len() == 1);
    view.read_with(cx, |app, _| {
        let notice = app.notices.list.toasts().next().unwrap();
        assert!(notice.text.shown.contains("The build is done"));
        assert!(notice.text.shown.contains("12 files"));
        let buttons: Vec<_> = notice.buttons.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(buttons, ["Open the log", "Again"]);
    });
    draw(cx, "terminal-told-message");
    print(cx, "\x1b]99;i=build:p=close;\x1b\\");
    wait_for!(|app: &Workbench, _: &App| messages(app).is_empty());

    // A button brings the terminal back.
    print(cx, "\x1b]99;i=next:d=0;The tests are done\x1b\\");
    print(cx, "\x1b]99;i=next:p=buttons;Show\x1b\\");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            let notice = app.notices.list.toasts().next().unwrap().id;
            app.press_notice(notice, 0, w, cx);
        })
        .unwrap();
    let focused = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |_, w, cx| term.focus_handle(cx).is_focused(w))
            .unwrap()
    };
    for _ in 0..100 {
        if focused(cx) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        draw(cx, "");
    }
    assert!(focused(cx) && view.read_with(cx, |app, _| messages(app).is_empty()));

    // The gear turns them off.
    print(cx, "\x1b]99;i=last;One more\x1b\\");
    let entries = view.read_with(cx, |app, _| {
        let id = app.notices.list.toasts().next().unwrap().id;
        app.more_entries(id)
    });
    let labels: Vec<_> = entries.iter().map(|(label, _)| label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Turn Off Info and Warning Notifications from 'Terminal'",
            "Dismiss",
            "Disable Terminal Notifications"
        ]
    );
    let action = entries.into_iter().nth(2).unwrap().1;
    view.downgrade()
        .update_in(cx, |app, w, cx| app.notice_action(&action, w, cx))
        .unwrap();
    view.update(cx, |app, cx| app.apply_settings(cx));
    print(cx, "\x1b]99;;Nobody sees this\x1b\\");
    view.read_with(cx, |app, _| {
        assert!(messages(app).is_empty());
        let name = "terminal.integrated.enableNotifications";
        assert_eq!(app.settings.get(name, ""), false);
    });

    // A key brings up all about the terminal, and the next one takes it away.
    run(cx, "workbench.action.terminal.focusHover");
    let hover = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.terminals.hover);
    assert_eq!(hover(cx), Some(id));
    view.read_with(cx, |app, cx| {
        let pane = &app.terminals.panes[&id];
        let tip = pane.tip("First".into(), cx);
        assert!(tip.contains("Process ID (PID): ") && tip.contains("Command line: "));
    });
    draw(cx, "terminal-told-hover");
    press(cx, "left");
    assert_eq!(hover(cx), None);

    // Suggestions say where they come from.
    wait_for!(|_: &Workbench, cx: &App| term.read(cx).suggest_state().available);
    for ch in "cd so".chars() {
        press(cx, letter(ch));
        cx.background_executor()
            .timer(Duration::from_millis(30))
            .await;
    }
    wait_for!(|_: &Workbench, cx: &App| {
        term.read(cx)
            .typed_text()
            .is_some_and(|text| text == "cd so")
    });
    press(cx, "ctrl-space");
    // PowerShell first lists all its commands. That takes long while others
    // do the same.
    for _ in 0..1000 {
        if term.read_with(cx, |term, _| term.selected_suggestion().is_some()) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    let focus = view
        .downgrade()
        .update_in(cx, |_, w, cx| term.focus_handle(cx).is_focused(w))
        .unwrap();
    term.read_with(cx, |term, _| {
        let (state, message) = (term.suggest_state(), term.suggestion_message());
        assert!(
            term.selected_suggestion().is_some(),
            "{state:?} {message:?} {:?} {:?} {focus}",
            term.typed_text(),
            term.suggestions(),
        );
    });
    run(cx, super::suggest::EXPLAIN);
    let (from, about) = term.read_with(cx, |term, _| term.explained().unwrap());
    assert!(from.starts_with("Provider: "), "{from}");
    assert!(about.contains("promptInputModel: cd so|"), "{about}");
    draw(cx, "terminal-told-explained");
    press(cx, "escape");
    press(cx, "ctrl-c");
    wait_for!(|_: &Workbench, cx: &App| ready(&term, cx));

    // A copied file is pasted as its path.
    let file = view.read_with(cx, |app, _| {
        app.workspace.project.folders[0].path.join("main.c")
    });
    let name = file.to_string_lossy().into_owned();
    let paths = ExternalPaths(vec![file].into());
    let item = ClipboardItem {
        entries: vec![ClipboardEntry::ExternalPaths(paths)],
    };
    cx.update(|cx| clipboard::put(item, cx));
    press(
        cx,
        if cfg!(windows) {
            "ctrl-v"
        } else {
            "ctrl-shift-v"
        },
    );
    if cfg!(target_os = "macos") {
        press(cx, "cmd-v");
    }
    wait_for!(|_: &Workbench, cx: &App| {
        let typed = term.read(cx).typed_text();
        typed.is_some_and(|text| text.contains(&name))
    });
    press(cx, "ctrl-c");
    wait_for!(|_: &Workbench, cx: &App| ready(&term, cx));

    // The list shows how a task is doing.
    run(cx, "runTask");
    let row = |app: &Workbench| {
        let mut choices = app.choices.iter();
        choices.position(|choice| choice.title == "Check the code")
    };
    wait_for!(|app: &Workbench, _: &App| row(app).is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.choose(row(app).unwrap(), w, cx))
        .unwrap();
    let state = |app: &Workbench, want: State| {
        let mut panes = app.terminals.panes.values();
        panes.any(|pane| pane.task == Some((want, false)))
    };
    wait_for!(|app: &Workbench, _: &App| state(app, State::Running));
    draw(cx, "terminal-told-running");
    wait_for!(|app: &Workbench, _: &App| state(app, State::Errors));
    draw(cx, "terminal-told-errors");
    println!(
        "Verified messages of programs in terminals, signs of tasks, the hover of a terminal, reasons of suggestions, copied files and variables of a shell."
    );
}
