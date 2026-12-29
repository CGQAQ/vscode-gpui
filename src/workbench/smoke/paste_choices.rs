//! The button that turns what was pasted into something else.
use super::*;
use crate::workbench::paste_choices;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("pair.js"), "old").unwrap();
    let mut launch = Launch::from_args([root.as_os_str().to_owned()]).unwrap();
    let tests = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test");
    launch.extensions = vec![tests.join("paste-fixture")];
    launch
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    fn text(app: &Workbench) -> &str {
        app.tabs[app.active].doc().map_or("", |doc| &doc.text)
    }
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let shown = |app: &Workbench, _: &App| app.has_choices(false);
    let listed = |app: &Workbench, _: &App| {
        matches!(app.picker, Some(Picker::Extension { .. })) && app.choices.len() == 4
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.paste-test"));
    let file = root.join("pair.js");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&file, None, w, cx));
            app.extension_paste.enabled = true;
            clipboard::put(gpui::ClipboardItem::new_string("auto".into()), cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.extension_paste.support.all.plain);
    let paste = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                let editor = app.tabs[app.active].editor().unwrap().clone();
                let end = editor.read(cx).value().len();
                editor.update(cx, |state, cx| {
                    state.set_selections(vec![(0..end, false)], cx);
                });
            })
            .unwrap();
        key(cx, "cmd-v");
    };

    // The first way comes at once, and the button offers the others.
    paste(cx);
    wait_for!(|app: &Workbench, cx: &App| text(app) == "automatic auto" && shown(app, cx));
    draw(cx, "paste-choices");
    let found = screen_reader_probe::read(view, cx, &draw).await;
    let key_name = if cfg!(target_os = "macos") {
        "⌘."
    } else {
        "Ctrl+."
    };
    found.find("Button", &format!("Show paste options... ({key_name})"));
    key(cx, "cmd-.");
    wait_for!(listed);
    view.read_with(cx, |app, _| {
        let titles = app.choices.iter().map(|choice| choice.title.as_str());
        let last = "Configure preferred paste action...";
        let all = ["First action", "Second action", "Insert Plain Text", last];
        assert_eq!(titles.collect::<Vec<_>>(), all);
    });
    draw(cx, "paste-choices-list");
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| text(app) == "second auto" && shown(app, cx));

    // The mouse does the same, and the editor pastes plain text by itself.
    draw(cx, "");
    let place = view.read_with(cx, |app, cx| app.choices_place(cx).unwrap());
    let place = place.center();
    click(cx, f32::from(place.x), f32::from(place.y));
    wait_for!(listed);
    key(cx, "down");
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| text(app) == "auto" && shown(app, cx));

    // Escape hides the button, and so does another place of the cursor.
    key(cx, "escape");
    view.read_with(cx, |app, cx| {
        assert!(text(app) == "auto" && !shown(app, cx))
    });
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app) == "old");
    paste(cx);
    wait_for!(shown);
    key(cx, "left");
    draw(cx, "");
    view.read_with(cx, |app, cx| assert!(!shown(app, cx)));
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app) == "old");

    // An extension that takes long: a sign turns behind the text, and a click
    // on it pastes at once.
    view.update(cx, |_, cx| {
        clipboard::put(gpui::ClipboardItem::new_string("stalled".into()), cx);
    });
    paste(cx);
    wait_for!(|app: &Workbench, _: &App| app.extension_paste.wait.is_some());
    draw(cx, "paste-waits");
    assert!(view.read_with(cx, |app, _| text(app) == "old"));
    let found = screen_reader_probe::read(view, cx, &draw).await;
    let title = "Running paste handlers. Click to cancel and do basic paste";
    found.find("Button", title);
    let place = view.read_with(cx, |app, cx| app.wait_bounds(cx).unwrap());
    let place = place.center();
    let rests = gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
        position: place,
        pressed_button: None,
        modifiers: Default::default(),
    });
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            let window = w.window_handle();
            cx.defer(move |cx| {
                let _ = cx.update_window(window, |_, w, cx| w.dispatch_event(rests, cx));
            });
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "paste-waits-mouse");
    click(cx, f32::from(place.x), f32::from(place.y));
    draw(cx, "paste-waits-clicked");
    wait_for!(|app: &Workbench, _: &App| text(app) == "stalled");
    view.read_with(cx, |app, _| assert!(app.extension_paste.wait.is_none()));
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app) == "old");
    // Another place of the cursor stops the paste, and the text stays.
    paste(cx);
    wait_for!(|app: &Workbench, _: &App| app.extension_paste.wait.is_some());
    key(cx, "left");
    wait_for!(|app: &Workbench, _: &App| app.extension_paste.wait.is_none());
    assert!(view.read_with(cx, |app, _| text(app) == "old"));
    view.update(cx, |_, cx| {
        clipboard::put(gpui::ClipboardItem::new_string("auto".into()), cx);
    });

    // The preferred way, without a button.
    set(
        cx,
        "editor.pasteAs.preferences",
        json!(["text.pair.ranges"]),
    );
    set(cx, "editor.pasteAs.showPasteSelector", json!("never"));
    paste(cx);
    wait_for!(|app: &Workbench, _: &App| text(app) == "second auto");
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    view.read_with(cx, |app, cx| assert!(!shown(app, cx)));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(paste_choices::PASTE), w, cx);
            assert!(app.picker.is_none());
        })
        .unwrap();
    println!(
        "Verified the button for other ways to paste, its list by key and mouse, plain text, preferences, hiding it and the sign of a slow extension."
    );
}
