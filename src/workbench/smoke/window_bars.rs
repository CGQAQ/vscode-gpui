//! The title bar and the status bar of a window of its own: what is in them,
//! by click and by key, and the settings about them.
use super::{
    editor_windows_probe::{picture, press, strike},
    *,
};
use crate::workbench::{auxiliary::Snapshot, frame::bar::HEIGHT};
use gpui::{AnyWindowHandle, AsyncApp, KeyUpEvent, PlatformInput};

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("one.rs"), "fn one() {\n    two();\n}\n").unwrap();
    fs::write(root.join("two.txt"), "two\r\n").unwrap();
    Launch::from_args([root.as_os_str().to_owned()]).unwrap()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let root = &workspace::canonicalize(root).unwrap();
    let windows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.auxiliary_windows());
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..100 {
                draw(cx, "");
                for found in windows(cx) {
                    if let Some(window) = found.window {
                        picture(cx, window, "");
                    }
                }
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = root.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.turn_home(w, cx);
                app.open_file(&path, None, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.turn_home(w, cx);
                app.command(&Cmd(id), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let dispatch = |cx: &mut AsyncApp, window: AnyWindowHandle, id: &'static str| {
        picture(cx, window, "");
        window
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        picture(cx, window, "");
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, key: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[key] = value;
            app.apply_settings(cx);
            cx.notify();
        });
        draw(cx, "");
    };
    open(cx, "two.txt");
    open(cx, "one.rs");
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| {
        let windows = app.auxiliary_windows();
        windows.len() == 1 && windows[0].window.is_some()
    });
    let Snapshot { window, .. } = windows(cx).remove(0);
    let window = window.unwrap();
    picture(cx, window, "window-bars");
    draw(cx, "window-bars-main");

    // Each window tells about its own editor. The project is in the main one.
    let items = |cx: &mut AsyncApp| {
        picture(cx, window, "");
        view.read_with(cx, |app, _| {
            let id = app.groups.front_window();
            app.auxiliary.peer(id).unwrap().bar.ids()
        })
    };
    let ids = items(cx);
    for id in [
        "cursor",
        "editor-indentation",
        "editor-encoding",
        "editor-eol",
        "language-mode",
    ] {
        assert!(ids.iter().any(|found| found == id), "{id}: {ids:?}");
    }
    for id in ["quick-access", "problem-count", "notifications"] {
        assert!(!ids.iter().any(|found| found == id), "{id}: {ids:?}");
        let main = view.read_with(cx, |app, _| app.parts.status.ids());
        assert!(main.iter().any(|found| found == id), "{id}: {main:?}");
    }
    let area = |cx: &mut AsyncApp| {
        picture(cx, window, "");
        view.read_with(cx, |app, _| {
            let peer = app.auxiliary.peer(app.groups.front_window()).unwrap();
            (peer.top, peer.size[1])
        })
    };
    let (top, height) = area(cx);
    let full = window
        .update(cx, |_, w, _| f32::from(w.viewport_size().height))
        .unwrap();
    assert_eq!((top, height), (HEIGHT, full - HEIGHT - 22.));

    // F6 goes to the status bar and back. Keys choose an item there.
    let in_bar = |cx: &mut AsyncApp| {
        window
            .update(cx, |_, w, cx| {
                let bar = view.read(cx).status_items_of(w);
                bar.focus.is_focused(w).then(|| bar.at.clone())
            })
            .unwrap()
    };
    assert_eq!(in_bar(cx), None);
    strike(cx, window, "f6");
    assert_eq!(in_bar(cx), Some(None));
    strike(cx, window, "end");
    let last = ids.last().unwrap().clone();
    assert_eq!(in_bar(cx), Some(Some(last)));
    while in_bar(cx) != Some(Some("cursor".into())) {
        strike(cx, window, "left");
    }
    picture(cx, window, "window-bars-keys");
    // The question about the line opens in this window.
    strike(cx, window, "enter");
    view.read_with(cx, |app, _| {
        assert!(app.picker.is_some());
        assert_eq!(app.auxiliary.asked, app.groups.front_window());
    });
    strike(cx, window, "2");
    strike(cx, window, "enter");
    let line = |app: &Workbench, cx: &App| {
        let editor = app.tabs[app.active].editor().unwrap().read(cx);
        Pos::at(editor.text(), editor.cursor()).line
    };
    wait_for!(move |app: &Workbench, cx: &App| app.picker.is_none() && line(app, cx) == 1);
    strike(cx, window, "f6");
    strike(cx, window, "f6");
    assert_eq!(in_bar(cx), None);

    // The keyboard can also be at a button of the title, which then tells its
    // name.
    let compact_button = view.read_with(cx, |app, _| {
        let id = app.groups.front_window();
        SharedString::from(format!("window-{id}-{}", auxiliary::COMPACT_ON))
    });
    window
        .update(cx, |_, w, cx| {
            let links = &view.read(cx).parts.links;
            let focus = links.focus(compact_button.clone(), cx);
            w.focus(&focus, cx);
        })
        .unwrap();
    picture(cx, window, "window-bars-button");
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(app.parts.links.bars.tip.as_ref(), Some(&compact_button));
        assert!(app.parts.links.enters(&compact_button));
    });
    strike(cx, window, "enter");
    // A button is pressed when the key comes up.
    window
        .update(cx, |_, w, cx| {
            let keystroke = keystroke("enter", cx);
            w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.auxiliary_windows()[0].compact);
    dispatch(cx, window, auxiliary::COMPACT_OFF);
    press(cx, window, 400., 200.);

    // The field in the title opens the list of files here.
    press(cx, window, 400., 17. - HEIGHT);
    view.read_with(cx, |app, _| {
        assert!(app.picker.is_some());
        assert_eq!(app.auxiliary.asked, app.groups.front_window());
    });
    picture(cx, window, "window-bars-search");
    strike(cx, window, "escape");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());

    // Compact windows have a title and no status bar.
    let compact = |cx: &mut AsyncApp| windows(cx)[0].compact;
    press(cx, window, -155., 17. - HEIGHT);
    assert!(compact(cx));
    assert_eq!(area(cx), (HEIGHT, full - HEIGHT));
    picture(cx, window, "window-bars-compact");
    press(cx, window, -155., 17. - HEIGHT);
    assert!(!compact(cx));

    set(cx, "workbench.statusBar.visible", json!(false));
    assert_eq!(area(cx), (HEIGHT, full - HEIGHT));
    strike(cx, window, "f6");
    assert_eq!(in_bar(cx), None);
    set(cx, "workbench.statusBar.visible", json!(true));
    set(cx, "window.commandCenter", json!(false));
    set(
        cx,
        "workbench.editor.editorActionsLocation",
        json!("titleBar"),
    );
    picture(cx, window, "window-bars-title");

    // A click in the upper group of two finds the right text.
    dispatch(cx, window, "split.down");
    wait_for!(|app: &Workbench, _: &App| app.auxiliary_windows()[0].groups.len() == 2);
    press(cx, window, 200., 60.);
    view.read_with(cx, |app, _| {
        let grid = app.groups.groups_in(app.groups.front_window());
        assert_eq!(app.groups.focused(), grid.start);
    });
    picture(cx, window, "window-bars-split");

    // The buttons of the app close this window and not the main one.
    set(cx, "window.controlsStyle", json!("custom"));
    dispatch(cx, window, "save");
    picture(cx, window, "");
    press(cx, window, -23., 17. - HEIGHT);
    wait_for!(|app: &Workbench, _: &App| app.auxiliary_windows().is_empty());
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.window_of_tab(0), groups::MAIN);
    });
    println!(
        "Verified the title bar and the status bar of a window of its own: their items, keys and buttons, compact mode, settings, and closing."
    );
}
