use super::*;
use gpui::AsyncApp;

// Previewing a symbol can move the webview without changing its selection.
// Check the provider's HTML as well as the selection reported back to GPUI.
fn shows(app: &Workbench, marker: &str, selection: (Pos, Pos)) -> bool {
    matches!(app.tabs.get(app.active), Some(Tab::Custom(editor))
        if editor.pane.html.contains(marker)
            && editor.navigation.as_ref().and_then(|nav| nav.selection) == Some(selection))
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let path = root.join("headings.navdoc");
    fs::write(&path, "# Alpha\nfirst\n# Beta 😀\nsecond\n").unwrap();
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("gpui.custom-navigation"));
    view.downgrade()
        .update_in(cx, |a, w, cx| assert!(a.open_file(&path, None, w, cx)))
        .unwrap();
    let pos = |line, character| Pos { line, character };
    let initial = (pos(0, 2), pos(0, 2));
    let beta = (pos(2, 2), pos(2, 9)); // emoji spans two UTF-16 code units
    wait_until!(view, cx, |a: &Workbench, _: &App| shows(
        a, "open:0", initial
    ));
    let breadcrumb = |a: &Workbench, title: &str| {
        matches!(&a.tabs[a.active],Tab::Custom(e) if
        e.navigation.as_ref().and_then(|nav|nav.current_symbol()).is_some_and(|item|item.name==title))
    };
    wait_until!(view, cx, |a: &Workbench, _: &App| breadcrumb(a, "Alpha"));
    let panel = view.read_with(cx, |a, _| a.tabs[a.active].pane().unwrap().id.clone());
    for (navigate, accept, marker, expected) in [
        ("down", "escape", "restore:0", initial),
        ("b", "enter", "commit:2", beta),
    ] {
        key(cx, "cmd-shift-o");
        wait_until!(view, cx, |a: &Workbench, _: &App| {
            matches!(a.picker, Some(Picker::DocumentSymbols { .. }))
                && a.choices.len() == 2
                && a.choices[0].title == "Alpha"
                && a.choices[1].title == "Beta 😀"
        });
        key(cx, navigate);
        wait_until!(view, cx, |a: &Workbench, _: &App| a.picker.is_some()
            && shows(a, "preview:2", initial));
        if navigate == "down" {
            draw(cx, "custom-symbol-preview");
        }
        key(cx, accept);
        wait_until!(view, cx, |a: &Workbench, _: &App| a.picker.is_none()
            && shows(a, marker, expected));
        view.read_with(cx, |a, _| {
            assert_eq!(a.tabs.len(), 1);
            assert_eq!(a.tabs[a.active].pane().unwrap().id, panel);
            assert!(!a.tabs[a.active].dirty());
        });
    }
    view.read_with(cx, |a, _| assert!(breadcrumb(a, "Beta 😀")));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("line"), w, cx))
        .unwrap();
    key(cx, "2");
    key(cx, "enter");
    wait_until!(view, cx, |a: &Workbench, _: &App| shows(
        a,
        "commit:1",
        (pos(1, 0), pos(1, 0))
    ) && breadcrumb(
        a, "Alpha"
    ));
    draw(cx, "custom-navigation");
    println!(
        "Verified custom editor breadcrumbs, symbol previews, Escape, UTF-16 selection and Go to Line."
    );
}
