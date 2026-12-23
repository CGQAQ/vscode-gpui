use super::*;
use gpui::AsyncApp;

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("gpui-test.editor-options"));
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let pref =
        |cx: &mut AsyncApp, id, v| view.update(cx, |a, cx| a.set_preference(true, id, v, cx));
    // The native test window is hidden. Exercise the OS ownership state
    // machine separately, without switching the user's desktop Space.
    pref(cx, "zenMode.fullScreen", json!(false));
    command(cx, "new");
    command(cx, "problems");
    assert!(
        !COMMANDS
            .iter()
            .any(|(id, _, _)| id.starts_with("workbench.action.chat."))
    );
    let right = view
        .downgrade()
        .update_in(cx, |_, w, _| f32::from(w.viewport_size().width))
        .unwrap();
    // Open from the title bar and close from the secondary header.
    // Windows draws its own buttons at the end of the title bar.
    let buttons = if cfg!(windows) { 138. } else { 0. };
    // Customize Layout is the last button of the application.
    click(cx, right - buttons - 45., 17.);
    draw(cx, "zen-empty-side-bar");
    view.downgrade()
        .update_in(cx, |a, w, _| {
            assert!(a.secondary.visible && a.secondary.views.is_empty());
            assert!(a.secondary.selected.is_none() && a.secondary_pane().is_none());
            assert!(a.parts.secondary.is_focused(w));
        })
        .unwrap();
    click(cx, right - 20., 52.);
    view.downgrade()
        .update_in(cx, |a, w, cx| {
            assert!(!a.secondary.visible);
            assert!(
                a.tabs[a.active]
                    .editor()
                    .unwrap()
                    .focus_handle(cx)
                    .is_focused(w)
            );
        })
        .unwrap();
    key(cx, "cmd-alt-b");
    let (editor, version, numbers) = view.read_with(cx, |a, _| {
        assert!(a.sidebar_visible && a.secondary.visible && a.bottom_visible);
        assert_eq!(a.settings.get("zenMode.fullScreen", ""), false);
        let doc = a.tabs[a.active].doc().unwrap();
        (doc.editor.clone(), doc.version, doc.line_numbers)
    });
    let bounds = |cx: &mut AsyncApp, id: &str| {
        draw(cx, "");
        draw(cx, id);
        editor.read_with(cx, |e, _| e.input_bounds())
    };
    // An empty, focused secondary bar still routes shortcuts to the workbench.
    let original = bounds(cx, "zen-before");
    key(cx, "cmd-k");
    key(cx, "z");
    wait_until!(view, cx, |a: &Workbench, _: &App| a.zen_active());
    let multiple = bounds(cx, "zen-multiple");
    view.update(cx, |a, cx| {
        assert!(a.zen_active() && a.centered.enabled);
        assert!(!a.sidebar_visible && !a.secondary.visible && !a.bottom_visible);
        assert!(a.zen_option("hideLineNumbers"));
        assert_eq!(a.activity_width() + a.status_height(), 0.);
        assert_eq!(a.tab_mode(), "multiple");
        a.message("info", "Zen muted info", cx);
        assert!(a.toast.is_none());
        assert!(a.output.iter().any(|line| line.contains("Zen muted info")));
        a.message("error", "Zen error", cx);
        assert_eq!(a.toast.as_ref().unwrap().1, "Zen error");
    });
    key(cx, "escape");
    assert!(multiple.left() < original.left() && multiple.bottom() > original.bottom());
    command(cx, zen::SINGLE);
    let single = bounds(cx, "zen-single");
    assert_eq!(single, multiple);
    command(cx, zen::HIDE);
    let none = bounds(cx, "zen-hidden");
    // Layout snaps to device pixels at a fractional display scale.
    assert!((single.top() - none.top() - px(35.)).abs() < px(1.));
    pref(cx, "zenMode.centerLayout", json!(false));
    pref(cx, "zenMode.hideActivityBar", json!(false));
    pref(cx, "zenMode.hideStatusBar", json!(false));
    pref(cx, "zenMode.hideLineNumbers", json!(false));
    let bars = bounds(cx, "zen-bars");
    assert!(bars.left() < none.left());
    assert_eq!(none.bottom() - bars.bottom(), px(22.));
    command(cx, zen::MULTIPLE);
    command(cx, "commands");
    key(cx, "escape");
    view.read_with(cx, |a, _| {
        assert!(a.picker.is_none() && a.zen_active() && a.zen.escape.is_none())
    });
    // An empty new file closes its hint before Zen Mode counts.
    let hint = |cx: &mut AsyncApp| {
        view.read_with(cx, |a, cx| {
            let editor = a.tabs[a.active].editor().unwrap();
            assert!(a.zen_active() && a.zen.escape.is_none());
            a.has_empty_hint(editor, cx)
        })
    };
    assert!(hint(cx));
    key(cx, "escape");
    assert!(!hint(cx));
    key(cx, "escape");
    view.read_with(cx, |a, _| assert!(a.zen_active() && a.zen.escape.is_some()));
    key(cx, "left");
    key(cx, "escape");
    view.read_with(cx, |a, _| assert!(a.zen_active()));
    key(cx, "escape");
    view.read_with(cx, |a, _| {
        assert!(!a.zen_active() && !a.centered.enabled);
        assert!(a.sidebar_visible && a.secondary.visible && a.bottom_visible);
        let doc = a.tabs[a.active].doc().unwrap();
        assert_eq!(doc.line_numbers, numbers);
        assert_eq!(doc.version, version);
        assert!(!doc.dirty());
    });
    assert_eq!(bounds(cx, "zen-restored"), original);
    command(cx, zen::TOGGLE);
    view.read_with(cx, |a, _| {
        a.send(json!({"type":"command","id":"test.options","args":[null,zen::EXIT]}))
    });
    wait_until!(view, cx, |a: &Workbench, _: &App| !a.zen_active());
    println!(
        "Verified empty secondary bar controls and focus, Zen Mode keyboard, tabs, session restore, notifications, double Escape priority, live settings and extension exit."
    );
}
