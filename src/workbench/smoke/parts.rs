//! The keyboard goes from one part of the window to another, and through the
//! items of the activity bar and the status bar.
use super::*;
use crate::workbench::parts::Part;
use gpui::{AsyncApp, KeyContext, Keystroke};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("parts");
    fs::create_dir(&base).unwrap();
    fs::write(base.join("main.txt"), "one\ntwo\nthree\n").unwrap();
    let extension = root.with_file_name("parts-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"parts","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "viewsContainers":{"activitybar":[{"id":"birds","title":"Birds","icon":"bird.svg"}]},
          "views":{"birds":[{"id":"parts.birds","name":"Birds"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window, StatusBarAlignment, TreeItem } = require('vscode');
exports.activate = context => {
  const left = window.createStatusBarItem('parts.left', StatusBarAlignment.Left, 1);
  left.text = 'Left';
  left.command = 'parts.click';
  left.show();
  const right = window.createStatusBarItem('parts.right', StatusBarAlignment.Right, 100.35);
  right.text = 'Right';
  right.show();
  context.subscriptions.push(left, right,
    window.registerTreeDataProvider('parts.birds', {
      getChildren: item => item ? [] : ['robin', 'wren'],
      getTreeItem: name => new TreeItem(name),
    }),
    commands.registerCommand('parts.click', () => window.showInformationMessage('clicked')),
    commands.registerCommand('parts.focus', () => commands.executeCommand('workbench.action.focusStatusBar')));
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.txt").into()],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    use Part::*;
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
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let part = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.focused_part(w, cx))
            .unwrap()
    };
    let walk = |cx: &mut AsyncApp, name: &'static str, parts: &[Part]| {
        for expected in parts {
            press(cx, name);
            assert_eq!(part(cx), Some(*expected), "{name}");
        }
    };
    let editor_focused = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.binding_focus(w, cx) == 0)
            .unwrap()
    };
    let item = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let bar = &app.parts.status;
            (bar.at.clone().filter(|_| bar.selected())).map(|id| id.to_string())
        })
    };
    let view_id = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let bar = &app.parts.activity;
            (bar.at.clone().filter(|_| bar.selected())).map(|id| id.to_string())
        })
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.parts"));
    wait_for!(|app: &Workbench, _: &App| !app.status.is_empty());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.present_view("parts.birds", false, w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| matches!(app.sidebar, Sidebar::Views));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_side(Sidebar::Explorer, w, cx))
        .unwrap();
    draw(cx, "");
    run(cx, "workbench.action.focusSideBar");
    assert_eq!(part(cx), Some(Primary));
    run(cx, "workbench.action.navigateRight");
    assert!(editor_focused(cx));

    // Around the window, without the parts that are closed.
    walk(cx, "f6", &[Status, Activity, Primary, Editor]);
    assert!(editor_focused(cx));
    walk(cx, "shift-f6", &[Primary, Activity, Status, Editor]);
    run(cx, "problems");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.set_secondary(true, w, cx))
        .unwrap();
    draw(cx, "");
    assert_eq!(part(cx), Some(Secondary));
    walk(
        cx,
        "f6",
        &[Status, Activity, Primary, Editor, Panel, Secondary],
    );
    // A panel view without anything to type in takes the keyboard as well.
    view.update(cx, |app, cx| {
        app.bottom = Bottom::Tasks;
        cx.notify();
    });
    walk(cx, "shift-f6", &[Panel, Editor]);
    run(cx, "workbench.action.closeAuxiliaryBar");
    run(cx, "workbench.action.closePanel");
    run(cx, "workbench.action.closePanel");
    view.read_with(cx, |app, _| {
        assert!(!app.secondary.visible && !app.bottom_visible);
    });
    assert!(editor_focused(cx));

    // The status bar from left to right, starting over at either end.
    run(cx, "workbench.action.focusStatusBar");
    draw(cx, "parts-status-bar");
    assert_eq!(item(cx), None);
    let ids = view.read_with(cx, |app, _| app.parts.status.ids());
    let ids: Vec<_> = ids.iter().map(|id| id.as_ref()).collect();
    let place = |name: &str| {
        let found = ids.iter().position(|id| id.contains(name));
        found.unwrap_or_else(|| panic!("{name} in {ids:?}"))
    };
    assert_eq!(
        (place("quick-access"), place("notifications")),
        (0, ids.len() - 1)
    );
    let order = [
        "problem-count",
        "parts.left",
        "cursor",
        "editor-indentation",
        "parts.right",
        "editor-encoding",
        "editor-eol",
        "language-mode",
    ]
    .map(place);
    assert!(order.is_sorted(), "{ids:?}");
    press(cx, "left");
    assert_eq!(item(cx).as_deref(), Some("notifications"));
    press(cx, "right");
    assert_eq!(item(cx).as_deref(), Some("quick-access"));
    for name in ["down", "up", "end", "home"] {
        press(cx, name);
    }
    assert_eq!(item(cx).as_deref(), Some("quick-access"));
    let select = |cx: &mut AsyncApp, id: &str| {
        for _ in 0..ids.len() {
            if item(cx).is_some_and(|at| at.contains(id)) {
                return;
            }
            press(cx, "right");
        }
        panic!("{id}");
    };
    select(cx, "parts.left");
    draw(cx, "parts-status-item");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.toast
            .as_ref()
            .is_some_and(|(_, text)| text == "clicked")
    });
    // Escape closes the message first.
    press(cx, "escape");
    assert!(view.read_with(cx, |app, _| app.toast.is_none()));
    assert!(item(cx).is_some_and(|id| id.contains("parts.left")));

    // A list gives the keyboard back when it closes without a choice.
    select(cx, "cursor");
    press(cx, "space");
    view.read_with(cx, |app, _| {
        assert!(matches!(app.picker, Some(Picker::Line)));
    });
    press(cx, "escape");
    assert_eq!(part(cx), Some(Status));
    assert_eq!(item(cx).as_deref(), Some("cursor"));
    press(cx, "escape");
    assert_eq!((part(cx), item(cx)), (Some(Status), None));
    press(cx, "escape");
    assert!(editor_focused(cx));

    // Commands in the palette start from the part that had the keyboard.
    let choose = |cx: &mut AsyncApp, id: &'static str| {
        run(cx, "commands");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let command = COMMANDS.iter().position(|entry| entry.0 == id);
                let mut rows = app.choices.iter();
                let row = rows.position(|row| Some(row.index) == command);
                app.choose(row.unwrap(), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    run(cx, "workbench.action.focusSideBar");
    choose(cx, "workbench.action.focusPreviousPart");
    assert_eq!(part(cx), Some(Activity));
    choose(cx, "workbench.action.focusNextPart");
    assert_eq!(part(cx), Some(Primary));

    // The activity bar remembers its item. Enter shows a view or hides it.
    run(cx, "workbench.action.focusActivityBar");
    assert_eq!(view_id(cx).as_deref(), Some("view-Explorer"));
    press(cx, "up");
    assert_eq!(view_id(cx).as_deref(), Some("view-Explorer"));
    press(cx, "down");
    assert_eq!(view_id(cx).as_deref(), Some("view-Search"));
    draw(cx, "parts-activity-item");
    press(cx, "enter");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.sidebar == Sidebar::Search);
            assert!(app.search.query.focus_handle(cx).is_focused(w));
        })
        .unwrap();
    walk(cx, "shift-f6", &[Activity]);
    assert_eq!(view_id(cx).as_deref(), Some("view-Search"));
    press(cx, "enter");
    assert!(view.read_with(cx, |app, _| !app.sidebar_visible));
    run(cx, "workbench.action.focusActivityBar");
    press(cx, "end");
    assert_eq!(view_id(cx).as_deref(), Some(accounts::MANAGE));
    press(cx, "down");
    press(cx, "up");
    assert_eq!(view_id(cx).as_deref(), Some(accounts::ACCOUNTS));
    press(cx, "up");
    let last = view_id(cx).unwrap();
    assert!(last.ends_with(".birds"), "{last}");
    press(cx, "space");
    view.read_with(cx, |app, _| {
        assert!(app.sidebar_visible && matches!(app.sidebar, Sidebar::Views));
    });
    assert_eq!(part(cx), Some(Primary));
    run(cx, "workbench.action.focusActivityBar");
    press(cx, "escape");
    assert!(editor_focused(cx));

    // Ctrl+0 opens the side bar if it is closed.
    run(cx, "workbench.action.closeSidebar");
    run(cx, "workbench.action.closeSidebar");
    assert!(view.read_with(cx, |app, _| !app.sidebar_visible));
    press(cx, "cmd-0");
    assert!(view.read_with(cx, |app, _| app.sidebar_visible));
    assert_eq!(part(cx), Some(Primary));

    // Views one by one, starting over at the end.
    let side = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.sidebar);
    run(cx, "workbench.action.nextSideBarView");
    assert_eq!(side(cx), Sidebar::Explorer);
    run(cx, "workbench.action.nextSideBarView");
    assert_eq!(side(cx), Sidebar::Search);
    run(cx, "workbench.action.previousSideBarView");
    run(cx, "workbench.action.previousSideBarView");
    assert!(matches!(side(cx), Sidebar::Views));
    run(cx, "problems");
    run(cx, "workbench.action.nextPanelView");
    assert!(view.read_with(cx, |app, _| app.bottom == Bottom::Output));
    assert_eq!(part(cx), Some(Panel));
    run(cx, "workbench.action.previousPanelView");
    run(cx, "workbench.action.previousPanelView");
    assert!(view.read_with(cx, |app, _| app.bottom == Bottom::Tasks));
    assert_eq!(part(cx), Some(Panel));

    // By direction, through every group of editors.
    run(cx, "workbench.action.navigateUp");
    assert!(editor_focused(cx));
    run(cx, "workbench.action.splitEditorRight");
    let group = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.groups.focused());
    assert_eq!(group(cx), 1);
    run(cx, "workbench.action.navigateLeft");
    assert_eq!((part(cx), group(cx)), (Some(Editor), 0));
    run(cx, "workbench.action.navigateLeft");
    assert_eq!(part(cx), Some(Primary));
    run(cx, "workbench.action.navigateRight");
    assert_eq!((part(cx), group(cx)), (Some(Editor), 0));
    run(cx, "workbench.action.navigateRight");
    assert_eq!((part(cx), group(cx)), (Some(Editor), 1));
    run(cx, "workbench.action.navigateLeft");
    run(cx, "workbench.action.navigateLeft");
    view.update(cx, |app, _| app.groups.focus_empty(0));
    run(cx, "workbench.action.navigateRight");
    assert_eq!(part(cx), Some(Editor));
    run(cx, "workbench.action.navigateDown");
    assert_eq!(part(cx), Some(Panel));
    run(cx, "workbench.action.navigateLeft");
    assert_eq!(part(cx), Some(Primary));
    run(cx, "workbench.action.navigateLeft");
    assert_eq!(part(cx), Some(Primary));

    // Extensions and the user's own keys.
    view.read_with(cx, |app, _| app.execute("parts.focus"));
    for _ in 0..100 {
        if part(cx) == Some(Status) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    assert_eq!(part(cx), Some(Status));
    let file = settings::profile().unwrap().join("keybindings.json");
    fs::write(
        &file,
        r#"[
        {"key":"n","command":"workbench.statusBar.focusNext","when":"statusBarFocused"},
        {"key":"right","command":"-workbench.statusBar.focusNext"},
        {"key":"ctrl+alt+9","command":"workbench.action.focusPanel"},
        {"key":"n","command":"workbench.action.focusStatusBar","when":"sideBarFocus && !auxiliaryBarFocus"}
    ]"#,
    )
    .unwrap();
    wait_for!(|app: &Workbench, cx: &App| {
        !(app.palette_shortcut("workbench.action.focusPanel", "", cx)).is_empty()
    });
    press(cx, "home");
    press(cx, "right");
    assert_eq!(item(cx).as_deref(), Some("quick-access"));
    press(cx, "n");
    assert_ne!(item(cx).as_deref(), Some("quick-access"));
    walk(cx, "f6", &[Activity, Primary]);
    press(cx, "n");
    assert_eq!(part(cx), Some(Status));

    // F6 pauses a program that runs, and only that.
    let bound = |cx: &mut AsyncApp, context: &str| {
        cx.update(|cx| {
            let keys = [Keystroke::parse("f6").unwrap()];
            let context = [KeyContext::parse(context).unwrap()];
            let keymap = cx.key_bindings();
            let (found, _) = keymap.borrow().bindings_for_input(&keys, &context);
            let action = found.first().unwrap().action().as_any();
            action.downcast_ref::<Cmd>().unwrap().0
        })
    };
    let next = "workbench.action.focusNextPart";
    assert_eq!(bound(cx, "Workbench"), next);
    assert_eq!(bound(cx, "Workbench Debugging"), next);
    assert_eq!(bound(cx, "Workbench Debugging Running"), "debug.pause");

    // A hidden bar does not take part.
    run(cx, "workbench.action.navigateUp");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    draw(cx, "");
    run(cx, zen::TOGGLE);
    let hidden = view.read_with(cx, |app, _| {
        app.status_height() == 0. && app.activity_width() == 0.
    });
    assert!(hidden);
    walk(cx, "f6", &[Editor]);
    run(cx, "workbench.action.focusStatusBar");
    assert_eq!(part(cx), Some(Editor));
    run(cx, zen::TOGGLE);
    fs::remove_file(file).unwrap();
    println!(
        "Verified the keyboard focus between the parts of the window, in the activity bar and the status bar, after lists close, by direction and with own keys."
    );
}
