//! Suggestions in private shells: VS Code's extension names commands, files
//! and folders, and the keys, the buttons and the settings do what they say.
//! The shells here keep their history in a folder of the workflow.
use super::{terminals::profiles, *};
use crate::terminal::integration;
use gpui::{AsyncApp, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point, px};

const TRIGGER: &str = "workbench.action.terminal.triggerSuggest";
#[cfg(windows)]
pub(super) const GIT_BASH: &str = "C:/Program Files/Git/bin/bash.exe";

/// The scripts of the build, with a line in front that keeps the shell away
/// from the history of the user.
pub(in crate::workbench) fn scripts(home: &Path) -> PathBuf {
    let dir = home.join("scripts");
    fs::create_dir_all(&dir).unwrap();
    let from = integration::scripts().expect("the host is built with the scripts");
    let history = home.join("powershell-history.txt");
    for name in ["shellIntegration.ps1", "shellIntegration-bash.sh"] {
        let text = fs::read_to_string(from.join(name)).unwrap();
        let line = if name.ends_with("ps1") {
            let path = history.display();
            format!(
                "Set-PSReadLineOption -HistorySavePath '{path}' -HistorySaveStyle SaveNothing\n"
            )
        } else {
            String::new()
        };
        fs::write(dir.join(name), line + &text).unwrap();
    }
    dir
}

/// A profile whose shells keep away from the history of the user.
pub(super) fn shells(root: &Path) {
    let profile = root.with_file_name("terminal-suggest-profile");
    let home = profile.join("home");
    fs::create_dir_all(&home).unwrap();
    integration::SCRIPTS.set(scripts(&home)).unwrap();
    let env = json!({ "HOME": home, "HISTFILE": home.join("history") });
    #[cfg(windows)]
    let shells = json!({
        "First": {
            "path": PathBuf::from(std::env::var_os("SystemRoot").unwrap())
                .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
            "args": ["-NoLogo", "-NoProfile"], "env": env,
        },
        "Bash": { "path": GIT_BASH, "env": env },
    });
    #[cfg(unix)]
    let shells = json!({ "First": { "path": "/bin/bash", "env": env } });
    let settings = json!({
        (profiles::key("defaultProfile")): "First",
        (profiles::key("profiles")): shells,
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("suggest");
    for folder in ["source", "sounds", "other/deep"] {
        fs::create_dir_all(base.join(folder)).unwrap();
    }
    for file in ["notes.txt", "source/main.rs", "other/two words.txt"] {
        fs::write(base.join(file), "text\n").unwrap();
    }
    shells(root);
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        files: vec![base.join("notes.txt").into()],
        extensions: vec![],
        disable_extensions: false,
    }
}

/// One key for each letter, as a person types.
pub(in crate::workbench) fn letter(ch: char) -> &'static str {
    match ch {
        ' ' => "space",
        '-' => "-",
        _ => Box::leak(ch.to_string().into_boxed_str()),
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
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            let name = format!("terminal.integrated.suggest.{name}");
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
    let click = |cx: &mut AsyncApp, x: f32, y: f32| {
        let position = point(px(x), px(y));
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                let button = MouseButton::Left;
                let down = MouseDownEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                };
                let up = MouseUpEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                };
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(PlatformInput::MouseDown(down), cx);
                    w.dispatch_event(PlatformInput::MouseUp(up), cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let shell =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    let setting = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| {
            let name = format!("terminal.integrated.suggest.{name}");
            app.settings.get(&name, "").clone()
        })
    };

    run(cx, "terminalNew");
    let term = shell(cx);
    // The extension wakes up with the first prompt.
    wait_for!(|_: &Workbench, cx: &App| term.read(cx).suggest_state().available);
    let typed = |cx: &App| term.read(cx).typed_text().unwrap_or_default();
    let names = |cx: &App| -> Vec<String> {
        let names = term.read(cx).suggestions().into_iter();
        names.map(str::to_owned).collect()
    };
    let first = |cx: &App| term.read(cx).selected_suggestion().map(str::to_owned);
    let open = |cx: &App| term.read(cx).suggest_state().visible;
    let write = async |cx: &mut AsyncApp, text: &str| {
        for ch in text.chars() {
            press(cx, letter(ch));
            // The shell answers each key before the next one.
            cx.background_executor()
                .timer(Duration::from_millis(30))
                .await;
        }
    };
    // Without a list the shell takes Escape and empties the line.
    let close = async |cx: &mut AsyncApp| {
        for _ in 0..3 {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            if view.read_with(cx, |app, cx| {
                app.active_terminal()
                    .is_some_and(|term| term.read(cx).suggest_state().visible)
            }) {
                press(cx, "escape");
            }
        }
    };
    let slash = std::path::MAIN_SEPARATOR;

    // Without a setting only a key opens the list.
    write(cx, "cd so").await;
    wait_for!(|_: &Workbench, cx: &App| typed(cx) == "cd so");
    assert!(!cx.update(|cx| open(cx)));
    press(cx, "ctrl-space");
    let (sounds, source) = (
        format!(".{slash}sounds{slash}"),
        format!(".{slash}source{slash}"),
    );
    wait_for!(|_: &Workbench, cx: &App| names(cx).len() == 2);
    cx.update(|cx| {
        let mut names = names(cx);
        names.sort();
        assert_eq!(names, [sounds.as_str(), source.as_str()]);
        assert!(first(cx).is_some());
    });
    draw(cx, "terminal-suggest-folders");
    // Down goes on, and the end is followed by the start.
    let before = cx.update(|cx| first(cx));
    press(cx, "down");
    assert_ne!(cx.update(|cx| first(cx)), before);
    press(cx, "down");
    assert_eq!(cx.update(|cx| first(cx)), before);
    // Typing narrows the list, and going back widens it again.
    write(cx, "u").await;
    wait_for!(|_: &Workbench, cx: &App| typed(cx) == "cd sou" && names(cx).len() == 2);
    write(cx, "r").await;
    wait_for!(|_: &Workbench, cx: &App| names(cx) == [source.as_str()]);
    press(cx, "backspace");
    wait_for!(|_: &Workbench, cx: &App| names(cx).len() == 2);
    write(cx, "r").await;
    wait_for!(|_: &Workbench, cx: &App| names(cx).len() == 1);
    press(cx, "tab");
    wait_for!(|_: &Workbench, cx: &App| typed(cx) == format!("cd {source}"));
    close(cx).await;
    assert_eq!(cx.update(|cx| typed(cx)), format!("cd {source}"));
    press(cx, "enter");
    let inside = view.read_with(cx, |app, _| {
        app.workspace.project.folders[0].path.join("source")
    });
    wait_for!(|_: &Workbench, cx: &App| term
        .read(cx)
        .current_folder()
        .is_some_and(|folder| folder.canonicalize().unwrap() == inside.canonicalize().unwrap()));
    wait_for!(|_: &Workbench, cx: &App| typed(cx).is_empty());

    // The new folder counts, also with the list that opens while typing.
    set(
        cx,
        "quickSuggestions",
        json!({"commands": "on", "arguments": "on"}),
    );
    set(cx, "suggestOnTriggerCharacters", json!(true));
    write(cx, "git sta").await;
    wait_for!(|_: &Workbench, cx: &App| names(cx).iter().any(|name| name == "status"));
    draw(cx, "terminal-suggest-typing");
    cx.update(|cx| {
        let state = term.read(cx).suggest_state();
        assert!(!state.enter, "only Tab inserts the first one: {state:?}");
        assert!(!names(cx).iter().any(|name| name == "commit"));
    });
    write(cx, "tu").await;
    wait_for!(|_: &Workbench, cx: &App| first(cx).as_deref() == Some("status"));
    press(cx, "ctrl-space");
    draw(cx, "");
    let frames = cx.update(|cx| term.read(cx).suggestion_frames());
    assert!(frames[1].is_some(), "the details of the row: {frames:?}");
    draw(cx, "terminal-suggest-details");
    press(cx, "ctrl-space");
    draw(cx, "");
    assert!(cx.update(|cx| term.read(cx).suggestion_frames())[1].is_none());
    press(cx, "tab");
    wait_for!(|_: &Workbench, cx: &App| typed(cx) == "git status" && !open(cx));
    write(cx, " --sh").await;
    // Git runs for these, and an answer that takes too long is none.
    for _ in 0..4 {
        for _ in 0..80 {
            if cx.update(|cx| open(cx)) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
        if cx.update(|cx| open(cx)) {
            break;
        }
        press(cx, "ctrl-space");
    }
    wait_for!(|_: &Workbench, cx: &App| first(cx).as_deref() == Some("--short"));
    press(cx, "escape");
    assert!(!cx.update(|cx| open(cx)));
    press(cx, "ctrl-c");
    wait_for!(|_: &Workbench, cx: &App| typed(cx).is_empty());

    // The buttons below the list change settings.
    write(cx, "git").await;
    wait_for!(|_: &Workbench, cx: &App| open(cx));
    draw(cx, "");
    let list = cx.update(|cx| term.read(cx).suggestion_frames())[0].unwrap();
    let (x, y) = (f32::from(list.left()), f32::from(list.bottom()));
    assert_eq!(setting(cx, "selectionMode"), Value::Null);
    click(cx, x + 40., y - 10.);
    wait_for!(|app: &Workbench, _: &App| app
        .settings
        .get("terminal.integrated.suggest.selectionMode", "")
        == "always");
    draw(cx, "terminal-suggest-always");
    assert!(cx.update(|cx| term.read(cx).suggest_state().enter));

    // Up closes the list and shows the last command, but only from the top.
    press(cx, "escape");
    press(cx, "ctrl-c");
    wait_for!(|_: &Workbench, cx: &App| typed(cx).is_empty());
    set(cx, "runOnEnter", json!("always"));
    write(cx, "echo marker").await;
    close(cx).await;
    press(cx, "enter");
    wait_for!(|_: &Workbench, cx: &App| typed(cx).is_empty()
        && term.read(cx).contents().matches("marker").count() == 2);
    write(cx, "git").await;
    wait_for!(|_: &Workbench, cx: &App| open(cx));
    press(cx, "up");
    wait_for!(|_: &Workbench, cx: &App| typed(cx) == "echo marker" && !open(cx));
    press(cx, "ctrl-c");
    wait_for!(|_: &Workbench, cx: &App| typed(cx).is_empty());

    // Enter inserts and runs what is selected.
    write(cx, "cd ..").await;
    close(cx).await;
    press(cx, "enter");
    wait_for!(|_: &Workbench, cx: &App| typed(cx).is_empty()
        && term
            .read(cx)
            .current_folder()
            .is_some_and(|folder| folder.ends_with("suggest")));
    write(cx, "cd oth").await;
    let other = format!(".{slash}other{slash}");
    wait_for!(|_: &Workbench, cx: &App| first(cx) == Some(other.clone()));
    press(cx, "enter");
    wait_for!(|_: &Workbench, cx: &App| typed(cx).is_empty()
        && term
            .read(cx)
            .current_folder()
            .is_some_and(|folder| folder.ends_with("other")));

    // Nothing fits, and the shell gets the key without suggestions.
    write(cx, "zzqq").await;
    press(cx, "ctrl-space");
    wait_for!(|_: &Workbench, cx: &App| term.read(cx).suggestion_message().is_some());
    draw(cx, "terminal-suggest-nothing");
    press(cx, "escape");
    press(cx, "ctrl-c");
    wait_for!(|_: &Workbench, cx: &App| typed(cx).is_empty());
    set(cx, "enabled", json!(false));
    write(cx, "git").await;
    wait_for!(|_: &Workbench, cx: &App| typed(cx) == "git");
    run(cx, TRIGGER);
    assert!(!cx.update(|cx| open(cx) || term.read(cx).suggest_state().available));
    press(cx, "ctrl-c");
    set(cx, "enabled", json!(true));

    #[cfg(windows)]
    if Path::new(GIT_BASH).exists() {
        view.update(cx, |app, cx| {
            let name = profiles::key("defaultProfile");
            app.write_preference(false, &name, json!("Bash"), cx)
                .unwrap();
            app.apply_settings(cx);
        });
        run(cx, "terminalNew");
        let term = shell(cx);
        wait_for!(|_: &Workbench, cx: &App| term.read(cx).suggest_state().available);
        write(cx, "cat other/tw").await;
        press(cx, "ctrl-space");
        wait_for!(
            |_: &Workbench, cx: &App| term.read(cx).selected_suggestion()
                == Some("./other/two words.txt")
        );
        draw(cx, "terminal-suggest-bash");
        press(cx, "tab");
        wait_for!(
            |_: &Workbench, cx: &App| term.read(cx).typed_text().as_deref()
                == Some("cat ./other/two\\ words.txt")
        );
        close(cx).await;
        press(cx, "enter");
        wait_for!(|_: &Workbench, cx: &App| term.read(cx).contents().contains("text\n"));
    }
    println!(
        "Verified suggestions of commands, files and folders in shells, their keys, details, buttons and settings."
    );
}
