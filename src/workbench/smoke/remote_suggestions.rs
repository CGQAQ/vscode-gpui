//! Suggestions and history in the shells of a window for "another computer". An
//! extension over there suggests, and files and commands come from there. The
//! shell is a program of the tests, and everything it has kept is in the folder
//! of the other side, so no history of a user is read or written.
use super::*;
use crate::{
    remote,
    workbench::{
        distant::Reach,
        terminals::{history, profiles},
    },
};
use gpui::AsyncApp;

const MANIFEST: &str = r#"{"publisher":"test","name":"words","version":"1.0.0","engines":{"vscode":"^1.90.0"},"extensionKind":["workspace"],
"main":"./main.js","activationEvents":["onStartupFinished"],"enabledApiProposals":["terminalCompletionProvider"]}"#;

const CODE: &str = r#"const { TerminalCompletionList, window } = require('vscode');
exports.activate = context => {
  const pathSeparator = require('node:path').sep;
  context.subscriptions.push(window.registerTerminalCompletionProvider({
    async provideTerminalCompletions(terminal, { commandLine, cursorIndex }) {
      const start = commandLine.lastIndexOf(' ', cursorIndex - 1) + 1;
      if (!start) return ['echo', 'edit'].map(label => ({ label, detail: `Runs ${process.env.CODE_GPUI_SIDE}`, replacementRange: [0, cursorIndex] }));
      return new TerminalCompletionList([], { cwd: terminal.shellIntegration.cwd, showFiles: !commandLine.startsWith('cd '), showDirectories: true, pathSeparator });
    },
  }));
};"#;

/// The history file of the shell below a home folder.
const KEPT: &str = if cfg!(windows) {
    "AppData/Roaming/Microsoft/Windows/PowerShell/PSReadLine/ConsoleHost_history.txt"
} else {
    ".bash_history"
};

pub(super) fn launch(root: &Path, cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let write = |path: PathBuf, text: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    for file in ["notes.txt", "deep/notable words.txt", "deep/inner/a.txt"] {
        write(there.join("files").join(file), "text over there\n");
    }
    let extension = there.join("server/extensions/test.words-1.0.0");
    write(extension.join("package.json"), MANIFEST);
    write(extension.join("main.js"), CODE);
    write(there.join("home").join(KEPT), "echo far\necho twice\n");
    // The name of the program says which shell it is.
    let node = std::env::var_os("CODE_GPUI_NODE").expect("a program that both sides have");
    let program = there.join(if cfg!(windows) { "pwsh.exe" } else { "bash" });
    fs::copy(&node, &program).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    let shell = json!({ "path": program, "args": [fixture.join("prompt.mjs")], "env": { "TELL_KEYS": "1" } });
    let settings = json!({
        (profiles::key("defaultProfile")): "Usual",
        (profiles::key("profiles")): { "Usual": shell },
    });
    let profile = root.with_file_name("remote-suggestions-profile");
    write(profile.join("settings.json"), &settings.to_string());
    profiles::probe::PROFILE.set(profile).unwrap();
    let files = there.join("files").to_str().unwrap().replace('\\', "/");
    let files = format!("/{}", files.trim_start_matches('/'));
    Launch {
        project: workspace::Project::single(remote::path("test+box", &files).unwrap()),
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
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = async |cx: &mut AsyncApp, text: &str| {
        for ch in text.chars() {
            press(cx, terminal_suggest_probe::letter(ch));
            // The shell answers each key before the next one.
            cx.background_executor()
                .timer(Duration::from_millis(30))
                .await;
        }
    };
    let typed = |app: &Workbench, cx: &App| {
        let text = app.active_terminal()?.read(cx).typed_text()?;
        Some(text.replace('\\', "/"))
    };
    let names = |app: &Workbench, cx: &App| -> Vec<String> {
        let term = app.active_terminal().unwrap().read(cx);
        let names = term.suggestions().into_iter();
        names.map(|name| name.replace('\\', "/")).collect()
    };
    let rows = |app: &Workbench| -> Vec<(String, Option<String>)> {
        let rows = app.choices.iter();
        rows.map(|row| {
            (
                row.title.clone(),
                row.group.as_ref().map(ToString::to_string),
            )
        })
        .collect()
    };
    let inside = |app: &Workbench, cx: &App| {
        let term = app.active_terminal().unwrap().read(cx);
        term.current_folder().is_some_and(|folder| {
            remote::authority(&folder) == Some("test+box") && folder.ends_with("deep")
        })
    };

    wait_for!(|app: &Workbench, cx: &App| {
        app.distant.reach() == Reach::Here
            && answers::done(cx)
            && app.is_settled()
            && app.is_loaded("test.words")
    });
    view.update(cx, |app, cx| {
        app.bottom_height = 420.;
        cx.notify();
    });
    run(cx, "terminalNew");
    wait_for!(|app: &Workbench, cx: &App| {
        let term = app.active_terminal();
        term.is_some_and(|term| term.read(cx).suggest_state().available)
    });

    // Words of the extension, then files of the other computer.
    write(cx, "e").await;
    press(cx, "ctrl-space");
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["echo", "edit"]);
    press(cx, "escape");
    press(cx, "ctrl-c");
    wait_for!(|app: &Workbench, cx: &App| typed(app, cx).as_deref() == Some(""));
    write(cx, "cat no").await;
    press(cx, "ctrl-space");
    wait_for!(|app: &Workbench, cx: &App| names(app, cx).contains(&"./notes.txt".into()));
    press(cx, "ctrl-space");
    draw(cx, "remote-suggestions");
    press(cx, "ctrl-space");
    press(cx, "tab");
    wait_for!(|app: &Workbench, cx: &App| typed(app, cx).as_deref() == Some("cat ./notes.txt"));
    press(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        let term = app.active_terminal().unwrap().read(cx);
        term.contents().contains("text over there") && typed(app, cx).as_deref() == Some("")
    });

    // The list follows the shell into a folder.
    write(cx, "cd d").await;
    press(cx, "ctrl-space");
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["./deep/"]);
    press(cx, "tab");
    wait_for!(|app: &Workbench, cx: &App| typed(app, cx).as_deref() == Some("cd ./deep/"));
    // Without a list, Escape would go to the shell.
    for _ in 0..3 {
        cx.background_executor()
            .timer(Duration::from_millis(200))
            .await;
        if view.read_with(cx, |app, cx| {
            let term = app.active_terminal().unwrap();
            term.read(cx).suggest_state().visible
        }) {
            press(cx, "escape");
        }
    }
    press(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        inside(app, cx) && typed(app, cx).as_deref() == Some("")
    });
    write(cx, "cat nota").await;
    press(cx, "ctrl-space");
    wait_for!(|app: &Workbench, cx: &App| {
        let names = names(app, cx);
        names.len() == 1 && names[0].contains("notable")
    });
    press(cx, "escape");
    press(cx, "ctrl-c");
    wait_for!(|app: &Workbench, cx: &App| typed(app, cx).as_deref() == Some(""));

    // Commands of this shell, then what it has kept over there.
    run(cx, "workbench.action.terminal.runRecentCommand");
    wait_for!(|app: &Workbench, _: &App| app.picks_recent_command() && app.choices.len() > 3);
    draw(cx, "remote-suggestions-commands");
    view.read_with(cx, |app, _| {
        let rows = rows(app);
        assert!(rows[0].0.starts_with("cd "), "{rows:?}");
        let place = rows.iter().position(|(title, _)| title == "echo twice");
        let place = place.unwrap();
        assert_eq!(rows[place + 1].0, "echo far");
        let file = rows[place].1.as_deref().unwrap();
        assert!(file.contains("history"), "{file}");
    });
    write(cx, "twice").await;
    wait_for!(|app: &Workbench, _: &App| {
        let rows = rows(app);
        !rows.is_empty() && rows.iter().all(|(title, _)| title == "echo twice")
    });
    press(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        let term = app.active_terminal().unwrap().read(cx);
        term.contents().contains("$ echo twice\ntwice")
    });

    // Each computer has folders of its own.
    let profile = profiles::probe::PROFILE.get().unwrap();
    history::change(profile, |stored| {
        stored.folders.push("/of/this/computer".into());
    })
    .unwrap();
    wait_for!(|_: &Workbench, _: &App| {
        let mut stored = history::stored(profile).unwrap();
        let there = stored.folders_of(Some("test+box"));
        there.len() == 2 && there[0].ends_with("deep")
    });
    run(cx, "terminalNew");
    wait_for!(|app: &Workbench, cx: &App| {
        typed(app, cx).as_deref() == Some("") && !inside(app, cx)
    });
    run(cx, "workbench.action.terminal.goToRecentDirectory");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && app.choices.len() == 2);
    draw(cx, "remote-suggestions-folders");
    view.read_with(cx, |app, _| {
        let [now, before] = &rows(app)[..] else {
            unreachable!()
        };
        assert_eq!(now.1.as_deref(), Some("current session"));
        assert_eq!(before.1.as_deref(), Some("previous session"));
        assert!(before.0.ends_with("deep"), "{before:?}");
    });
    press(cx, "down");
    press(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| inside(app, cx));
    println!(
        "Verified suggestions in shells on another computer: words of an extension there, files and folders there, the commands that the shell keeps there, and folders of that computer only."
    );
}
