//! Editors in windows of their own: groups, copies, empty windows and compact
//! ones, and what a session restores. Another kind of editor for a file.
use super::*;
use crate::workbench::{auxiliary::Snapshot, groups};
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

/// Click in a separate window, counted from below its title bar. Negative
/// positions count from its right edge.
pub(super) fn press(cx: &mut AsyncApp, window: AnyWindowHandle, x: f32, y: f32) {
    let y = y + frame::bar::HEIGHT;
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
    // The click may have closed it.
    let _ = window.update(cx, |_, w, cx| w.draw(cx).clear(cx));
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
    // The names in the groups of each window.
    let windows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.auxiliary_windows());
    let names = |cx: &mut AsyncApp| -> Vec<Vec<String>> {
        let windows = windows(cx).into_iter();
        let words = |window: Snapshot| window.groups.iter().map(|names| names.join(" ")).collect();
        windows.map(words).collect()
    };
    let tabs = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.tabs.len());
    let count = |count: usize| {
        move |app: &Workbench, _: &App| {
            let windows = app.auxiliary_windows();
            windows.len() == count && windows.iter().all(|found| found.window.is_some())
        }
    };
    let active = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.tab_name(app.active));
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

    // Do something in another window, or in the main one.
    let dispatch = |cx: &mut AsyncApp, window: AnyWindowHandle, id: &'static str| {
        picture(cx, window, "");
        window
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    let go_home = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.turn_home(w, cx))
            .unwrap();
    };
    let has = |app: &Workbench, name: &str, part: &str| {
        let doc = app.tabs[app.index(&root.join(name)).unwrap()].doc();
        doc.unwrap().text.contains(part)
    };
    let dirty =
        |app: &Workbench, name: &str| app.tabs[app.index(&root.join(name)).unwrap()].dirty();

    // A group goes into one window, also with the editor of an extension.
    for ix in (0..tabs(cx)).rev() {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.close(ix, w, cx))
            .unwrap();
    }
    open(cx, "four.card");
    run(cx, editor_types::TOGGLE);
    wait_for!(custom);
    for name in ["one.rs", "two.txt", "parts/three.md"] {
        open(cx, name);
    }
    run(cx, "previous");
    assert_eq!(active(cx), "two.txt");
    run(cx, auxiliary::MOVE_GROUP);
    wait_for!(count(1));
    assert_eq!(names(cx), [["four.card one.rs two.txt three.md"]]);
    assert_eq!(active(cx), "two.txt");
    view.read_with(cx, |app, _| {
        assert!(app.groups.indices(app.groups.home()).is_empty());
    });
    let card = view.read_with(cx, |app, _| app.index(&root.join("four.card")).unwrap());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.close(card, w, cx))
        .unwrap();
    go_home(cx);
    open(cx, "four.card");
    draw(cx, "editor-windows-main");
    let group = windows(cx).remove(0).window.unwrap();
    picture(cx, group, "editor-windows-group");

    // Tabs switch by click and by command. Text and Save reach the file.
    press(cx, group, 30., 17.);
    assert_eq!(active(cx), "one.rs");
    strike(cx, group, "x");
    view.read_with(cx, |app, _| {
        assert!(has(app, "one.rs", "x") && dirty(app, "one.rs"));
    });
    picture(cx, group, "editor-windows-dirty");
    strike(cx, group, "cmd-s");
    let disk = |name: &str| fs::read_to_string(root.join(name)).unwrap();
    wait_for!(|app: &Workbench, _: &App| disk("one.rs").contains('x') && !app.changing_files());
    // Before the first tab comes the last one of the main window.
    dispatch(cx, group, "previous");
    assert_eq!(active(cx), "four.card");
    dispatch(cx, group, "next");
    assert_eq!(active(cx), "one.rs");
    dispatch(cx, group, crate::workbench::editor_walk::PREVIOUS);
    assert_eq!(active(cx), "three.md");

    // From there, an editor moves on into a window of its own.
    dispatch(cx, group, auxiliary::MOVE);
    wait_for!(count(2));
    assert_eq!(names(cx), [["one.rs two.txt"], ["three.md"]]);
    let alone = windows(cx).remove(1).window.unwrap();

    // The main window opens the same file, and a copy goes into a third window.
    // Typing in one of them changes the others.
    go_home(cx);
    open(cx, "one.rs");
    key(cx, "cmd-k");
    key(cx, "o");
    wait_for!(count(3));
    assert_eq!(names(cx)[2], ["one.rs"]);
    let copy = windows(cx).remove(2).window.unwrap();
    strike(cx, copy, "y");
    let texts = |cx: &mut AsyncApp| -> Vec<SharedString> {
        draw(cx, "");
        view.read_with(cx, |app, cx| {
            let tabs = app.tabs.iter().filter(|tab| tab.title() == "one.rs");
            let editors = tabs.filter_map(Tab::editor);
            editors.map(|editor| editor.read(cx).value()).collect()
        })
    };
    let same = texts(cx);
    assert_eq!(same.len(), 3);
    assert!(
        same.iter()
            .all(|text| *text == same[0] && text.contains('y'))
    );

    // A split stays in that window, and so does the group beside it.
    dispatch(cx, copy, "split");
    assert_eq!(names(cx)[2], ["one.rs", "one.rs"]);
    strike(cx, copy, "w");
    let same = texts(cx);
    assert_eq!(same.len(), 4);
    assert!(
        same.iter()
            .all(|text| *text == same[0] && text.contains('w'))
    );
    // Both copies get the colors of brackets, and not only the one in use.
    let colored = |app: &Workbench, cx: &App| {
        let grid = app.groups.groups_in(app.groups.front_window());
        let tabs = grid.filter_map(|group| app.groups.selected(group));
        let editors = tabs.filter_map(|ix| app.tabs[ix].editor());
        let shown = editors.filter(|editor| {
            let found = app.brackets.of(editor.entity_id());
            let drawn = found.and_then(|found| found.read(cx).drawn(cx));
            drawn.is_some_and(|drawn| drawn.len() == 4)
        });
        shown.count() == 2
    };
    for _ in 0..50 {
        if view.read_with(cx, colored) {
            break;
        }
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
        draw(cx, "");
        picture(cx, copy, "");
    }
    assert!(view.read_with(cx, colored));
    picture(cx, copy, "editor-windows-split");
    // The padlock keeps other files out of this group, and lets them in again.
    for locks in [true, false] {
        press(cx, copy, -94., 17.);
        view.read_with(cx, |app, _| assert_eq!(app.groups.locked_focus(), locks));
        if locks {
            picture(cx, copy, "editor-windows-locked");
        }
    }
    dispatch(cx, copy, "close");
    assert_eq!(names(cx)[2], ["one.rs"]);
    // Undo takes back what another view of the same text has changed.
    strike(cx, copy, "cmd-z");
    strike(cx, copy, "cmd-z");
    assert!(
        texts(cx)
            .iter()
            .all(|text| !text.contains(['y', 'w']) && text.contains('x'))
    );

    // Compact mode hides the tabs. A second editor ends it.
    let compact = |cx: &mut AsyncApp, at: usize| windows(cx)[at].compact;
    dispatch(cx, copy, auxiliary::COMPACT);
    assert!(compact(cx, 2));
    picture(cx, copy, "editor-windows-compact");
    dispatch(cx, copy, auxiliary::COMPACT);
    assert!(!compact(cx, 2));

    // A copy goes away without a question. The other views stay.
    let before = tabs(cx);
    strike(cx, copy, "cmd-w");
    wait_for!(count(2));
    assert_eq!(tabs(cx), before - 1);
    assert!(copy.update(cx, |_, _, _| ()).is_err());

    // A window that closes gives its unsaved editors to the main window.
    strike(cx, alone, "z");
    dispatch(cx, alone, windows::CLOSE);
    wait_for!(count(1));
    view.read_with(cx, |app, _| {
        let ix = app.index(&root.join("parts/three.md")).unwrap();
        assert_eq!(app.window_of_tab(ix), groups::MAIN);
        assert!(has(app, "parts/three.md", "z") && dirty(app, "parts/three.md"));
    });

    // Only a change to another program saves with this setting.
    #[cfg(windows)]
    {
        use super::page_windows_probe::pretend_active;
        let set = |cx: &mut AsyncApp, value: &str| {
            view.update(cx, |app, cx| {
                app.write_preference(false, "files.autoSave", json!(value), cx)
                    .unwrap();
                app.apply_settings(cx);
            });
        };
        set(cx, "onWindowChange");
        group.update(cx, |_, w, _| pretend_active(w, true)).unwrap();
        wait_for!(|app: &Workbench, _: &App| app.auxiliary.active());
        assert_eq!(active(cx), "one.rs");
        strike(cx, group, "v");
        main.update(cx, |_, w, _| pretend_active(w, true)).unwrap();
        group
            .update(cx, |_, w, _| pretend_active(w, false))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| !app.auxiliary.active());
        for _ in 0..10 {
            draw(cx, "");
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
        assert!(!disk("one.rs").contains('v'));
        main.update(cx, |_, w, _| pretend_active(w, false)).unwrap();
        wait_for!(|app: &Workbench, _: &App| {
            disk("one.rs").contains('v')
                && disk("parts/three.md").contains('z')
                && !app.changing_files()
        });
        set(cx, "off");
    }

    // An empty window takes a new file and one from a list.
    run(cx, auxiliary::EMPTY);
    wait_for!(count(2));
    let empty = windows(cx).remove(1);
    assert_eq!(empty.groups, [Vec::<String>::new()]);
    let empty = empty.window.unwrap();
    picture(cx, empty, "editor-windows-empty");
    strike(cx, empty, "cmd-n");
    strike(cx, empty, "z");
    picture(cx, empty, "editor-windows-new");
    view.read_with(cx, |app, _| {
        let doc = app.tabs[app.active].doc().unwrap();
        assert!(doc.path.is_none() && doc.text.as_ref() == "z");
        assert_ne!(app.window_of_tab(app.active), groups::MAIN);
    });
    strike(cx, empty, "cmd-p");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    empty
        .update(cx, |_, w, cx| {
            let query = view.read(cx).query.clone();
            assert!(query.focus_handle(cx).is_focused(w));
            query.update(cx, |field, cx| field.set_value("two.txt", w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.choices
            .first()
            .is_some_and(|row| row.title == "two.txt")
    });
    picture(cx, empty, "editor-windows-list");
    strike(cx, empty, "enter");
    wait_for!(|app: &Workbench, _: &App| { app.auxiliary_windows()[1].groups.concat().len() == 2 });
    assert_eq!(active(cx), "two.txt");
    dispatch(cx, empty, "next");

    // A new session has the same windows with the same editors.
    let project = view
        .downgrade()
        .update_in(cx, |app, _, cx| {
            app.finish_session(false).unwrap();
            app.session.take();
            app.auxiliary.release(cx);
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
    wait_until!(view, cx, count(2));
    let windows = view.read_with(cx, |app, _| app.auxiliary_windows());
    assert_eq!(windows[0].groups, [["one.rs", "two.txt"]]);
    assert_eq!(windows[1].groups[0].len(), 2);
    let before = view.read_with(cx, |app, _| {
        let mut docs = app.tabs.iter().filter_map(Tab::doc);
        let draft = docs.find(|doc| doc.path.is_none()).unwrap();
        assert_eq!(draft.text.as_ref(), "z");
        app.tabs.len()
    });
    picture(cx, windows[1].window.unwrap(), "editor-windows-again");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(auxiliary::RESTORE), w, cx)
        })
        .unwrap();
    wait_until!(view, cx, count(0));
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), before);
        assert!((0..before).all(|ix| app.window_of_tab(ix) == groups::MAIN));
    });
    for window in windows {
        assert!(window.window.unwrap().update(cx, |_, _, _| ()).is_err());
    }
    view.update(cx, |app, _| {
        app.finish_session(true).unwrap();
        app.session.take();
    });
    second.update(cx, |_, w, _| w.remove_window()).unwrap();

    println!(
        "Verified files in several windows: groups, copies, typing, saving and drafts there, splits, compact and empty windows, closing with unsaved changes, and their return after a restart."
    );
}
