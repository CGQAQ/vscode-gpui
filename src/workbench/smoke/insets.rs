use super::*;
use gpui::AsyncApp;

fn output(app: &Workbench, text: &str) -> bool {
    app.channels
        .items
        .values()
        .any(|channel| channel.label == "Insets" && channel.text().contains(text))
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("test.editor-inset"));
    let editor = view.read_with(cx, |app, _| {
        app.execute("test.inset.create");
        app.tabs[app.active].editor().unwrap().clone()
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| output(
        app,
        "delivered true"
    ) && output(
        app,
        r#"received {"echo":"hello"}"#
    ) && output(
        app,
        "layout and asset ready"
    ));
    draw(cx, "editor-inset");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.insets.counts(), (1, 1));
        let state = editor.read(cx);
        for row in 0..8 {
            assert_eq!(
                state.display_map().is_spacer_row(row),
                (2..6).contains(&row)
            );
        }
        let height = state.line_height().unwrap();
        let gap = state.row_bounds(2).unwrap().top() - state.row_bounds(1).unwrap().bottom();
        assert!((f32::from(gap - height * 4.)).abs() < 1.);
    });
    for (offset, visible) in [(-900., 0), (0., 1)] {
        editor.update(cx, |state, cx| state.set_scroll_y_f64(offset, cx));
        draw(cx, "");
        draw(cx, "");
        view.read_with(cx, |app, _| assert_eq!(app.insets.counts(), (1, visible)));
    }
    view.downgrade()
        .update_in(cx, |app, window, cx| {
            app.close(app.active, window, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app.insets.counts().0
        == 0
        && output(app, "disposed"));
    println!(
        "Verified inline webview geometry, native messaging, scroll visibility and editor disposal."
    );
}
