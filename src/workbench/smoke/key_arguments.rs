//! What a shortcut of the user gives to a command of the app.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("key-arguments");
    fs::create_dir_all(&base).unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"] {
        fs::write(base.join(name), "one\n").unwrap();
    }
    let extension = root.with_file_name("key-arguments-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"kinds","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],"contributes":{
            "customEditors":[{"viewType":"kinds.notes","displayName":"Note View",
                "selector":[{"filenamePattern":"*.notes"}],"priority":"option"}],
            "notebooks":[{"type":"cells","displayName":"Cells",
                "selector":[{"filenamePattern":"*.cells"}]}],
            "terminal":{"profiles":[{"id":"kinds.kettle","title":"Kettle"}]},
            "debuggers":[{"type":"kettle","label":"Kettle"}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { debug, window, workspace, EventEmitter } = require('vscode');
const written = new EventEmitter();
exports.activate = context => context.subscriptions.push(
  window.registerCustomEditorProvider('kinds.notes', {
    resolveCustomTextEditor(document, panel) { panel.webview.html = '<p>Notes</p>'; },
  }),
  workspace.registerNotebookSerializer('cells', {
    deserializeNotebook: () => ({ cells: [] }), serializeNotebook: () => new Uint8Array(),
  }),
  window.registerTerminalProfileProvider('kinds.kettle', {
    provideTerminalProfile: () => ({ options: { name: 'Hot kettle',
      pty: { onDidWrite: written.event, open() { written.fire('It boils'); }, close() {} } } }),
  }),
  debug.registerDebugConfigurationProvider('kettle', {
    resolveDebugConfiguration(folder, config) {
      window.showInformationMessage('Debugs ' + config.name + ' with ' + config.water +
        (config.noDebug ? ' alone' : ''));
    },
  }));
",
    )
    .unwrap();
    let file = base.join("a.txt");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![extension],
    }
}

fn front(app: &Workbench) -> Option<&Tab> {
    app.tabs.get(app.active)
}

/// The language of a new text in front.
fn is_new(app: &Workbench, language: &str) -> bool {
    let doc = front(app).and_then(Tab::text);
    doc.is_some_and(|doc| doc.path.is_none() && doc.language() == language)
}

fn told(app: &Workbench, text: &str) -> bool {
    let mut items = app.notices.list.items().iter();
    items.any(|item| item.text.raw.contains(text))
}

fn row(app: &Workbench) -> Option<String> {
    let path = app.explorer.selection.cursor.as_ref()?;
    Some(path.file_name()?.to_string_lossy().into_owned())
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
    let press = |cx: &mut AsyncApp, keys: &'static str| {
        for name in keys.split(' ') {
            key(cx, name);
            draw(cx, "");
        }
    };
    let types = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let doc = front(app).and_then(Tab::text).expect("a text");
                doc.editor.read(cx).focus_handle(cx).is_focused(w)
            })
            .unwrap()
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.kinds"));

    let file = settings::profile().unwrap().join("keybindings.json");
    let new = "workbench.action.files.newUntitledFile";
    let shell = "workbench.action.terminal.newWithProfile";
    let config = json!({"type": "kettle", "request": "launch", "name": "Tea", "water": "rain"});
    let rules = [
        ("0", "workbench.action.quickOpen", json!("b.t")),
        (
            "1",
            "workbench.action.openSettings",
            json!("editor.tabSize"),
        ),
        ("2", new, json!({"languageId": "json"})),
        ("3", new, json!({"viewType": "cells"})),
        (
            "4",
            new,
            json!({"languageId": "markdown", "viewType": "kinds.notes"}),
        ),
        (
            "5",
            "workbench.action.editor.changeLanguageMode",
            json!("Rust"),
        ),
        (
            "6",
            "workbench.actions.view.problems",
            json!({"preserveFocus": true}),
        ),
        ("7", "list.focusDown", json!(3)),
        (
            "8",
            shell,
            json!({"profileName": "Kettle", "location": "editor"}),
        ),
        (
            "9",
            "workbench.action.debug.start",
            json!({"config": config, "noDebug": true}),
        ),
        ("u", "list.focusUp", json!(100)),
        ("p", shell, json!({"profileName": "Teapot"})),
        (
            "o",
            "workbench.explorer.fileView.focus",
            json!({"preserveFocus": true}),
        ),
        (
            "l",
            "workbench.action.editor.changeLanguageMode",
            json!("Tea"),
        ),
    ];
    let rules = rules.map(
        |(name, id, args)| json!({"key": format!("ctrl+alt+{name}"), "command": id, "args": args}),
    );
    fs::write(&file, json!(rules).to_string()).unwrap();
    wait_for!(|app: &Workbench, _: &App| app.contributions.has_user_keys());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();

    // A text to look for.
    press(cx, "ctrl-alt-0");
    view.read_with(cx, |app, cx| assert_eq!(app.query.read(cx).value(), "b.t"));
    draw(cx, "key-arguments-files");
    press(cx, "escape ctrl-alt-1");
    wait_for!(|app: &Workbench, cx: &App| matches!(front(app),
        Some(Tab::Settings(page)) if page.filter.read(cx).value() == "editor.tabSize"));

    // New files, and the language of a text.
    press(cx, "ctrl-alt-2");
    wait_for!(|app: &Workbench, _: &App| is_new(app, "json"));
    press(cx, "ctrl-alt-5");
    wait_for!(|app: &Workbench, _: &App| is_new(app, "rust"));
    press(cx, "ctrl-alt-l");
    wait_for!(|app: &Workbench, _: &App| told(app, "There is no language with the name Tea."));
    assert!(view.read_with(cx, |app, _| is_new(app, "rust")));

    // Views that leave the keyboard where it is, and stay.
    for _ in 0..2 {
        press(cx, "ctrl-alt-6");
        assert!(view.read_with(cx, |app, _| app.bottom_visible
            && app.bottom == Bottom::Problems));
        assert!(types(cx));
    }
    press(cx, "ctrl-alt-o");
    assert!(types(cx));
    draw(cx, "key-arguments-view");

    press(cx, "ctrl-alt-3");
    wait_for!(|app: &Workbench, _: &App| front(app).is_some_and(|tab| tab.book().is_some()));
    press(cx, "ctrl-alt-4");
    wait_for!(|app: &Workbench, _: &App| matches!(front(app),
        Some(Tab::Custom(page)) if page.pane.view_type.as_deref() == Some("kinds.notes") && page.is_untitled()));

    // Several rows at once.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.sidebar_visible = true;
            app.explorer.selection.single(None);
            w.focus(&app.explorer.focus, cx);
        })
        .unwrap();
    draw(cx, "");
    press(cx, "home");
    let first = view.read_with(cx, |app, _| row(app));
    press(cx, "ctrl-alt-7");
    let third = view.read_with(cx, |app, _| row(app));
    press(cx, "up up up");
    assert_eq!(view.read_with(cx, |app, _| row(app)), first);
    assert_ne!(third, first);
    press(cx, "end ctrl-alt-u");
    assert_eq!(view.read_with(cx, |app, _| row(app)), first);

    // A terminal of an extension by its name, and one that nobody has.
    press(cx, "ctrl-alt-8");
    wait_for!(|app: &Workbench, _: &App| matches!(front(app), Some(Tab::Terminal(_))));
    draw(cx, "key-arguments-terminal");
    press(cx, "ctrl-alt-p");
    wait_for!(|app: &Workbench, _: &App| told(app, "Teapot"));

    // A program that no launch file has.
    press(cx, "ctrl-alt-9");
    wait_for!(|app: &Workbench, _: &App| told(app, "Debugs Tea with rain alone"));
    draw(cx, "key-arguments-debug");
    fs::remove_file(&file).unwrap();

    println!(
        "Verified arguments of commands in shortcuts: texts of Quick Open and Settings, new files, languages, views, lists, terminals and debugging."
    );
}
