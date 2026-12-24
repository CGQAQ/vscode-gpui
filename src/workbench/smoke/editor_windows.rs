//! Editors in windows of their own: groups, copies, empty windows and compact
//! ones, and what a session restores. Another kind of editor for a file.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp};

pub(super) fn launch(root: &Path) -> Launch {
    let extension = root.with_file_name("cards-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"cards","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"customEditors":[{"viewType":"cards.view","displayName":"Card View",
        "selector":[{"filenamePattern":"*.card"}],"priority":"option"}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { window } = require('vscode');
exports.activate = context => context.subscriptions.push(
  window.registerCustomEditorProvider('cards.view', {
    resolveCustomTextEditor(document, panel) { panel.webview.html = '<p>Card</p>'; },
  }));
",
    )
    .unwrap();
    fs::create_dir(root.join("parts")).unwrap();
    for (name, text) in [
        ("one.rs", "fn one() {}\n"),
        ("two.txt", "two\n"),
        ("parts/three.md", "# Three\n"),
        ("four.card", "four\n"),
    ] {
        fs::write(root.join(name), text).unwrap();
    }
    let mut launch = Launch::from_args([root.as_os_str().to_owned()]).unwrap();
    launch.extensions = vec![extension];
    launch
}

pub(super) fn picture(cx: &mut AsyncApp, window: AnyWindowHandle, name: &str) {
    window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            if !name.is_empty() {
                let image = w.render_to_image().unwrap();
                image.save(format!("target/smoke/{name}.png")).unwrap();
            }
        })
        .unwrap();
}

/// Click in a separate window. Negative positions count from its right edge.
pub(super) fn press(cx: &mut AsyncApp, window: AnyWindowHandle, x: f32, y: f32) {
    press_with(cx, window, x, y, Default::default());
}

fn press_with(
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    x: f32,
    y: f32,
    modifiers: gpui::Modifiers,
) {
    use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, point};
    window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let x = if x < 0. {
                w.viewport_size().width + px(x)
            } else {
                px(x)
            };
            let position = point(x, px(y));
            let (button, click_count) = (MouseButton::Left, 1);
            w.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }),
                cx,
            );
            w.draw(cx).clear(cx);
            w.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position,
                    click_count,
                    modifiers,
                    ..Default::default()
                }),
                cx,
            );
            w.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position,
                    click_count,
                    modifiers,
                }),
                cx,
            );
        })
        .unwrap();
    picture(cx, window, "");
}

pub(super) fn strike(cx: &mut AsyncApp, window: AnyWindowHandle, key: &'static str) {
    picture(cx, window, "");
    window
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(keystroke(key, cx), cx);
        })
        .unwrap();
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
    let root = &workspace::canonicalize(root).unwrap();
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = root.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&path, None, w, cx);
                app.keep_preview(app.active, cx);
            })
            .unwrap();
        path
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // The names in a window, the one that shows, and compact mode.
    let windows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.detached.list(app));
    let names = |cx: &mut AsyncApp| -> Vec<String> {
        let windows = windows(cx).into_iter();
        windows.map(|window| window.names.join(" ")).collect()
    };
    let tabs = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.tabs.len());
    let count =
        |count: usize| move |app: &Workbench, _: &App| app.detached.list(app).len() == count;
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.cards"));

    // A file with two kinds of editors changes between them.
    open(cx, "four.card");
    run(cx, editor_types::TOGGLE);
    let custom = |app: &Workbench, _: &App| matches!(app.tabs[app.active], Tab::Custom(_));
    wait_for!(custom);
    run(cx, editor_types::TOGGLE);
    let text = |app: &Workbench, _: &App| matches!(app.tabs[app.active], Tab::Doc(_));
    wait_for!(text);
    run(cx, editor_types::TOGGLE);
    wait_for!(custom);
    run(cx, editor_types::AS_TEXT);
    wait_for!(text);

    // One command decides whether lists open previews.
    let previews = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.settings.get("workbench.editor.enablePreview", "") != false
        })
    };
    assert!(previews(cx));
    run(cx, crate::workbench::view::tab_strip::KEEP);
    assert!(!previews(cx));
    run(cx, crate::workbench::view::tab_strip::KEEP);
    assert!(previews(cx));

    // Alt and the button of a tab close the other ones.
    open(cx, "two.txt");
    draw(cx, "");
    let (main, x, y) = view
        .downgrade()
        .update_in(cx, |app, w, _| {
            let index = app
                .groups
                .indices(0)
                .iter()
                .position(|&ix| ix == app.active);
            let tab = app
                .groups
                .scroll(0)
                .bounds_for_item(index.unwrap())
                .unwrap();
            let (x, y) = (f32::from(tab.right()) - 15., f32::from(tab.center().y));
            (w.window_handle(), x, y)
        })
        .unwrap();
    assert!(tabs(cx) > 1);
    let alt = gpui::Modifiers {
        alt: true,
        ..Default::default()
    };
    press_with(cx, main, x, y, alt);
    view.read_with(cx, |app, _| {
        let paths: Vec<_> = app.tabs.iter().map(Tab::path).collect();
        assert_eq!(paths, [Some(root.join("two.txt").as_path())]);
    });

    // A group goes into one window. Settings stay.
    for ix in (0..tabs(cx)).rev() {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.close(ix, w, cx))
            .unwrap();
    }
    run(cx, "settings");
    for name in ["one.rs", "two.txt", "parts/three.md"] {
        open(cx, name);
    }
    run(cx, "group.previous");
    open(cx, "two.txt");
    run(cx, detached::MOVE_GROUP);
    wait_for!(count(1));
    draw(cx, "editor-windows-main");
    let group = windows(cx).remove(0);
    assert_eq!(group.names, ["one.rs", "two.txt", "three.md"]);
    assert_eq!(group.shown.as_deref(), Some("two.txt"));
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), 4);
        assert_eq!((0..4).filter(|&ix| app.detached_tab(ix)).count(), 3);
        let told = |line: &String| line.contains("1 editor stays here.");
        assert!(app.output.iter().any(told));
    });
    picture(cx, group.window, "editor-windows-group");

    // Tabs switch by click and by command. Text and Save reach the file.
    let shown = |cx: &mut AsyncApp, at: usize| windows(cx)[at].shown.clone().unwrap();
    press(cx, group.window, 30., 17.);
    assert_eq!(shown(cx, 0), "one.rs");
    strike(cx, group.window, "x");
    view.read_with(cx, |app, _| {
        let doc = app.tabs[app.index(&root.join("one.rs")).unwrap()].doc();
        assert!(doc.unwrap().text.contains('x') && doc.unwrap().dirty());
    });
    picture(cx, group.window, "editor-windows-dirty");
    strike(cx, group.window, "cmd-s");
    let disk = || fs::read_to_string(root.join("one.rs")).unwrap();
    wait_for!(|app: &Workbench, _: &App| disk().contains('x') && !app.changing_files());
    let dispatch = |cx: &mut AsyncApp, window: AnyWindowHandle, id: &'static str| {
        picture(cx, window, "");
        window
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    dispatch(cx, group.window, "previous");
    assert_eq!(shown(cx, 0), "three.md");

    // From there, an editor moves on into a window of its own.
    dispatch(cx, group.window, detached::MOVE);
    wait_for!(count(2));
    assert_eq!(names(cx), ["one.rs two.txt", "three.md"]);

    // A copy shows the same text. Typing in it changes the other ones.
    let one = open(cx, "one.rs");
    key(cx, "cmd-k");
    key(cx, "o");
    wait_for!(count(3));
    assert_eq!(names(cx)[2], "one.rs");
    let copy = windows(cx).remove(2);
    strike(cx, copy.window, "y");
    let texts = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let doc = app.tabs[app.index(&one).unwrap()].doc().unwrap();
            let there = app.detached.inputs_of(&doc.editor);
            let mut texts: Vec<_> = there.map(|input| input.read(cx).value()).collect();
            texts.push(doc.text.clone());
            texts
        })
    };
    let same = texts(cx);
    assert_eq!(same.len(), 3);
    assert!(
        same.iter()
            .all(|text| *text == same[0] && text.contains('y'))
    );
    assert!(!view.read_with(cx, |app, cx| app.detached_unsynced(app.active, cx)));

    // Compact mode hides the tabs. A second editor ends it.
    let compact = |cx: &mut AsyncApp, at: usize| windows(cx)[at].compact;
    let pin = if cfg!(windows) { 27. } else { 0. };
    press(cx, copy.window, -18. - pin, 17.);
    assert!(compact(cx, 2));
    picture(cx, copy.window, "editor-windows-compact");
    press(cx, copy.window, -27. - pin, 15.);
    assert!(!compact(cx, 2));
    dispatch(cx, group.window, detached::COMPACT);
    assert!(compact(cx, 0));
    dispatch(cx, group.window, "next");
    assert!(!compact(cx, 0));

    // A copy goes away without a trace. The tab stays where it is.
    strike(cx, copy.window, "cmd-w");
    wait_for!(count(2));
    assert_eq!(tabs(cx), 4);
    assert!(copy.window.update(cx, |_, _, _| ()).is_err());

    // The same happens when its file closes in the main window.
    open(cx, "notes.txt");
    run(cx, detached::COPY);
    wait_for!(count(3));
    assert_eq!(names(cx)[2], "notes.txt");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.close(app.active, w, cx))
        .unwrap();
    wait_for!(count(2));
    open(cx, "one.rs");

    // An empty window offers the files of the main one.
    run(cx, detached::EMPTY);
    wait_for!(count(3));
    let empty = windows(cx).remove(2);
    assert!(empty.names.is_empty());
    picture(cx, empty.window, "editor-windows-empty");
    press(cx, empty.window, 440., 35. + 36. + 25. + 13.);
    assert_eq!(names(cx)[2], "one.rs");
    press(cx, empty.window, -45. - pin, 17.);
    picture(cx, empty.window, "editor-windows-add");
    strike(cx, empty.window, "cmd-n");
    wait_for!(|app: &Workbench, _: &App| app.detached.list(app)[2].names.len() == 2);
    assert_eq!(tabs(cx), 5);
    strike(cx, empty.window, "z");
    picture(cx, empty.window, "editor-windows-new");
    let draft = view.read_with(cx, |app, _| {
        assert!(app.detached_tab(app.active) && app.tabs[app.active].path().is_none());
        app.tabs[app.active].doc().unwrap().text.clone()
    });
    assert_eq!(draft.as_ref(), "z");

    // A file from the disk opens there too, through the list in a window.
    view.update(cx, |app, cx| {
        app.write_preference(false, "files.simpleDialog.enable", json!(true), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    strike(cx, empty.window, "cmd-o");
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Path(_))));
    let card = root.join("four.card");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let name = card.to_string_lossy().into_owned();
            app.query
                .clone()
                .update(cx, |input, cx| input.set_value(name, w, cx));
        })
        .unwrap();
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.detached.list(app)[2].names.len() == 3);
    assert_eq!(shown(cx, 2), "four.card");

    // A new session has the same windows with the same editors.
    let project = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.prepare_detached_quit(w, cx));
            app.finish_session(false).unwrap();
            app.session.take();
            app.detached.release(cx);
            app.workspace.project.clone()
        })
        .unwrap();
    let launch = Launch {
        project,
        files: vec![],
        extensions: vec![],
        disable_extensions: true,
    };
    let options = gpui::WindowOptions {
        show: cfg!(windows),
        focus: false,
        ..Default::default()
    };
    let (second, again) = cx
        .update(|cx| {
            gpui_kit::open_window(options, cx, move |w, cx| {
                cx.new(|cx| Workbench::new(launch, w, cx))
            })
        })
        .await
        .unwrap();
    let view = &again;
    wait_until!(view, cx, count(3));
    let mut windows = view.read_with(cx, |app, _| app.detached.list(app));
    windows.sort_by_key(|window| window.names.len());
    assert_eq!(windows[0].names, ["three.md"]);
    assert_eq!(windows[1].names, ["one.rs", "two.txt"]);
    // The copy in this window is not part of the session.
    assert_eq!(windows[2].names.len(), 2);
    assert_eq!(windows[2].shown.as_deref(), Some("four.card"));
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let before = view.read_with(cx, |app, _| app.tabs.len());
    run(cx, detached::RESTORE);
    view.read_with(cx, |app, _| {
        assert!(!app.detached.busy());
        assert_eq!(app.tabs.len(), before);
        assert!((0..before).all(|ix| !app.detached_tab(ix)));
    });
    for window in windows {
        assert!(window.window.update(cx, |_, _, _| ()).is_err());
    }
    view.update(cx, |app, _| {
        app.finish_session(true).unwrap();
        app.session.take();
    });
    second.update(cx, |_, w, _| w.remove_window()).unwrap();

    println!(
        "Verified editor groups, copies and drafts in several windows, typing and saving there, compact and empty windows, and their return after a restart."
    );
}
