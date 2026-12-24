//! Disposable GPUI layout and focus checks. The pseudoterminal has no process.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use gpui::AsyncApp;

pub(in crate::workbench) fn launch(root: &Path, file: &Path) -> Launch {
    std::fs::create_dir_all(root.join(".vscode")).unwrap();
    std::fs::write(
        root.join(".vscode/settings.json"),
        // The probe measures panel movement through the text input bounds.
        // Keep the minimap below its 23% width cap in both editor sizes.
        json!({(SETTING):"right", "editor.minimap.maxColumn":60}).to_string(),
    )
    .unwrap();
    Launch::from_args([
        "--disable-extensions".into(),
        root.as_os_str().into(),
        file.as_os_str().into(),
    ])
    .unwrap()
}

pub(in crate::workbench) fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
) {
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_commands_filtered(id, w, cx);
                assert_eq!(COMMANDS[app.choices[app.selected].index].0, id);
            })
            .unwrap();
        key(cx, "enter");
    };
    let check = |actual: f32, expected: f32| {
        assert!(
            (actual - expected).abs() < 1.5,
            "Expected {expected}, got {actual}"
        );
    };
    let layout = |cx: &mut AsyncApp| {
        draw(cx, "");
        view.downgrade()
            .update_in(cx, |app, w, _| app.panel_layout(w))
            .unwrap()
    };
    let bounds = |cx: &mut AsyncApp, name| {
        draw(cx, "");
        draw(cx, name);
        view.read_with(cx, |app, cx| {
            app.tabs[app.active]
                .editor()
                .unwrap()
                .read(cx)
                .input_bounds()
        })
    };

    view.read_with(cx, |app, _| {
        assert_eq!(app.panel_position(), Position::Right);
        assert!(!app.bottom_visible);
    });
    let full = bounds(cx, "");
    command(cx, RIGHT);
    let right = bounds(cx, "");
    check(f32::from(full.size.width - right.size.width), DEFAULT_WIDTH);
    let terminal = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.active_terminal().is_none());
            for event in [
                json!({"op":"open", "id":1, "name":"Layout", "cwd":app.workspace.root,
                "args":[], "env":{}, "strict":true, "custom":true}),
                json!({"op":"data", "id":1, "text":"retained"}),
                json!({"op":"show", "id":1, "preserveFocus":false}),
            ] {
                app.terminal_event(serde_json::from_value(event).unwrap(), w, cx)
                    .unwrap();
            }
            app.active_terminal().unwrap().clone()
        })
        .unwrap();
    draw(cx, "");
    command(cx, LEFT);
    let left = bounds(cx, "panel-left");
    check(f32::from(left.origin.x - right.origin.x), DEFAULT_WIDTH);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(
                app.active_terminal().unwrap().entity_id(),
                terminal.entity_id()
            );
            assert!(terminal.read(cx).owns_focus(w, cx));
            assert!(terminal.read(cx).contents().contains("retained"));
            assert!(terminal.read(cx).pid().is_none());
        })
        .unwrap();
    let x = layout(cx).origin[0] - 2.;
    drag(cx, x, 119., x + 37., 119.);
    check(layout(cx).panel[0], DEFAULT_WIDTH + 37.);
    command(cx, RIGHT);
    let moved = layout(cx);
    check(moved.panel[0], DEFAULT_WIDTH + 37.);
    let x = moved.origin[0] + moved.editor[0] + 2.;
    drag(cx, x, 119., x - 23., 119.);
    check(layout(cx).panel[0], DEFAULT_WIDTH + 60.);
    draw(cx, "panel-right");

    let input = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let session = serde_json::from_value(json!({
                "id":"fixture", "name":"Demo", "status":"paused"
            }))
            .unwrap();
            app.repl.sync(&[session], Some("fixture"), true, w, cx);
            app.repl.configure(Some("frame".into()), None);
            app.repl
                .input
                .update(cx, |state, cx| state.set_value("counter + 1", w, cx));
            app.show_bottom(Bottom::Debug, w, cx);
            app.repl.input.clone()
        })
        .unwrap();
    draw(cx, "");
    command(cx, TOP);
    let top = bounds(cx, "panel-top");
    check(f32::from(top.origin.y - full.origin.y), DEFAULT_HEIGHT);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.bottom, Bottom::Debug);
            assert_eq!(app.repl.input.entity_id(), input.entity_id());
            assert!(input.focus_handle(cx).is_focused(w));
            assert_eq!(input.read(cx).value().as_ref(), "counter + 1");
        })
        .unwrap();
    let y = layout(cx).origin[1] - 2.;
    drag(cx, 645., y, 645., y + 39.);
    check(layout(cx).panel[1], DEFAULT_HEIGHT + 39.);
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_bottom(Bottom::Tasks, w, cx))
        .unwrap();
    command(cx, BOTTOM);
    let moved = layout(cx);
    check(moved.panel[1], DEFAULT_HEIGHT + 39.);
    let y = moved.origin[1] + moved.editor[1] + 2.;
    drag(cx, 645., y, 645., y + 32.);
    check(layout(cx).panel[1], DEFAULT_HEIGHT + 7.);
    draw(cx, "panel-bottom");
    command(cx, LEFT);
    check(layout(cx).panel[0], DEFAULT_WIDTH + 60.);
    command(cx, RESET);
    view.read_with(cx, |app, _| {
        assert_eq!(app.bottom, Bottom::Tasks);
        assert_eq!(app.panel_position(), Position::Right);
        assert_eq!(app.panel_placement, Placement::default());
        assert_eq!(app.bottom_height, DEFAULT_HEIGHT);
        assert_eq!(
            app.active_terminal().unwrap().entity_id(),
            terminal.entity_id()
        );
    });
    println!(
        "Verified panel settings, keyboard moves, resize on all four edges, terminal and Debug Console focus, tasks, reset and session recovery."
    );
}
