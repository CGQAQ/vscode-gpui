//! What a window starts with, and how its bars, messages and pages look.
use super::*;
use crate::workbench::arrangement;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = arrange_probe::launch(root);
    let base = launch.project.folders[0].path.clone();
    fs::write(base.join("README.md"), "# Read this first\n").unwrap();
    fs::create_dir(base.join(".vscode")).unwrap();
    let settings = json!({"workbench.startupEditor": "readme"}).to_string();
    fs::write(base.join(".vscode/settings.json"), settings).unwrap();
    launch.files.clear();
    launch
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &'static str, value: Value| {
        view.update(cx, |app, cx| {
            app.set_preference(true, name, value, cx);
        });
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let size = view
        .downgrade()
        .update_in(cx, |_, w, _| w.viewport_size())
        .unwrap();
    let (width, height) = (f32::from(size.width), f32::from(size.height));
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("fixture.arrange"));

    // The window starts with the README of its folder.
    view.read_with(cx, |app, _| {
        let files: Vec<_> = app.tabs.iter().filter_map(Tab::doc).collect();
        let path = files[0].path.as_ref().unwrap();
        assert!(files.len() == 1 && path.ends_with("README.md"), "{path:?}");
    });
    draw(cx, "options-readme");
    run(cx, "close");
    assert!(view.read_with(cx, |app, _| app.tabs.is_empty()));
    draw(cx, "options-start");
    set(cx, "workbench.tips.enabled", json!(false));
    draw(cx, "options-start-only");
    set(cx, "workbench.startupEditor", json!("none"));
    draw(cx, "options-nothing");
    set(cx, "workbench.tips.enabled", json!(true));
    draw(cx, "options-tips");

    // A panel that opens keeps its size, or never or always fills the room.
    let open = |cx: &mut AsyncApp| {
        for wanted in [false, true] {
            if view.read_with(cx, |app, _| app.bottom_visible) != wanted {
                press(cx, "cmd-j");
            }
        }
        view.read_with(cx, |app, _| {
            assert!(app.bottom_visible);
            app.panel_maximized()
        })
    };
    let opens = "workbench.panel.opensMaximized";
    assert!(!open(cx));
    set(cx, opens, json!("always"));
    assert!(open(cx));
    set(cx, opens, json!("never"));
    assert!(!open(cx));
    run(cx, arrangement::MAXIMIZE);
    assert!(!open(cx));
    press(cx, "cmd-j");
    run(cx, arrangement::MAXIMIZE);
    draw(cx, "");
    assert!(view.read_with(cx, |app, _| app.panel_maximized()));
    set(cx, opens, json!("preserve"));
    assert!(open(cx));
    run(cx, arrangement::MAXIMIZE);
    assert!(!open(cx));

    // Icons in place of the names, with the same views behind them.
    run(cx, "problems");
    run(cx, arrangement::TOGGLE_PANEL_LABELS);
    draw(cx, "options-panel-icons");
    let line = view
        .downgrade()
        .update_in(cx, |app, w, _| {
            let layout = app.panel_layout(w);
            [layout.origin[0], layout.origin[1] + layout.editor[1]]
        })
        .unwrap();
    click(cx, line[0] + 18. + 34. + 12., line[1] + 18.);
    draw(cx, "");
    assert_eq!(view.read_with(cx, |app, _| app.bottom), Bottom::Output);
    run(cx, "secondary");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.secondary.visible);
    run(cx, arrangement::TOGGLE_SECONDARY_LABELS);
    draw(cx, "options-icons");
    let shown = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let stack = app.shown_stack(view_locations::Side::Secondary).unwrap();
            app.stack_heading(&stack)
        })
    };
    assert_eq!(shown(cx), "Birds");
    let left = width - view.read_with(cx, |app, _| app.secondary.width);
    click(cx, left + 4. + 14. + 32. + 16., 52.);
    draw(cx, "");
    assert_eq!(shown(cx), "Trees");
    run(cx, arrangement::TOGGLE_SECONDARY_LABELS);
    run(cx, arrangement::TOGGLE_PANEL_LABELS);
    run(cx, "secondary");
    press(cx, "cmd-j");

    // Each message closes where the setting puts it.
    for (corner, x, y) in [
        ("bottom-right", width - 23., height - 50.),
        ("bottom-left", 441., height - 50.),
        ("top-right", width - 23., 63.),
    ] {
        set(cx, "workbench.notifications.position", json!(corner));
        view.update(cx, |app, cx| app.message("info", "A short message", cx));
        draw(cx, "");
        draw(cx, &format!("options-message-{corner}"));
        assert!(view.read_with(cx, |app, _| app.toast.is_some()));
        // The cross appears under the mouse.
        click(cx, x - 150., y);
        draw(cx, "");
        click(cx, x, y);
        draw(cx, "");
        assert!(view.read_with(cx, |app, _| app.toast.is_none()), "{corner}");
    }

    let motion = |cx: &mut AsyncApp| {
        cx.update(|cx| {
            let page = &cx.global::<crate::webview::WebTheme>().0;
            (cx.reduce_motion(), page["motion"].clone())
        })
    };
    assert_eq!(motion(cx), (false, Value::Null));
    set(cx, "workbench.reduceMotion", json!("on"));
    assert_eq!(motion(cx), (true, json!("on")));
    set(cx, "workbench.reduceMotion", json!("off"));
    assert_eq!(motion(cx), (false, json!("off")));

    // A window without editors can start with a terminal.
    set(cx, "workbench.startupEditor", json!("terminal"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_startup_editor(w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
        app.tabs.as_slice(),
        [Tab::Terminal(_)]
    ));
    println!(
        "Verified the first editor of a window, tips, a panel that opens maximized, icons in place of names, the corner for messages and reduced motion."
    );
}
