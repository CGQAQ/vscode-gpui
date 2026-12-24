//! Move a real private PTY and an extension pseudoterminal, using only a
//! disposable settings directory and synthetic fixture input.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use gpui::AsyncApp;
use std::fs;

pub(in crate::workbench) fn terminal(app: &Workbench, id: Id) -> Entity<Terminal> {
    app.terminals.panes[&id].terminal.clone()
}

pub(in crate::workbench) fn launch(root: &Path, file: &Path) -> Launch {
    let profile = root.with_file_name("terminal-editor-profile");
    fs::create_dir(&profile).unwrap();
    #[cfg(unix)]
    let shell = json!({"path":"/bin/cat"});
    #[cfg(windows)]
    let shell = json!({"path":std::env::var("ComSpec").unwrap(),"args":["/d","/q","/k","set /p fixture=ready"]});
    let settings = json!({
        (profiles::key("defaultProfile")):"Private fixture",
        (profiles::key("profiles")):{"Private fixture":shell}
    });
    let keys = json!([
        {"key":"ctrl+shift+f6","command":NEW},
        {"key":"ctrl+shift+f7","command":TO_PANEL,"when":"terminalEditorFocus"},
        {"key":"ctrl+shift+f8","command":TO_EDITOR,"when":"terminalFocus"},
        {"key":"ctrl+shift+f9","command":KILL,"when":"terminalEditorFocus"},
    ]);
    fs::write(profile.join("keybindings.json"), keys.to_string()).unwrap();
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch::from_args([
        root.to_owned().into_os_string(),
        file.to_owned().into_os_string(),
        "--extension".into(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("host/test/editor-terminal-fixture")
            .into_os_string(),
    ])
    .unwrap()
}

async fn wait(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    what: &str,
    ready: impl Fn(&Workbench, &App) -> bool,
) {
    for _ in 0..160 {
        if view.read_with(cx, &ready) {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    panic!("Expected {what}");
}

pub(in crate::workbench) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let editor = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let Some(Tab::Terminal(page)) = app.tabs.get(app.active) else {
                    panic!("expected active terminal editor")
                };
                let t = app.editor_terminal(page).unwrap();
                assert!(t.focus_handle(cx).is_focused(w));
                assert!(!app.terminals.layout.contains(page.id));
                assert_eq!(app.selected_terminal_id(), Some(page.id));
                (t.entity_id(), t.read(cx).pid(), page.tab_id())
            })
            .unwrap()
    };
    let panel = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.bottom_visible && app.bottom == Bottom::Terminal);
                assert!(!app.tabs.iter().any(|tab| matches!(tab, Tab::Terminal(_))));
                let t = app.active_terminal().unwrap();
                assert!(t.focus_handle(cx).is_focused(w));
                (t.entity_id(), t.read(cx).pid())
            })
            .unwrap()
    };
    key(cx, "ctrl-shift-f6");
    let (entity, pid, serial) = editor(cx);
    assert!(pid.is_some());
    key(cx, "x");
    wait(view, cx, "private PTY input", |app, cx| {
        app.terminals.panes.values().any(|p| {
            p.terminal.entity_id() == entity && p.terminal.read(cx).contents().contains('x')
        })
    })
    .await;
    draw(cx, "terminal-editor-private");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(!app.close_tabs(std::slice::from_ref(&serial), false, w, cx));
            let tab = &app.tabs[app.active];
            assert_eq!(tab.title(), if cfg!(windows) { "cmd" } else { "cat" });
            let context = app.tab_context(app.active, cx).unwrap();
            assert_eq!(context["title"], "Terminal");
            assert_eq!(context["kind"], "terminal");
        })
        .unwrap();
    key(cx, "ctrl-shift-f7");
    assert_eq!(panel(cx), (entity, pid));
    draw(cx, "terminal-editor-panel");
    key(cx, "ctrl-shift-f8");
    let (returned, still_running, second) = editor(cx);
    assert_eq!((returned, still_running), (entity, pid));
    assert_ne!(second, serial);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.tab_action(&tabs::TabAction::MoveTerminalToPanel(serial), w, cx);
            assert!(
                app.terminals
                    .panes
                    .values()
                    .any(|p| p.terminal.read(cx).contents().contains('x'))
            );
        })
        .unwrap();
    assert_eq!(editor(cx).2, second);
    key(cx, "ctrl-shift-f9");
    view.read_with(cx, |app, _| {
        assert!(app.terminals.panes.is_empty());
        assert!(app.active_path().is_some());
        app.execute("editorPty.open");
    });
    wait(view, cx, "extension PTY", |app, cx| {
        let Some(Tab::Terminal(page)) = app.tabs.get(app.active) else {
            return false;
        };
        app.editor_terminal(page)
            .is_some_and(|t| t.read(cx).contents().contains("Fixture ready"))
    })
    .await;
    let ext = editor(cx).0;
    key(cx, "m");
    wait(view, cx, "renamed PTY", |app, cx| {
        app.tabs
            .get(app.active)
            .is_some_and(|tab| tab.title() == "Moved PTY")
            && app
                .terminals
                .panes
                .values()
                .any(|p| p.terminal.read(cx).contents().contains("typed m"))
    })
    .await;
    draw(cx, "terminal-editor-extension");
    view.read_with(cx, |app, _| {
        app.execute("editorPty.hide");
        app.execute("editorPty.inspect");
    });
    wait(view, cx, "TabInputTerminal", |app, _| {
        app.output
            .iter()
            .any(|s| s.contains(r#"{"editor":true,"active":true,"closed":0}"#))
    })
    .await;
    key(cx, "ctrl-shift-f7");
    assert_eq!(panel(cx).0, ext);
    key(cx, "b");
    wait(view, cx, "continued PTY input", |app, cx| {
        app.active_terminal()
            .is_some_and(|t| t.read(cx).contents().contains("typed b"))
    })
    .await;
    key(cx, "ctrl-shift-f8");
    assert_eq!(editor(cx).0, ext);
    view.read_with(cx, |app, _| app.execute("editorPty.dispose"));
    wait(view, cx, "extension disposal", |app, _| {
        app.terminals.panes.is_empty() && app.active_path().is_some()
    })
    .await;
    view.read_with(cx, |app, _| app.execute("editorPty.inspect"));
    wait(view, cx, "single shutdown", |app, _| {
        app.output
            .iter()
            .any(|s| s.contains(r#"{"editor":false,"active":false,"closed":1}"#))
    })
    .await;
    println!(
        "Verified keyboard terminal creation, movement, focus, stable PTY, Code OSS terminal input, host title and disposal."
    );
}
