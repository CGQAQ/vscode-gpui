use super::*;
use gpui::AsyncApp;

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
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
    command(cx, "secondary");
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
    // The empty Chat sidebar owns focus before a composer is available.
    // It must still route the Zen shortcut to the workbench.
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
        assert_eq!(a.zen_tabs(), "multiple");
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
    assert_eq!(single.top() - none.top(), px(35.));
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
        "Verified Zen Mode keyboard, tabs, session restore, notifications, double Escape priority, live settings and extension exit."
    );
}
