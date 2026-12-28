//! Shortcuts that name a key by its place, first with the keyboard of the
//! United States, then with one of France, where Q and A are the other way round.
use super::*;
use gpui::AsyncApp;
use menus::key_places::pretend;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("key-places");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("a.txt");
    fs::write(&file, "one\n").unwrap();
    let extension = root.with_file_name("key-places-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"places","displayName":"Places","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"commands":[{"command":"places.own","title":"Places: Own Key"},
            {"command":"places.user","title":"Places: Key of the User"},
            {"command":"places.chord","title":"Places: Two Keys"}],
        "keybindings":[{"key":"ctrl+alt+[KeyA]","mac":"ctrl+alt+[KeyA]","command":"places.own"}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window } = require('vscode');
let count = 0;
exports.activate = context => context.subscriptions.push(...['own', 'user', 'chord'].map(name =>
  commands.registerCommand('places.' + name, () => window.showInformationMessage(name + ' ' + ++count))));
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

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let os = cx.update(|cx| cx.platform_info().os);
    // The next message has the next number, so nothing ran in between.
    let count = std::cell::Cell::new(0);
    let runs = async |cx: &mut AsyncApp, keys: &'static str, name: &str| {
        for one in keys.split(' ') {
            key(cx, one);
            draw(cx, "");
        }
        count.set(count.get() + 1);
        let text = format!("{name} {}", count.get());
        wait_until!(view, cx, |app: &Workbench, _: &App| {
            (app.notices.list.items().iter()).any(|item| item.text.raw == text)
        });
    };
    let named = |cx: &mut AsyncApp, id: &str| {
        view.read_with(cx, |app, _| app.key_names(os).get(id).cloned())
            .unwrap_or_default()
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("fixture.places"));
    pretend(&[]);
    view.update(cx, |app, cx| app.keyboard_changed(cx));
    let rules = json!([
        {"key": "ctrl+shift+alt+[Digit9]", "command": "places.user"},
        {"key": "Ctrl+Alt+[KeyW] [KeyQ]", "command": "places.chord"},
    ]);
    let file = settings::profile().unwrap().join("keybindings.json");
    fs::write(&file, rules.to_string()).unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .contributions
        .has_user_keys());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    runs(cx, "ctrl-alt-a", "own").await;
    runs(cx, "ctrl-alt-shift-9", "user").await;
    runs(cx, "ctrl-alt-w q", "chord").await;
    assert!(named(cx, "places.chord").ends_with("W Q"));

    // The other keyboard. The shortcuts stay where they are, under other names.
    pretend(&[("KeyQ", "a"), ("KeyA", "q"), ("KeyW", "z"), ("KeyZ", "w")]);
    view.update(cx, |app, cx| app.keyboard_changed(cx));
    draw(cx, "");
    // This one is nothing now.
    key(cx, "ctrl-alt-a");
    draw(cx, "");
    runs(cx, "ctrl-alt-q", "own").await;
    runs(cx, "ctrl-alt-z a", "chord").await;
    runs(cx, "ctrl-alt-shift-9", "user").await;
    assert!(named(cx, "places.chord").ends_with("Z A"));
    assert!(named(cx, "places.own").ends_with('Q'));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.search_shortcuts("places", w, cx))
        .unwrap();
    draw(cx, "key-places");
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text, rules.to_string());
    fs::remove_file(&file).unwrap();
    println!(
        "Verified shortcuts of the user and of an extension that name keys by their place, with two layouts of the keyboard."
    );
}
