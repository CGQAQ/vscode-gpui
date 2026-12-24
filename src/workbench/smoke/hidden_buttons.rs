//! Buttons of toolbars that a right click hides and brings back: in headers of
//! views, above the editors and in the title bar.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
use menu_key_probe::opened;
use toolbars::{ButtonAction, EDITOR, LAYOUT, VIEW};

const EXTENSION: &str = "const { commands, window, TreeItem } = require('vscode');
exports.activate = context => {
  const status = window.createStatusBarItem();
  status.show();
  const say = (name, text) => commands.registerCommand(name, () => { status.text = text; });
  context.subscriptions.push(status, say('yard.count', 'Counted'), say('yard.water', 'Watered'),
    window.registerTreeDataProvider('yard.trees', {
      getChildren: item => item ? [] : ['oak', 'elm'],
      getTreeItem: name => new TreeItem(name),
    }));
};
";

pub(super) fn launch(root: &Path) -> Launch {
    let folder = root.with_file_name("yard");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("notes.txt"), "one\ntwo\n").unwrap();
    let extension = root.with_file_name("yard-extension");
    fs::create_dir_all(&extension).unwrap();
    let package = json!({"name":"yard", "publisher":"fixture", "version":"1.0.0",
        "engines":{"vscode":"*"}, "main":"./extension.cjs", "activationEvents":["*"],
        "contributes":{
            "commands":[
                {"command":"yard.count", "title":"Count Lines", "icon":"$(list-ordered)"},
                {"command":"yard.water", "title":"Water", "icon":"$(beaker)"}],
            "views":{"explorer":[{"id":"yard.trees", "name":"Trees"}]},
            "menus":{
                "editor/title":[{"command":"yard.count", "group":"navigation"}],
                "view/title":[{"command":"yard.water", "group":"navigation", "when":"view == yard.trees"}]}}});
    fs::write(extension.join("package.json"), package.to_string()).unwrap();
    fs::write(extension.join("extension.cjs"), EXTENSION).unwrap();
    Launch {
        project: workspace::Project::open(vec![folder.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![folder.join("notes.txt").into()],
        extensions: vec![extension],
    }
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
    let press = |cx: &mut AsyncApp, menu: &'static str, name: &str, button: MouseButton| {
        draw(cx, "");
        let bounds = view.read_with(cx, |app, _| app.parts.links.button_at(menu, name));
        let position = bounds
            .unwrap_or_else(|| panic!("{menu} shows {name}"))
            .center();
        let down = MouseDownEvent {
            position,
            button,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            position,
            button,
            click_count: 1,
            ..Default::default()
        };
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(PlatformInput::MouseDown(down), cx);
                w.dispatch_event(PlatformInput::MouseUp(up), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    // The lines of the one menu that a right click opens.
    let menu = |cx: &mut AsyncApp, menu: &'static str, name: &str| {
        press(cx, menu, name, MouseButton::Right);
        let [(lines, _)] = &opened()[..] else {
            panic!("a right click on {name} opens one menu");
        };
        lines.clone()
    };
    let choose = |cx: &mut AsyncApp, action: ButtonAction| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.button_action(&action, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let toggle = |menu: &'static str, name: &str| ButtonAction::Toggle {
        menu,
        name: name.to_owned(),
    };
    let shown = |app: &Workbench, menu: &'static str, name: &str| {
        app.parts.links.button_at(menu, name).is_some()
    };
    let file = settings::profile().unwrap().join("hidden-buttons.json");
    let stored = || fs::read_to_string(&file).unwrap();

    // The header of Explorer.
    let new = "explorer.newFile";
    wait_for!(|app: &Workbench, cx: &App| app.editor_title_actions(700., 0, cx).len() == 1);
    view.read_with(cx, |app, _| app.execute("yard.trees.focus"));
    wait_for!(|app: &Workbench, _: &App| app.visible_tree("yard.trees").is_some());
    draw(cx, "hidden-buttons-before");
    assert_eq!(
        menu(cx, VIEW, new),
        "Configure Keybinding|Hide 'New File…'|-|+New File…|+New Folder…|+Refresh Explorer|+Collapse Folders in Explorer"
    );
    choose(cx, toggle(VIEW, new));
    view.read_with(cx, |app, _| {
        assert!(!shown(app, VIEW, new) && shown(app, VIEW, "explorer.newFolder"));
    });
    assert_eq!(stored(), r#"{"ViewTitle":["explorer.newFile"]}"#);
    assert_eq!(
        menu(cx, VIEW, "explorer.newFolder"),
        "Configure Keybinding|Hide 'New Folder…'|-|·New File…|+New Folder…|+Refresh Explorer|+Collapse Folders in Explorer|-|Reset Menu"
    );

    // The buttons of a view that an extension has.
    let refresh = "workbench.actions.treeView.yard.trees.refresh";
    assert_eq!(
        menu(cx, VIEW, "yard.water"),
        "Configure Keybinding|Hide 'Water'|-|+Water|+Refresh"
    );
    choose(cx, toggle(VIEW, "yard.water"));
    choose(cx, toggle(VIEW, refresh));
    view.read_with(cx, |app, _| {
        assert!(!shown(app, VIEW, "yard.water") && !shown(app, VIEW, refresh));
    });

    // Above the editors.
    let count = "yard.count";
    let split = "workbench.action.splitEditor";
    let lines = menu(cx, EDITOR, count);
    assert!(
        lines.starts_with("Configure Keybinding|Hide 'Count Lines'|-|+Count Lines|+"),
        "{lines}"
    );
    choose(cx, toggle(EDITOR, count));
    choose(cx, toggle(EDITOR, split));
    view.read_with(cx, |app, cx| {
        assert!(app.editor_title_actions(700., 0, cx).is_empty());
        assert!(!shown(app, EDITOR, count) && !shown(app, EDITOR, split));
    });

    // The title bar. What is hidden there gets a button of its own.
    let panel = "workbench.action.togglePanel";
    let lines = menu(cx, LAYOUT, panel);
    assert!(lines.contains("|Hide 'Toggle Panel'|-|"), "{lines}");
    choose(cx, toggle(LAYOUT, panel));
    view.read_with(cx, |app, _| assert!(!shown(app, LAYOUT, panel)));
    draw(cx, "hidden-buttons");

    // The keyboard gets the same menu. Tab goes to the first button, and the
    // arrow keys to the next one that shows.
    let first = "header-move-view-0";
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_side(Sidebar::Explorer, w, cx);
            w.focus(&app.focus.clone(), cx);
        })
        .unwrap();
    for _ in 0..40 {
        key(cx, "tab");
        draw(cx, "");
        if view.read_with(cx, |app, _| app.reached(&first.into())) {
            break;
        }
    }
    key(cx, "right");
    draw(cx, "");
    let folder = "header-explorer.folder";
    assert!(view.read_with(cx, |app, _| app.reached(&folder.into())));
    opened();
    key(cx, "shift-f10");
    let menus = opened();
    let lines = menus.first().map(|menu| menu.0.as_str());
    assert!(
        lines.is_some_and(|lines| lines.contains("Hide 'New Folder…'")),
        "{menus:?}"
    );

    // One menu comes back alone, then all of them.
    choose(cx, ButtonAction::Reset(VIEW));
    // A section shows its buttons while it has the keyboard.
    view.read_with(cx, |app, _| app.execute("yard.trees.focus"));
    for _ in 0..100 {
        draw(cx, "");
        if view.read_with(cx, |app, _| shown(app, VIEW, "yard.water")) {
            break;
        }
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
    }
    view.read_with(cx, |app, _| {
        assert!(shown(app, VIEW, new) && shown(app, VIEW, "yard.water"));
        assert!(!shown(app, EDITOR, count) && !shown(app, LAYOUT, panel));
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(toolbars::RESET), w, cx))
        .unwrap();
    draw(cx, "hidden-buttons-reset");
    view.read_with(cx, |app, _| {
        assert!(shown(app, EDITOR, count) && shown(app, EDITOR, split));
        assert!(shown(app, LAYOUT, panel));
    });
    assert_eq!(stored(), "{}");

    // The page of shortcuts, with the command.
    choose(cx, ButtonAction::Keys(new.into()));
    draw(cx, "hidden-buttons-keys");
    view.read_with(cx, |app, cx| {
        let page = app.active_shortcuts().unwrap();
        assert_eq!(page.query.read(cx).value(), format!("@command:{new}"));
    });
    println!(
        "Verified buttons of views, editors and the title bar that a right click hides, their menus with the keyboard, the file of the profile, and their return."
    );
}
