//! Conditions of shortcuts, menus and buttons that need the window and the
//! extension host, shortcuts that go away, and buttons with a second command.
use super::*;
use gpui::{AsyncApp, Modifiers, ModifiersChangedEvent, PlatformInput};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("conditions");
    fs::create_dir(&base).unwrap();
    fs::write(base.join("one.txt"), "one\n").unwrap();
    fs::write(base.join("two.txt"), "two\n").unwrap();
    let extension = root.with_file_name("conditions-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"conditions","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "configuration":{"properties":{"conditions.on":{"type":"boolean","default":true}}},
          "commands":[
            {"command":"conditions.say","title":"Say","icon":"$(comment)"},
            {"command":"conditions.more","title":"Say More","icon":"$(gear)"},
            {"command":"conditions.pair","title":"Say to Both"}],
          "menus":{
            "editor/title":[{"command":"conditions.say","alt":"conditions.more","group":"navigation"}],
            "editor/context":[
              {"command":"conditions.pair","when":"groupEditorsCount > 1 && !inlineSuggestionVisible"}]},
          "keybindings":[
            {"command":"conditions.down","key":"down","when":"editorTextFocus && suggestWidgetVisible"},
            {"command":"conditions.picker","key":"ctrl+alt+8","when":"inQuickOpen"},
            {"command":"-workbench.action.files.save","key":"ctrl+s","mac":"cmd+s"},
            {"command":"conditions.save","key":"ctrl+s","mac":"cmd+s","when":"groupEditorsCount > 1"}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, languages, window, CompletionItem } = require('vscode');
exports.activate = context => {
  for (const name of ['say', 'more', 'pair', 'down', 'picker', 'save', 'user'])
    context.subscriptions.push(commands.registerCommand('conditions.' + name,
      () => window.showInformationMessage('did ' + name)));
  context.subscriptions.push(
    commands.registerCommand('conditions.mode', () => commands.executeCommand('setContext', 'conditions.mode', 'insert')),
    languages.registerCompletionItemProvider({ pattern: '**/*.txt' }, {
      provideCompletionItems: () => ['robin', 'wren'].map(name => new CompletionItem(name)),
    }));
};
",
    )
    .unwrap();
    let files = ["one.txt", "two.txt"].map(|name| base.join(name).into());
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: files.into(),
        extensions: vec![extension],
    }
}

/// How often a command of the extension ran.
fn count(app: &Workbench, name: &str) -> usize {
    let text = format!("did {name}");
    app.output
        .iter()
        .filter(|line| line.contains(&text))
        .count()
}

fn listed(app: &Workbench) -> bool {
    let menu = app.completion.menu();
    menu.is_some_and(|menu| menu.state == completions::State::Open)
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, Modifiers),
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
    let held = |cx: &mut AsyncApp, modifiers: Modifiers| {
        let event = PlatformInput::ModifiersChanged(ModifiersChangedEvent {
            modifiers,
            capslock: Default::default(),
        });
        handle
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(cx, "");
    };
    let buttons = |app: &Workbench, cx: &App| app.editor_title_actions(500., 0, cx);
    let pair = |app: &Workbench| {
        let menus = app.contributions.menus().unwrap();
        let entry = |item: &&host::MenuEntry| item.id.as_deref() == Some("conditions.pair");
        menus
            .editor
            .iter()
            .find(entry)
            .is_some_and(|item| item.visible & 1 != 0)
    };
    wait_for!(|app: &Workbench, cx: &App| buttons(app, cx).len() == 1 && pair(app));

    // The list of suggestions is only known here. The extension comes first.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    run(cx, "complete");
    wait_for!(|app: &Workbench, _: &App| listed(app));
    key(cx, "down");
    wait_for!(|app: &Workbench, _: &App| count(app, "down") == 1);
    view.read_with(cx, |app, _| assert!(listed(app)));
    draw(cx, "conditions-suggestions");
    key(cx, "escape");
    view.read_with(cx, |app, _| assert!(!listed(app)));
    key(cx, "down");

    // This shortcut only works in a quick pick.
    key(cx, "ctrl-alt-8");
    run(cx, "commands");
    key(cx, "ctrl-alt-8");
    wait_for!(|app: &Workbench, _: &App| count(app, "picker") == 1);
    key(cx, "escape");

    // Save has no keys any more. With two editors, they are the extension's.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.set_selection(app.active, Pos::default(), Pos::default(), cx);
            assert_eq!(app.palette_shortcut("save", "cmd-s", cx), "");
        })
        .unwrap();
    key(cx, "x");
    view.read_with(cx, |app, _| assert!(app.tabs[app.active].dirty()));
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| count(app, "save") == 1);
    view.read_with(cx, |app, _| {
        assert_eq!(count(app, "down") + count(app, "picker"), 2);
        assert!(app.tabs[app.active].dirty());
    });
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());

    // The user's own shortcuts ask the extension host.
    let file = settings::profile().unwrap().join("keybindings.json");
    fs::write(
        &file,
        r#"[
        {"key":"ctrl+alt+7","command":"conditions.user","when":"config.conditions.on && conditions.mode =~ /^ins/"},
        {"key":"ctrl+alt+9","command":"conditions.say","when":"groupEditorsCount in resourceFilename || groupEditorsCount >= 2"}
    ]"#,
    )
    .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.contributions.answered() == 2);
    draw(cx, "");
    key(cx, "ctrl-alt-7");
    key(cx, "ctrl-alt-9");
    wait_for!(|app: &Workbench, _: &App| count(app, "say") == 1);
    view.read_with(cx, |app, _| {
        assert_eq!(count(app, "user"), 0);
        app.execute("conditions.mode");
    });
    for _ in 0..50 {
        key(cx, "ctrl-alt-7");
        if view.read_with(cx, |app, _| count(app, "user") > 0) {
            break;
        }
        let wait = Duration::from_millis(40);
        cx.background_executor().timer(wait).await;
    }
    view.read_with(cx, |app, _| assert!(count(app, "user") > 0));

    // Alt shows the second command of a button. Shift runs it, too.
    let icon = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| match &buttons(app, cx)[0].art {
            menus::TitleArt::Glyph(svg) => svg.clone(),
            menus::TitleArt::Images(_) => panic!("Expected a glyph"),
        })
    };
    let plain = icon(cx);
    view.read_with(cx, |app, cx| {
        let tooltip = &buttons(app, cx)[0].tooltip;
        assert!(
            tooltip.starts_with("Say (") && tooltip.ends_with("] Say More"),
            "{tooltip}"
        );
    });
    draw(cx, "conditions-button");
    held(cx, Modifiers::alt());
    assert_ne!(icon(cx), plain);
    draw(cx, "conditions-alt");
    click(cx, 1084., 52., Modifiers::alt());
    wait_for!(|app: &Workbench, _: &App| count(app, "more") == 1);
    held(cx, Modifiers::none());
    assert_eq!(icon(cx), plain);
    click(cx, 1084., 52., Modifiers::shift());
    wait_for!(|app: &Workbench, _: &App| count(app, "more") == 2);
    click(cx, 1084., 52., Modifiers::none());
    wait_for!(|app: &Workbench, _: &App| count(app, "say") == 2);

    // Every frame looks at the conditions.
    let time = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let start = std::time::Instant::now();
            (0..100).for_each(|_| app.sync_conditions(w, cx));
            start.elapsed() / 100
        })
        .unwrap();
    assert!(time < Duration::from_millis(100), "{time:?}");
    println!("Conditions of a frame take {time:?}.");

    // The menu follows the number of editors.
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 1 && !pair(app));
    println!(
        "Verified conditions that need the window or the extension host in shortcuts and menus, shortcuts that an extension takes away, and buttons with a second command."
    );
}
