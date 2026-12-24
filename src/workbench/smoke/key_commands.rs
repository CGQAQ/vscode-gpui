//! Commands for keys: several with one key, earlier texts of a field, the
//! parts of a view, and AltGr.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp, KeyDownEvent, Keystroke, Modifiers, PlatformInput};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("key-commands");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("a.txt");
    fs::write(&file, "").unwrap();
    let extension = root.with_file_name("key-commands-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"pot","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window } = require('vscode');
const wait = () => new Promise(done => setTimeout(done, 100));
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('pot.fill', async (text, times) => {
    await wait();
    const editor = window.activeTextEditor;
    await editor.edit(edit => edit.insert(editor.selection.active, text.repeat(times)));
  }),
  commands.registerCommand('pot.drop', async () => { await wait(); throw new Error('The pot broke'); }),
  commands.registerCommand('pot.both', () => commands.executeCommand('runCommands', { commands: [
    { command: 'pot.fill', args: ['!', 1] }, { command: 'pot.fill', args: ['?', 2] }] })));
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

fn text(app: &Workbench, cx: &App) -> String {
    let editor = app.tabs[app.active].editor().expect("an editor");
    editor.read(cx).value().to_string()
}

fn told(app: &Workbench, text: &str) -> bool {
    let mut items = app.notices.list.items().iter();
    items.any(|item| item.text.raw.contains(text))
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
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
    let filter =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.problem_view.filter.text.clone());
    let in_list = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| app.problem_view.focus.is_focused(w))
            .unwrap()
    };
    let query = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let finder = app.active_finder(cx).expect("a search");
            finder.field(search::history::Field::Query).read(cx).value()
        })
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.pot"));

    // The filter of Problems keeps its texts, and Ctrl with an arrow goes to
    // the list and back.
    run(cx, problems::VIEW);
    press(cx, "cmd-f o n e");
    assert_eq!(filter(cx), "one");
    wait_for!(|app: &Workbench, _: &App| app.searches.has("one"));
    press(cx, "cmd-a t w o");
    wait_for!(|app: &Workbench, _: &App| app.searches.has("two"));
    press(cx, "up");
    assert_eq!(filter(cx), "one");
    press(cx, "alt-down");
    assert_eq!(filter(cx), "two");
    draw(cx, "key-commands-filter");
    press(cx, "cmd-down");
    assert!(in_list(cx));
    press(cx, "cmd-up");
    assert!(!in_list(cx));
    press(cx, "cmd-a x");
    assert_eq!(filter(cx), "x");
    press(cx, "cmd-a backspace");

    // One key for several commands, also of extensions.
    let file = settings::profile().unwrap().join("keybindings.json");
    let write = |text: &str| json!({"command": "type", "args": {"text": text}});
    let rules = json!([
        { "key": "ctrl+alt+1", "command": "runCommands", "args": { "commands": [
            write("tea"), { "command": "pot.fill", "args": [" hot", 2] },
            "editor.action.insertLineAfter", write("end")] } },
        { "key": "ctrl+alt+2", "command": "runCommands", "args": { "commands": [
            { "command": "runCommands", "args": { "commands": ["pot.drop"] } }, write("never")] } },
        { "key": "ctrl+alt+3", "command": "runCommands", "args": { "commands": "pot.fill" } },
        { "key": "ctrl+alt+4", "command": "runCommands", "args": { "commands": [] } },
        { "key": "ctrl+alt+5", "command": "history.showPrevious" },
        { "key": "ctrl+alt+6", "command": "pot.both" },
        { "key": "ctrl+alt+q", "command": "type", "args": { "text": "Q" } },
        { "key": "up", "command": "-history.showPrevious" },
    ]);
    fs::write(&file, rules.to_string()).unwrap();
    wait_for!(|app: &Workbench, _: &App| app.contributions.has_user_keys());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    press(cx, "ctrl-alt-1");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx) == "tea hot hot\nend");
    draw(cx, "key-commands-several");
    press(cx, "ctrl-alt-2");
    wait_for!(|app: &Workbench, _: &App| told(app, "The pot broke"));
    press(cx, "ctrl-alt-3");
    wait_for!(|app: &Workbench, _: &App| told(app, "has received an argument with incorrect type"));
    press(cx, "ctrl-alt-4");
    wait_for!(|app: &Workbench, _: &App| told(app, "has not received commands to run"));
    draw(cx, "key-commands-errors");
    press(cx, "ctrl-alt-6");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx) == "tea hot hot\nend!??");

    // Another key for earlier texts, instead of Up.
    press(cx, "cmd-f cmd-a t e a enter");
    // A search counts once it has been there for a moment.
    cx.background_executor()
        .timer(Duration::from_millis(700))
        .await;
    press(cx, "cmd-a e n d enter");
    assert_eq!(query(cx), "end");
    press(cx, "up");
    assert_eq!(query(cx), "end");
    press(cx, "ctrl-alt-5");
    assert_eq!(query(cx), "tea");
    press(cx, "down");
    assert_eq!(query(cx), "end");
    press(cx, "escape");

    // AltGr types, unless the setting makes it Ctrl+Alt.
    if cfg!(windows) {
        let send = |cx: &mut AsyncApp, name: &str, typed: &str| {
            let event = KeyDownEvent {
                keystroke: Keystroke {
                    modifiers: Modifiers::control() | Modifiers::alt(),
                    key: name.into(),
                    key_char: Some(typed.into()),
                },
                is_held: false,
                prefer_character_input: true,
            };
            let taken = handle
                .update(cx, |_, w, cx| {
                    w.dispatch_event(PlatformInput::KeyDown(event), cx)
                        .default_prevented
                })
                .unwrap();
            draw(cx, "");
            taken
        };
        let before = view.read_with(cx, text);
        assert!(!send(cx, "q", "@"));
        assert_eq!(view.read_with(cx, text), before);
        view.update(cx, |app, cx| {
            app.write_preference(false, menus::ALT_GR, json!(true), cx)
                .unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        assert!(send(cx, "q", "@"));
        assert!(view.read_with(cx, text).contains('Q'));
        assert!(!send(cx, "e", "\u{20ac}"));
    }
    fs::remove_file(&file).unwrap();

    println!(
        "Verified several commands with one key and their errors, earlier texts in fields, keys between the parts of a view, and AltGr as Ctrl+Alt."
    );
}
