//! The commands of Keyboard Shortcuts: their keys, the menu of a row, the
//! condition of a shortcut, other searches, and what is copied.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("shortcuts");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("a.txt");
    fs::write(&file, "one two\n").unwrap();
    let extension = root.with_file_name("shortcuts-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"tea","displayName":"Tea Time","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"commands":[
            {"command":"tea.boil","title":"Boil Water"},{"command":"tea.pour","title":"Pour Tea"}],
        "keybindings":[{"key":"ctrl+alt+shift+f9","command":"tea.boil","when":"editorTextFocus"}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window } = require('vscode');
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('tea.boil', () => window.showInformationMessage('boiled')),
  commands.registerCommand('tea.pour', () => window.showInformationMessage('poured')));
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![extension],
    }
}

fn page(app: &Workbench) -> &menus::shortcuts::Page {
    app.active_shortcuts().expect("Keyboard Shortcuts")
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let search = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = page(app).query.clone();
                w.focus(&query.focus_handle(cx), cx);
                query.update(cx, |field, cx| field.replace_all(text.to_owned(), w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let query = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| page(app).query.read(cx).value());
    let mode = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| page(app).state(cx));
    let shown = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let ids = page(app).shown().into_iter();
            ids.map(String::from).collect::<Vec<_>>()
        })
    };
    let rows = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| page(app).lines(cx));
    let copied = |cx: &mut AsyncApp| view.update(cx, |app, cx| app.clipboard_text(cx));
    let rules = || {
        let path = settings::profile().unwrap().join("keybindings.json");
        let text = fs::read_to_string(path).unwrap_or_default();
        serde_json::from_str::<Value>(&text).unwrap_or_default()
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.tea"));
    draw(cx, "");
    // Outside of the page, its commands do nothing.
    run(cx, "keybindings.editor.removeKeybinding");
    press(cx, "cmd-k cmd-s");

    // An extension is found by its name.
    search(cx, "@ext:\"tea time\"");
    assert_eq!(shown(cx), ["tea.boil", "tea.pour"]);
    // The field keeps Enter. Arrows go to the list.
    press(cx, "enter");
    assert_eq!(mode(cx), "browse");
    press(cx, "cmd-down");

    // Another key for the first command.
    press(cx, "cmd-k cmd-a");
    assert_eq!(mode(cx), "add");
    press(cx, "ctrl-alt-shift-f8 enter");
    draw(cx, "shortcuts-page-add");
    press(cx, "cmd-enter");
    let expected = |keys: &str, when: &str| serde_json::json!({"command": "tea.boil", "key": keys, "when": when});
    let (f8, f9) = ("ctrl+shift+alt+f8", "ctrl+shift+alt+f9");
    assert_eq!(
        rules(),
        serde_json::json!([expected(f8, "editorTextFocus")])
    );
    // The new one belongs to the user.
    assert_eq!(shown(cx), ["tea.boil", "tea.pour"]);

    // Its condition, with names to choose from.
    search(cx, "@source:user");
    press(cx, "down");
    assert_eq!(rows(cx), [format!("{f8} tea.boil editorTextFocus User")]);
    press(cx, "cmd-k cmd-e");
    assert_eq!(mode(cx), "when editorTextFocus");
    press(cx, "e d i t o r l a n g");
    draw(cx, "shortcuts-page-names");
    assert_eq!(mode(cx), "when editorlang > editorLangId");
    press(cx, "escape");
    assert_eq!(mode(cx), "when editorlang");
    press(cx, "ctrl-space enter");
    assert_eq!(mode(cx), "when editorLangId");
    press(cx, "space = = space x");
    draw(cx, "shortcuts-page-when");
    press(cx, "escape");
    assert_eq!(mode(cx), "browse");
    assert_eq!(
        rules(),
        serde_json::json!([expected(f8, "editorTextFocus")])
    );
    press(cx, "cmd-k cmd-e cmd-a i s L i n u x enter");
    assert_eq!(rules(), serde_json::json!([expected(f8, "isLinux")]));
    assert_eq!(rows(cx), [format!("{f8} tea.boil isLinux User")]);

    // The condition of an extension's shortcut needs a rule of its own.
    search(cx, "@command:tea.boil+when:editorTextFocus");
    assert_eq!(rows(cx).len(), 1);
    // Copies.
    press(cx, "cmd-down cmd-c");
    let text = copied(cx).unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value, expected(f9, "editorTextFocus"));
    assert!(text.starts_with("{\n  \"key\""), "{text}");
    run(cx, "keybindings.editor.copyCommandKeybindingEntry");
    assert_eq!(copied(cx).as_deref(), Some("tea.boil"));
    run(cx, "keybindings.editor.copyCommandTitle");
    assert_eq!(copied(cx).as_deref(), Some("Boil Water"));
    // The menu of the row, by key.
    press(cx, "shift-f10");
    let menus = menu_key_probe::opened();
    assert!(
        menus.iter().any(|(about, _)| about == "shortcut"),
        "{menus:?}"
    );

    // The same keys on other commands.
    search(cx, "@command:wrap");
    press(cx, "cmd-down");
    run(cx, "keybindings.editor.showConflicts");
    assert_eq!(query(cx), "\"alt+z\"");
    assert!(shown(cx).contains(&"wrap".to_owned()), "{:?}", shown(cx));

    // Keys go into the search field, two at most.
    press(cx, "alt-k");
    assert_eq!(mode(cx), "listen");
    draw(cx, "shortcuts-page-record");
    press(cx, "cmd-k");
    let primary = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    assert_eq!(query(cx), format!("\"{primary}+k\""));
    let many = shown(cx).len();
    press(cx, "cmd-s");
    assert_eq!(query(cx), format!("\"{primary}+k {primary}+s\""));
    assert!(shown(cx).len() < many && !shown(cx).is_empty());
    draw(cx, "shortcuts-page-keys");
    press(cx, "enter");
    assert_eq!(query(cx), "\"enter\"");
    press(cx, "escape");
    assert_eq!(mode(cx), "browse");
    assert_eq!(query(cx), "\"enter\"");
    press(cx, "escape");
    assert_eq!(query(cx), "");

    // Precedence puts the shortcuts of the user first.
    let first = shown(cx).swap_remove(0);
    press(cx, "alt-p");
    draw(cx, "shortcuts-page-precedence");
    assert_eq!(shown(cx)[..2], ["tea.boil", "tea.boil"]);
    press(cx, "alt-p");
    assert_eq!(shown(cx)[0], first);

    // The three sources.
    run(cx, "keybindings.editor.showExtensionKeybindings");
    assert_eq!(query(cx), "@source:extension");
    assert!(shown(cx).contains(&"tea.boil".to_owned()));
    run(cx, "keybindings.editor.showDefaultKeybindings");
    assert_eq!(query(cx), "@source:system");
    assert!(!shown(cx).contains(&"tea.boil".to_owned()));
    run(cx, "keybindings.editor.showUserKeybindings");
    assert_eq!(shown(cx), ["tea.boil"]);

    // Earlier searches come back with Up, until they are forgotten.
    wait_for!(|app: &Workbench, _: &App| app.searches.has("@source:user"));
    press(cx, "up");
    let older = query(cx);
    assert!(!older.is_empty() && older != "@source:user", "{older}");
    press(cx, "down");
    assert_eq!(query(cx), "@source:user");
    run(cx, "keybindings.editor.clearSearchHistory");
    press(cx, "up");
    assert_eq!(query(cx), "@source:user");

    // Taking the key away, and taking that back.
    press(cx, "down delete");
    assert_eq!(mode(cx), "review");
    press(cx, "cmd-enter");
    assert_eq!(rules(), serde_json::json!([]));
    search(cx, "@command:tea.boil");
    press(cx, "cmd-down cmd-k cmd-e cmd-a i s M a c enter");
    let removal = serde_json::json!({
        "command": "-tea.boil", "key": f9, "when": "editorTextFocus"
    });
    assert_eq!(rules(), serde_json::json!([removal, expected(f9, "isMac")]));
    draw(cx, "shortcuts-page-changed");
    press(cx, "shift-delete");
    press(cx, "cmd-enter");
    assert_eq!(rules(), serde_json::json!([]));

    println!(
        "Verified the commands of Keyboard Shortcuts: another key, conditions with names, recorded searches, precedence, sources, copies, the menu of a row and earlier searches."
    );
}
