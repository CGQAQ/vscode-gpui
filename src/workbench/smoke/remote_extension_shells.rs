//! Terminals that extensions open in a window for "another computer". Two
//! extensions, one on each side, get programs that say on which side they run.
use super::*;
use crate::{
    remote,
    workbench::{distant::Reach, terminals::profiles},
};
use gpui::AsyncApp;

const MANIFEST: &str = r#"{"publisher":"test","name":"NAME","version":"1.0.0","engines":{"vscode":"^1.93.0"},"extensionKind":["KIND"],
"main":"./main.js","activationEvents":["onStartupFinished"],"contributes":{"commands":[{"command":"test.NAME.open","title":"Open"}]}}"#;

const CODE: &str = r#"const { commands, window, workspace, EventEmitter, Uri } = require('vscode');
exports.activate = context => {
  const id = context.extension.id, name = id.slice(5), root = workspace.workspaceFolders[0].uri;
  const run = (command, call) => context.subscriptions.push(commands.registerCommand(`${id}.${command}`, call));
  const say = text => { window.showInformationMessage(`${name}: ${text}`); };
  let last;
  context.subscriptions.push(window.onDidCloseTerminal(term => { if (term === last) say(`${term.name} has ended with ${term.exitStatus.code}.`); }));
  run('open', async () => {
    last = window.createTerminal({ name: `${name} job`, cwd: Uri.joinPath(root, 'deep'), env: { JOB: name }, message: `For ${name}` });
    last.sendText('folder');
    last.sendText('env JOB');
    last.show();
    if (await last.processId) say(`${last.name} runs.`);
  });
  run('program', () => { last = window.createTerminal({ name: 'Program', shellPath: PROGRAM, shellArgs: ['SHELL', `for ${name}`] }); last.show(); });
  run('missing', () => { last = window.createTerminal({ name: 'Missing', shellPath: '/nowhere/program' }); });
  run('own', () => {
    const write = new EventEmitter();
    window.createTerminal({ name: 'Own', pty: { onDidWrite: write.event, open: () => write.fire(`This is ${process.env.CODE_GPUI_SIDE ?? 'here'}.`), close() {} } }).show();
  });
  run('shells', () => say(window.terminals.map(term => term.name).join(', ')));
  const variables = context.environmentVariableCollection;
  variables.description = 'For tests';
  run('add', value => variables.append('ADDED', value ?? 'one'));
  run('more', () => variables.append('ADDED', 'two'));
};"#;

/// The folder as the window knows it, and the other side.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), there)
}

pub(super) fn launch(root: &Path, cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, there) = folder();
    fs::create_dir_all(there.join("files/deep")).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    let node = std::env::var("CODE_GPUI_NODE").expect("a program that both sides have");
    let shell = fixture.join("shell.mjs");
    let shell = shell.to_str().unwrap().replace('\\', "/");
    let install = |dir: &Path, name: &str, kind: &str| {
        let manifest = MANIFEST.replace("NAME", name).replace("KIND", kind);
        let code = CODE.replace("PROGRAM", &json!(node).to_string());
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("package.json"), manifest).unwrap();
        fs::write(dir.join("main.js"), code.replace("SHELL", &shell)).unwrap();
    };
    let far = there.join("server/extensions/test.far-1.0.0");
    install(&far, "far", "workspace");
    install(&root.join("near"), "near", "ui");
    let settings = json!({
        (profiles::key("defaultProfile")): "Usual",
        (profiles::key("profiles")): { "Usual": {"path": node, "args": [shell, "usual"]} },
        (profiles::key("env")): { "OWN": "from settings" },
    });
    let profile = root.with_file_name("remote-extension-shells-profile");
    fs::create_dir_all(&profile).unwrap();
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![fixture, root.join("near")],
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let term = |app: &Workbench| app.active_terminal().cloned();
    let says = |text: &str| {
        let text = text.to_owned();
        move |app: &Workbench, cx: &App| {
            term(app).is_some_and(|term| term.read(cx).contents().contains(&text))
        }
    };
    let told = |text: &str| {
        let text = text.to_owned();
        move |app: &Workbench, _: &App| {
            let mut all = app.notices.list.items().iter();
            all.any(|notice| notice.text.raw.contains(&text))
        }
    };
    let type_in = |cx: &mut AsyncApp, text: &str| {
        view.update(cx, |app, cx| {
            term(app).unwrap().update(cx, |term, cx| {
                term.run_text(text, true, false, cx);
            });
        });
    };
    let ask = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));

    wait_for!(|app: &Workbench, cx: &App| {
        app.distant.reach() == Reach::Here
            && answers::done(cx)
            && app.is_settled()
            && app.is_loaded("test.far")
            && app.is_loaded("test.near")
    });
    view.update(cx, |app, cx| {
        app.bottom_height = 420.;
        cx.notify();
    });

    // The usual shell over there, in the folder that the extension names.
    let deep = Path::new("files").join("deep").display().to_string();
    for (side, open, ended) in [
        ("far", "test.far.open", "far job has ended with 3."),
        ("near", "test.near.open", "near job has ended with 4."),
    ] {
        ask(cx, open);
        for text in [
            format!("For {side}"),
            "there 80x24 usual".into(),
            deep.clone(),
            format!("JOB={side}"),
        ] {
            wait_for!(says(&text));
        }
        wait_for!(told(&format!("{side}: {side} job runs.")));
        type_in(cx, "env OWN");
        wait_for!(says("OWN=from settings"));
        if side == "far" {
            draw(cx, "remote-extension-shells");
        }
        view.read_with(cx, |app, cx| {
            let term = term(app).unwrap();
            assert!(term.read(cx).is_far() && term.read(cx).pid().is_none());
        });
        type_in(cx, if side == "far" { "exit 3" } else { "exit 4" });
        wait_for!(told(ended));
    }

    // Any program, one that isn't there, and a terminal without a program.
    ask(cx, "test.far.program");
    wait_for!(says("there 80x24 for far"));
    ask(cx, "test.far.missing");
    wait_for!(told("/nowhere/program"));
    ask(cx, "test.far.own");
    wait_for!(says("This is there."));

    // Shells of the user have the variables of extensions over there.
    run(cx, "terminalNew");
    wait_for!(says(" usual"));
    type_in(cx, "env ADDED");
    wait_for!(says("ADDED="));
    ask(cx, "test.far.add");
    ask(cx, "test.near.add");
    wait_for!(|app: &Workbench, _: &App| app.stale_terminals().len() == 1);
    run(cx, "workbench.action.terminal.relaunch");
    wait_for!(|app: &Workbench, _: &App| app.stale_terminals().is_empty());
    type_in(cx, "env ADDED");
    wait_for!(says("ADDED=oneone"));
    // One that nobody has used starts again by itself.
    run(cx, "terminalNew");
    wait_for!(says(" usual"));
    ask(cx, "test.far.more");
    wait_for!(|app: &Workbench, _: &App| app.stale_terminals().len() == 1);
    type_in(cx, "env ADDED");
    wait_for!(says("two"));
    draw(cx, "remote-extension-shells-variables");
    ask(cx, "test.near.shells");
    wait_for!(told("near: Program, Own, node, node"));
    println!(
        "Verified terminals of extensions on both sides that run on another computer: the usual shell, a program, one that is missing, one without a program, their ends, and variables for the shells of the user."
    );
}
