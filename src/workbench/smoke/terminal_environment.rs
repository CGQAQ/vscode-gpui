//! Variables of extensions in private shells: a shell that nobody used starts
//! again, others get a sign. And answers that a terminal gives by itself, the
//! language of shells, and profiles in Restricted Mode.
use super::{terminals::profiles, *};
use crate::terminal::integration;
use gpui::AsyncApp;

const CHANGE: &str = "environment.change";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("environment");
    fs::create_dir_all(&base).unwrap();
    let extension = root.with_file_name("environment-extension");
    fs::create_dir_all(&extension).unwrap();
    let manifest = json!({
        "name": "tools", "displayName": "Tools", "publisher": "local", "version": "1.0.0",
        "engines": { "vscode": "^1.90.0" }, "main": "./index.js", "activationEvents": ["*"],
        "contributes": { "commands": [{ "command": CHANGE, "title": "Change" }] },
    });
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    let code = "exports.activate = context => {
  const all = context.environmentVariableCollection;
  all.description = 'Adds the path of the tools';
  const set = value => value ? all.replace('GPUI_TOOLS', value) : all.clear();
  require('vscode').commands.registerCommand('environment.change', set);
  set('one');
};";
    fs::write(extension.join("index.js"), code).unwrap();

    let profile = root.with_file_name("terminal-environment-profile");
    let home = profile.join("home");
    fs::create_dir_all(&home).unwrap();
    integration::SCRIPTS
        .set(terminal_suggest_probe::scripts(&home))
        .unwrap();
    let env = json!({ "HOME": home, "HISTFILE": home.join("history"), "LANG": "de_DE" });
    #[cfg(windows)]
    let shell = json!({
        "path": PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        "args": ["-NoLogo", "-NoProfile"], "env": env,
    });
    #[cfg(unix)]
    let shell = json!({ "path": "/bin/bash", "env": env });
    let settings = json!({
        (profiles::key("defaultProfile")): "Own",
        (profiles::key("profiles")): { "Own": shell },
        "terminal.integrated.autoReplies": { "Really? (Y/N)": "Y\r" },
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        files: vec![],
        extensions: vec![extension],
        disable_extensions: false,
    }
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
    let change = |cx: &mut AsyncApp, value: &str| {
        view.update(cx, |app, _| {
            app.send(json!({ "type": "command", "id": CHANGE, "args": [value] }));
        });
    };
    let term = |app: &Workbench| app.active_terminal().unwrap().clone();
    let pid = |app: &Workbench, cx: &App| term(app).read(cx).pid();
    let ready = |app: &Workbench, cx: &App| {
        let term = term(app).read(cx);
        term.typed_text().is_some_and(|text| text.is_empty()) && term.running().is_none()
    };
    // The line of the command has other text, so only the answer has this.
    let show = |name: &str| match cfg!(windows) {
        true => format!("echo \"[$env:{name}]\""),
        false => format!("echo \"[${name}]\""),
    };
    let type_in = |cx: &mut AsyncApp, text: &str| {
        view.update(cx, |app, cx| {
            term(app).update(cx, |term, cx| term.run_text(text, true, false, cx));
        });
    };
    let says = |app: &Workbench, cx: &App, text: &str| term(app).read(cx).contents().contains(text);

    wait_for!(
        |app: &Workbench, _: &App| app.terminal_change("GPUI_TOOLS").as_deref() == Some("one")
    );
    run(cx, "terminalNew");
    wait_for!(ready);
    type_in(cx, &show("GPUI_TOOLS"));
    wait_for!(|app: &Workbench, cx: &App| says(app, cx, "[one]") && ready(app, cx));
    // The language of the profile is not in UTF-8.
    type_in(cx, &show("LANG"));
    wait_for!(|app: &Workbench, cx: &App| says(app, cx, "[en_US.UTF-8]") && ready(app, cx));

    // Someone used this shell, so it gets a sign and stays as it is.
    let first = view.read_with(cx, |app, cx| pid(app, cx));
    change(cx, "two");
    wait_for!(|app: &Workbench, _: &App| app.stale_terminals().len() == 1);
    draw(cx, "terminal-environment-sign");
    let why = view.read_with(cx, |app, _| app.stale_terminals().remove(0));
    assert!(why.ends_with("environment:\n- Tools: Adds the path of the tools"));
    assert_eq!(view.read_with(cx, |app, cx| pid(app, cx)), first);
    // Back to what the shell has, so there is nothing to tell.
    change(cx, "one");
    wait_for!(|app: &Workbench, _: &App| app.stale_terminals().is_empty());
    change(cx, "two");
    wait_for!(|app: &Workbench, _: &App| app.stale_terminals().len() == 1);
    run(cx, "workbench.action.terminal.relaunch");
    wait_for!(|app: &Workbench, cx: &App| {
        app.stale_terminals().is_empty() && pid(app, cx) != first && ready(app, cx)
    });
    let second = view.read_with(cx, |app, cx| pid(app, cx));

    // Nobody used this one, so it starts again by itself.
    change(cx, "three");
    wait_for!(|app: &Workbench, cx: &App| {
        pid(app, cx).is_some_and(|pid| Some(pid) != second) && ready(app, cx)
    });
    assert!(view.read_with(cx, |app, _| app.stale_terminals().is_empty()));
    type_in(cx, &show("GPUI_TOOLS"));
    wait_for!(|app: &Workbench, cx: &App| says(app, cx, "[three]") && ready(app, cx));
    set(cx, "environmentChangesRelaunch", json!(false));
    set(cx, "detectLocale", json!("off"));
    run(cx, "terminalNew");
    wait_for!(ready);
    let third = view.read_with(cx, |app, cx| pid(app, cx));
    change(cx, "four");
    wait_for!(|app: &Workbench, _: &App| app.stale_terminals().len() == 2);
    assert_eq!(view.read_with(cx, |app, cx| pid(app, cx)), third);
    type_in(cx, &show("LANG"));
    wait_for!(|app: &Workbench, cx: &App| says(app, cx, "[de_DE]") && ready(app, cx));

    // What extensions add, as a text.
    run(cx, "workbench.action.terminal.showEnvironmentContributions");
    let text = view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].text().unwrap();
        doc.editor.read(cx).value().to_string()
    });
    assert!(text.contains("## Extension: local.tools"));
    assert!(text.contains("- `GPUI_TOOLS=four`"));
    draw(cx, "terminal-environment-report");

    // The terminal answers a program that waits. The shell shows the command
    // too, so the question must not be in there.
    let ask = if cfg!(windows) {
        "$a = Read-Host ('Really? ' + '(Y/N)'); echo \"got $a\""
    } else {
        "read -p 'Really? ''(Y/N)' a; echo \"got $a\""
    };
    type_in(cx, ask);
    wait_for!(|app: &Workbench, cx: &App| says(app, cx, "got Y") && ready(app, cx));
    draw(cx, "terminal-environment-answer");

    // Without trust, the profiles of the person only count if a setting says so.
    let shells = |cx: &mut AsyncApp| {
        run(cx, "terminalProfile");
        let names = view.read_with(cx, |app, _| {
            let names = app.choices.iter().map(|row| row.title.clone());
            names.collect::<Vec<_>>()
        });
        view.downgrade()
            .update_in(cx, |app, w, cx| app.dismiss(w, cx))
            .unwrap();
        names
    };
    assert!(shells(cx).contains(&"Own".to_owned()));
    view.update(cx, |app, _| app.trust.trusted = false);
    assert!(!shells(cx).contains(&"Own".to_owned()));
    set(cx, "allowInUntrustedWorkspace", json!(true));
    assert!(shells(cx).contains(&"Own".to_owned()));
    run(cx, "terminalNew");
    wait_for!(ready);
    // Extensions have no say here.
    type_in(cx, &show("GPUI_TOOLS"));
    wait_for!(|app: &Workbench, cx: &App| says(app, cx, "[]") && ready(app, cx));
    view.update(cx, |app, _| app.trust.trusted = true);
    println!(
        "Verified variables of extensions in shells, signs and new starts when they change, answers to programs, the language and profiles without trust."
    );
}
