//! Links to websites: the question, the list of trusted sites and its file,
//! links of a trusted folder, another browser, and an address to type. Also what
//! else `env` does for an extension: links of other programs, which ask first,
//! and the usual shell.
use super::{terminals::profiles, *};
use gpui::{AnyWindowHandle, AsyncApp};

const OPENER: &str = "const { commands, env, Uri, window } = require('vscode');
exports.activate = context => {
  const status = window.createStatusBarItem();
  status.text = 'Ready';
  status.show();
  let runs = 0;
  context.subscriptions.push(status, commands.registerCommand('links.open', async () => {
    const opened = await env.openExternal(Uri.parse('https://docs.example.org/guide'));
    status.text = ++runs + ' ' + opened;
  }), commands.registerCommand('links.join', async () => {
    status.text = 'joined ' + await env.openExternal(Uri.parse('meeting-app://join/room?id=1&name=a%20b'));
  }), env.onDidChangeShell(path => { status.text = 'shell ' + (path === env.shell) + ' ' + path; }));
};
";

const FILE: &str = "See https://other.example.net/page for more.\n";
const ALWAYS: &str = "workbench.trustedDomains.promptInTrustedWorkspace";

pub(super) fn launch(root: &Path) -> Launch {
    let folder = root.with_file_name("sites");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("links.txt"), FILE).unwrap();
    let dir = root.with_file_name("opener");
    fs::create_dir_all(&dir).unwrap();
    let package = json!({"name":"opener", "displayName":"Opener", "publisher":"fixture", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./extension.cjs", "activationEvents":["*"],
        "contributes":{"commands":[{"command":"links.open", "title":"Links: Open"}]}});
    fs::write(dir.join("package.json"), package.to_string()).unwrap();
    fs::write(dir.join("extension.cjs"), OPENER).unwrap();
    Launch {
        project: workspace::Project::open(vec![folder.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![dir],
    }
}

fn other_shell() -> String {
    if cfg!(windows) {
        let root = std::env::var("SystemRoot").unwrap();
        return format!(r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe");
    }
    let usual = std::env::var("SHELL").unwrap_or_default();
    let other = if usual == "/bin/bash" {
        "/bin/sh"
    } else {
        "/bin/bash"
    };
    other.to_owned()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        let command = |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
            app.command(&Cmd(id), w, cx);
        };
        view.downgrade().update_in(cx, command).unwrap();
        draw(cx, "");
    };
    let execute = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    let says = |app: &Workbench, text: &str| app.status.iter().any(|one| one.entry.text == text);
    // The last thing that the window told, once.
    let told = |cx: &mut AsyncApp| view.update(cx, |app, _| app.toast.take().map(|toast| toast.1));
    let expect = |cx: &mut AsyncApp, button: &str| {
        cx.update(|cx| answers::expect(cx, sites::QUESTION, button));
    };
    let copied = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| app.clipboard_text(cx));
    let listed = |app: &Workbench| match &app.picker {
        Some(Picker::Extension {
            items: Some(items), ..
        }) => items.iter().map(|item| item.label.clone()).collect(),
        _ => Vec::<String>::new(),
    };
    let rules = settings::profile().unwrap().join("trusted-domains.jsonc");

    cx.update(answers::install_all);
    wait_for!(|app: &Workbench, _: &App| app.host.is_some() && app.trust.trusted);
    wait_for!(|app: &Workbench, _: &App| says(app, "Ready"));
    told(cx);

    // An extension opens a page. Nothing opens without the button for it.
    expect(cx, "Cancel");
    execute(cx, "links.open");
    wait_for!(|app: &Workbench, _: &App| says(app, "1 false"));
    assert_eq!(told(cx), None);
    expect(cx, "Copy");
    execute(cx, "links.open");
    wait_for!(|app: &Workbench, _: &App| says(app, "2 false"));
    assert_eq!(
        copied(cx).as_deref(),
        Some("https://docs.example.org/guide")
    );
    assert_eq!(told(cx), None);
    expect(cx, "Open");
    execute(cx, "links.open");
    wait_for!(|app: &Workbench, _: &App| says(app, "3 true"));
    let opened = "Open link: https://docs.example.org/guide";
    assert_eq!(told(cx).as_deref(), Some(opened));
    assert!(!rules.exists());

    // A link of another program is no page. The question names what it is for.
    let question =
        "An extension wants to open a “meeting-app” link in another program. Do you allow this?";
    for (button, result) in [("Cancel", "joined false"), ("Open", "joined true")] {
        cx.update(|cx| answers::expect(cx, question, button));
        execute(cx, "links.join");
        wait_for!(|app: &Workbench, _: &App| says(app, result));
    }
    let joined = "Open link: meeting-app://join/room?id=1&name=a%20b";
    assert_eq!(told(cx).as_deref(), Some(joined));

    // The extension hears which shell new terminals have.
    let shell = other_shell();
    view.update(cx, |app, cx| {
        let list = json!({ "Second": { "path": shell } });
        app.set_preference(false, &profiles::key("profiles"), list, cx);
        app.set_preference(false, &profiles::key("defaultProfile"), json!("Second"), cx);
    });
    let told_shell = format!("shell true {shell}");
    wait_for!(|app: &Workbench, _: &App| says(app, &told_shell));

    // Trusting the site opens the page, and the next one without a question.
    expect(cx, "Configure Trusted Domains");
    execute(cx, "links.open");
    let offers = [
        "Trust https://docs.example.org",
        "Trust example.org and all its subdomains",
        "Trust all domains (disables link protection)",
        "Manage Trusted Domains",
    ];
    wait_for!(|app: &Workbench, _: &App| listed(app) == offers);
    draw(cx, "sites-offers");
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| says(app, "4 true"));
    assert_eq!(told(cx).as_deref(), Some(opened));
    execute(cx, "links.open");
    wait_for!(|app: &Workbench, _: &App| says(app, "5 true"));
    assert_eq!(told(cx).as_deref(), Some(opened));
    let text = fs::read_to_string(&rules).unwrap();
    assert!(text.starts_with("// Links matching") && text.contains("\n\t\"*.example.org\"\n"));

    // The list is a file. The cursor is at the first rule.
    run(cx, sites::MANAGE);
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs.get(app.active).and_then(Tab::text);
        doc.is_some_and(|doc| doc.path.as_deref() == Some(rules.as_path()))
    });
    draw(cx, "sites-file");
    let editor = view.read_with(cx, |app, _| {
        app.tabs[app.active].text_editor().unwrap().clone()
    });
    let rest = editor.read_with(cx, |state, _| {
        state.text().to_string()[state.cursor()..].to_owned()
    });
    assert!(rest.starts_with("\"*.example.org\""), "{rest}");
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            editor.update(cx, |state, cx| {
                let text = text.replace("*.example.org", "https://example.org");
                state.replace_all(text, w, cx);
            });
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].dirty());
    // Only what is saved counts.
    execute(cx, "links.open");
    wait_for!(|app: &Workbench, _: &App| says(app, "6 true"));
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    expect(cx, "Cancel");
    execute(cx, "links.open");
    wait_for!(|app: &Workbench, _: &App| says(app, "7 false"));
    told(cx);

    // Links in files of a trusted folder open at once, unless a setting asks.
    let file = view.read_with(cx, |app, _| app.workspace.root.join("links.txt"));
    let follow = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_text(&file, Default::default(), w, cx));
                let at = Pos {
                    line: 0,
                    character: 10,
                };
                app.set_selection(app.active, at, at, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    follow(cx);
    wait_for!(|app: &Workbench, cx: &App| app.link_at_cursor(cx));
    run(cx, "editor.action.openLink");
    let linked = "Open link: https://other.example.net/page";
    wait_for!(|app: &Workbench, _: &App| app.toast.as_ref().is_some_and(|toast| toast.1 == linked));
    told(cx);
    let before = view.read_with(cx, |app, cx| app.link_answer(cx));
    view.update(cx, |app, cx| {
        app.set_preference(false, ALWAYS, json!(true), cx)
    });
    // The extension host finds the links again after a changed setting.
    wait_for!(|app: &Workbench, cx: &App| {
        let now = app.link_answer(cx);
        now.is_some() && now != before
    });
    expect(cx, "Copy");
    run(cx, "editor.action.openLink");
    wait_for!(|app: &Workbench, cx: &App| {
        app.clipboard_text(cx).as_deref() == Some("https://other.example.net/page")
    });
    assert_eq!(told(cx), None);

    // Another browser, and an address that the user types.
    view.update(cx, |app, cx| {
        app.set_preference(false, "workbench.externalBrowser", json!("firefox"), cx);
    });
    let typed = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.query
                    .update(cx, |query, cx| query.set_value(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
        key(cx, "enter");
    };
    execute(cx, "workbench.action.url.openUrl");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    typed(cx, "https://example.org/typed");
    let chosen = "Open link in firefox: https://example.org/typed";
    wait_for!(|app: &Workbench, _: &App| app.toast.as_ref().is_some_and(|toast| toast.1 == chosen));
    execute(cx, "workbench.action.url.openUrl");
    wait_for!(|app: &Workbench, cx: &App| {
        app.picker.is_some() && app.query.read(cx).value() == "https://example.org/typed"
    });
    draw(cx, "sites-address");
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());

    // A page of this computer is always trusted, from any part of the window.
    told(cx);
    handle
        .update(cx, |_, w, cx| {
            sites::follow("http://localhost:3000/", sites::From::Elsewhere, w, cx);
        })
        .unwrap();
    draw(cx, "");
    let local = "Open link in firefox: http://localhost:3000/";
    assert_eq!(told(cx).as_deref(), Some(local));

    run(cx, sites::TOOLS);
    let none = "No page of an extension is open.";
    assert_eq!(told(cx).as_deref(), Some(none));
    run(cx, sites::LOG);
    view.read_with(cx, |app, cx| {
        assert!(app.tab_open(Bottom::Output) && app.channels.selected.is_none());
        let log = app.channels.editor.as_ref().unwrap().read(cx);
        assert!(log.text().to_string().contains(none));
    });
    draw(cx, "sites-log");
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified the question before a website opens, trusted sites in a list and in their file, links of a trusted folder, another browser, a typed address, links of other programs, the usual shell and the log of the window."
    );
}
