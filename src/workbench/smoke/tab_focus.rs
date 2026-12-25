//! Tab that leaves an editor, a cell, a separate window and a terminal, and
//! Tab that reaches the shell.
use super::{pairs_probe::*, *};
use crate::workbench::parts::Part;
use gpui::AsyncApp;

const KEY: &str = "editor.tabFocusMode";

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = pairs_probe::launch(root);
    let base = root.with_file_name("pairs");
    fs::write(base.join("notes.md"), "one\n").unwrap();
    let extension = root.with_file_name("tab-focus-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"tabs","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"commands":[{"command":"tabs.expand","title":"Expand"}],"keybindings":[
            {"key":"tab","command":"tabs.expand","when":"editorTextFocus && resourceExtname == .md"}
        ]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window, EventEmitter } = require('vscode');
exports.activate = context => {
  const typed = new EventEmitter();
  context.subscriptions.push(typed,
    commands.registerCommand('tabs.expand', () => window.showInformationMessage('expanded')),
    commands.registerCommand('tabs.shell', () => window.createTerminal({ name: 'Shell', pty: {
      onDidWrite: typed.event, open() {}, close() {},
      handleInput: text => window.showInformationMessage('typed ' + JSON.stringify(text)),
    } }).show()));
};
",
    )
    .unwrap();
    launch.extensions.push(extension);
    launch
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("pairs");
    let mode = if cfg!(target_os = "macos") {
        "ctrl-shift-m"
    } else {
        "ctrl-m"
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let on = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.tab_focus.on);
    let part = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.focused_part(w, cx))
            .unwrap()
    };
    let toast = |cx: &mut AsyncApp| {
        view.update(cx, |app, _| app.toast.take())
            .map(|(_, text)| text)
    };
    let has_focus = |cx: &mut AsyncApp, target: &Entity<EditorState>| {
        view.downgrade()
            .update_in(cx, |_, w, cx| target.focus_handle(cx).is_focused(w))
            .unwrap()
    };
    let place = |cx: &mut AsyncApp, target: &Entity<EditorState>, marked: &str| {
        let (text, ranges) = parse(marked);
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.focus(&target.focus_handle(cx), cx);
                target.update(cx, |state, cx| {
                    state.replace_all(text, w, cx);
                    state.set_selections(ranges, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let text = |cx: &mut AsyncApp, target: &Entity<EditorState>| {
        target.read_with(cx, |state, _| shown(state))
    };
    let open = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(path, None, w, cx))
            .unwrap();
        draw(cx, "");
    };

    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded("fixture.tabs") && app.is_loaded("fixture.pairs")
    });
    draw(cx, "");
    let target = view.read_with(cx, |app, _| editor(app).clone());
    place(cx, &target, "|abc");
    press(cx, "tab");
    assert_eq!(text(cx, &target), "    |abc");
    press(cx, "shift-tab");
    assert_eq!(text(cx, &target), "|abc");

    // Every part has a stop, and nothing changes the text on the way.
    press(cx, mode);
    assert!(on(cx));
    draw(cx, "tab-focus-mode");
    let ids = view.read_with(cx, |app, _| app.parts.status.ids());
    assert!(ids.iter().any(|id| id == "tab-focus-mode"), "{ids:?}");
    let mut seen = vec![];
    let item = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.parts.activity.at.clone());
    assert_eq!(item(cx), None);
    for _ in 0..60 {
        press(cx, "tab");
        if has_focus(cx, &target) {
            break;
        }
        seen.push(part(cx).unwrap());
    }
    assert!(has_focus(cx, &target), "{seen:?}");
    seen.dedup();
    let stops = [Part::Status, Part::Activity, Part::Primary];
    let first = seen.iter().position(|part| *part == Part::Status);
    let first = first.unwrap_or_else(|| panic!("{seen:?}"));
    // The buttons in the title bar come between. They belong to no part.
    let after = seen[first..].iter().filter(|part| **part != Part::Editor);
    assert!(after.take(3).eq(&stops), "{seen:?}");
    assert_eq!(item(cx).as_deref(), Some("view-Explorer"));
    press(cx, "shift-tab");
    assert!(!has_focus(cx, &target));
    press(cx, "tab");
    assert!(has_focus(cx, &target));
    assert_eq!(text(cx, &target), "|abc");

    // The mode comes before the key of an extension.
    open(cx, &base.join("notes.md"));
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("notes.md")));
    wait_for!(|app: &Workbench, cx: &App| app
        .palette_entries(cx)
        .any(|(command, _)| command.id == "tabs.expand"));
    let notes = view.read_with(cx, |app, _| editor(app).clone());
    place(cx, &notes, "|one");
    press(cx, "tab");
    assert!(!has_focus(cx, &notes));
    assert_eq!(toast(cx), None);
    place(cx, &notes, "|one");
    press(cx, mode);
    assert!(!on(cx));
    press(cx, "tab");
    wait_for!(|app: &Workbench, _: &App| {
        app.toast
            .as_ref()
            .is_some_and(|(_, text)| text == "expanded")
    });
    assert!(has_focus(cx, &notes));
    assert_eq!(text(cx, &notes), "|one");
    toast(cx);

    // Text that cannot change does not need the mode.
    open(cx, &base.join("main.js"));
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("main.js")));
    place(cx, &target, "|abc");
    run(
        cx,
        "workbench.action.files.setActiveEditorReadonlyInSession",
    );
    wait_for!(|app: &Workbench, cx: &App| !editor(app).read(cx).is_editable());
    assert!(has_focus(cx, &target));
    press(cx, "tab");
    assert!(!has_focus(cx, &target));
    press(cx, "shift-tab");
    assert!(has_focus(cx, &target));
    assert_eq!(text(cx, &target), "|abc");
    run(
        cx,
        "workbench.action.files.resetActiveEditorReadonlyInSession",
    );

    // A new value of the setting wins, other settings do not matter.
    set(cx, KEY, json!(true));
    assert!(on(cx));
    run(cx, tab_focus::TOGGLE);
    set(cx, "editor.tabSize", json!(2));
    assert!(!on(cx));
    set(cx, KEY, json!(false));
    assert!(!on(cx));
    run(cx, tab_focus::TOGGLE);
    run(cx, "workbench.action.focusStatusBar");
    for _ in 0..30 {
        press(cx, "right");
        let chosen = view.read_with(cx, |app, _| app.parts.status.at.clone());
        if chosen.is_some_and(|id| id == "tab-focus-mode") {
            break;
        }
    }
    press(cx, "enter");
    assert!(!on(cx));

    // The shell gets Tab, or it leaves the terminal in this mode.
    view.read_with(cx, |app, _| app.execute("tabs.shell"));
    wait_for!(|app: &Workbench, _: &App| app.active_terminal().is_some());
    draw(cx, "");
    let shell = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    let in_shell = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |_, w, cx| shell.focus_handle(cx).is_focused(w))
            .unwrap()
    };
    view.downgrade()
        .update_in(cx, |_, w, cx| w.focus(&shell.focus_handle(cx), cx))
        .unwrap();
    draw(cx, "");
    for (name, sent) in [
        ("tab", r#"typed "\t""#),
        ("shift-tab", r#"typed "\u001b[Z""#),
    ] {
        press(cx, name);
        wait_for!(|app: &Workbench, _: &App| {
            app.toast.as_ref().is_some_and(|(_, text)| text == sent)
        });
        assert!(in_shell(cx), "{name}");
        toast(cx);
    }
    press(cx, mode);
    assert!(on(cx));
    press(cx, "tab");
    assert!(!in_shell(cx));
    press(cx, "shift-tab");
    assert!(in_shell(cx));
    press(cx, "shift-tab");
    assert!(!in_shell(cx));
    assert_eq!(toast(cx), None);
    run(cx, "workbench.action.closePanel");

    // A separate window and a cell follow the same mode.
    open(cx, &base.join("main.rs"));
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("main.rs")));
    let target = view.read_with(cx, |app, _| editor(app).clone());
    place(cx, &target, "|abc");
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    for (name, after) in [("tab", "|abc"), (mode, "|abc"), ("tab", "  |abc")] {
        window
            .update(cx, |_, w, cx| {
                w.focus(&input.focus_handle(cx), cx);
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(keystroke(name, cx), cx);
            })
            .unwrap();
        let text = input.read_with(cx, |state, _| shown(state));
        assert_eq!(text, after, "{name}");
    }
    assert!(!on(cx));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(auxiliary::RESTORE), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_none());
    draw(cx, "");
    let cell = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Notebook(book)) => book.code().next().map(|(editor, _)| editor.clone()),
        _ => None,
    };
    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| cell(app).is_some());
    draw(cx, "");
    let cell = view.read_with(cx, |app, _| cell(app).unwrap());
    place(cx, &cell, "|ab");
    press(cx, "tab");
    assert_eq!(text(cx, &cell), "  |ab");
    run(cx, tab_focus::TOGGLE);
    press(cx, "tab");
    assert_eq!(text(cx, &cell), "  |ab");
    assert!(!has_focus(cx, &cell));
    run(cx, tab_focus::TOGGLE);
    println!(
        "Verified Tab that moves the focus out of editors, cells, separate windows and terminals, its setting, and Tab in a shell."
    );
}
