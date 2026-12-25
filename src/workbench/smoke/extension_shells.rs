//! What extensions see of terminals: the shells that someone opened, the
//! commands in them with their output, and terminals of their own beside them.
use super::{terminal_suggest_probe::scripts, terminals::profiles, *};
use crate::terminal::integration;
use gpui::AsyncApp;

fn home(root: &Path) -> PathBuf {
    root.with_file_name("extension-shells-profile").join("home")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("heard");
    fs::create_dir_all(&base).unwrap();
    let home = home(root);
    fs::create_dir_all(&home).unwrap();
    integration::SCRIPTS.set(scripts(&home)).unwrap();
    let env =
        json!({ "HOME": home, "HISTFILE": home.join("history"), "VIRTUAL_ENV": "of-the-shell" });
    #[cfg(windows)]
    let shell = json!({
        "path": PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        "args": ["-NoLogo", "-NoProfile"], "env": env, "overrideName": true,
    });
    #[cfg(unix)]
    let shell =
        json!({ "path": "/bin/bash", "args": ["--norc"], "env": env, "overrideName": true });
    let settings = json!({
        (profiles::key("defaultProfile")): "First",
        (profiles::key("profiles")): { "First": shell },
        (profiles::key("env")): { "GPUI_SAID": "said-everywhere" },
        "terminal.integrated.shellIntegration.environmentReporting": true,
    });
    let profile = home.parent().unwrap().to_path_buf();
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        files: vec![],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/shells-fixture"),
        ],
        disable_extensions: false,
    }
}

/// The last things that the extension heard.
fn heard(app: &Workbench) -> String {
    let texts = app.status.iter().map(|item| item.entry.text.as_str());
    texts.collect::<Vec<_>>().join("\n")
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    root: &Path,
) {
    macro_rules! hears {
        ($text:expr) => {{
            let text: &str = $text;
            // A busy computer starts a shell slowly.
            for _ in 0..1000 {
                if view.read_with(cx, |app, _| heard(app).contains(text)) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
            }
            let found = view.read_with(cx, |app, _| heard(app));
            assert!(found.contains(text), "{text} is not in {found}");
            draw(cx, "");
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let act = |cx: &mut AsyncApp, name: &str, args: Value| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type": "command", "id": format!("shells.{name}"), "args": args}));
        });
    };
    let shell = if cfg!(windows) { "pwsh" } else { "bash" };

    // A shell of the user starts the extension, which finds it.
    run(cx, "terminalNew");
    let term = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    hears!(&format!("ready First {shell} in heard"));
    // Someone types a command.
    term.update(cx, |term, cx| {
        term.run_text("echo said-typed", true, false, cx)
    });
    hears!("First said-typed true");
    hears!("First ended echo 0");
    act(cx, "variable", json!(["VIRTUAL_ENV"]));
    hears!("VIRTUAL_ENV of-the-shell true");
    act(cx, "run", json!(["echo said-asked"]));
    hears!("First said-asked true");
    term.update(cx, |term, cx| term.action("selectAll", cx));
    draw(cx, "");
    act(cx, "look", json!([]));
    let (rows, columns) = term.read_with(cx, |term, _| term.grid());
    hears!(&format!("active First {columns}x{rows} true true"));
    draw(cx, "extension-shells");
    run(cx, "workbench.action.terminal.clearSelection");
    act(cx, "look", json!([]));
    hears!(&format!("active First {columns}x{rows} true undefined"));

    // The extension opens another one beside it, with its own picture.
    act(cx, "beside", json!([home(root)]));
    let bash = if cfg!(windows) { "gitbash" } else { "bash" };
    hears!(&format!("ready Beside {bash} in heard"));
    act(cx, "run", json!(["echo said-beside; false"]));
    hears!("Beside said-beside true");
    hears!("Beside ended echo 1");
    // It has the variables that the user wants in every terminal.
    act(cx, "run", json!(["echo $GPUI_SAID"]));
    hears!("Beside said-everywhere true");
    view.read_with(cx, |app, _| assert_eq!(app.terminals.visible().len(), 2));
    draw(cx, "extension-shells-beside");

    // This one wants to be smaller than the room for it.
    act(cx, "small", json!([]));
    let grids = |app: &Workbench, cx: &App| {
        let visible = app.terminals.visible();
        let grids = visible.iter().map(|term| term.read(cx).grid());
        grids.collect::<Vec<_>>()
    };
    // It hears of its room when it is on the screen.
    for _ in 0..375 {
        if view.read_with(cx, grids) == [(5, 40)] {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        draw(cx, "");
    }
    assert_eq!(view.read_with(cx, grids), [(5, 40)]);
    hears!("room true");
    draw(cx, "extension-shells-small");

    term.update(cx, |term, cx| term.run_text("exit", true, false, cx));
    hears!("closed First 0 2");
    println!(
        "Verified shells for extensions: those of the user with their commands, output and selection, one beside them with its own picture, and a terminal with its own size."
    );
}
