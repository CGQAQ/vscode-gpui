//! Count the actual painted space/tab marks in a captured native editor row.
use super::*;
use gpui::AsyncApp;

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("gpui-test.editor-options"));
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let (editor, version) = view.update(cx, |a, cx| {
        a.set_preference(
            true,
            "editor.rulers",
            json!([28,{"column":52,"color":"#ff7700"}]),
            cx,
        );
        a.set_preference(
            true,
            "workbench.colorCustomizations",
            json!({
                "editorWhitespace.foreground":"#ff00ff", "editorRuler.foreground":"#00ff00"
            }),
            cx,
        );
        a.set_preference(true, "editor.fontSize", json!(16), cx);
        a.set_preference(true, "editor.renderWhitespace", json!("selection"), cx);
        let doc = a.tabs[a.active].doc().unwrap();
        (doc.editor.clone(), doc.version)
    });
    let capture = |cx: &mut AsyncApp, id: &str, expected: usize| {
        draw(cx, "");
        draw(cx, id);
        let row = editor.read_with(cx, |s, _| s.row_bounds(0).unwrap());
        let image = image::open(format!("target/smoke/{id}.png"))
            .unwrap()
            .into_rgb8();
        let scale = image.width() as f32 / 1180.;
        let coord = |p: gpui::Pixels| (f32::from(p) * scale).round() as u32;
        let mut green = None;
        let mut orange = None;
        let mut marks = 0;
        let mut inside = false;
        for x in coord(row.left())..coord(row.right()).min(image.width()) {
            let mut found = false;
            for y in coord(row.top())..coord(row.bottom()) {
                let [r, g, b] = image.get_pixel(x, y).0;
                if g > 200 && r < 80 && b < 80 {
                    green.get_or_insert(x);
                }
                if r > 200 && (70..165).contains(&g) && b < 80 {
                    orange.get_or_insert(x);
                }
                if r > 160 && b > 160 && g < 115 {
                    found = true;
                }
            }
            if found && !inside {
                marks += 1;
            }
            inside = found;
        }
        assert_eq!(marks, expected, "{id}");
        (
            green.unwrap() as f32 / scale,
            orange.unwrap() as f32 / scale,
        )
    };
    let initial = capture(cx, "guides-empty", 0);
    view.update(cx, |_, cx| {
        editor.update(cx, |s, cx| {
            s.set_selected_range(0..2, cx);
            s.add_selection(5..6, cx);
        })
    });
    capture(cx, "guides-selection", 3);
    command(cx, "editor.action.renderWhitespace.boundary");
    capture(cx, "guides-boundary", 8);
    command(cx, "editor.action.renderWhitespace.trailing");
    capture(cx, "guides-trailing", 4);
    command(cx, "editor.action.toggleRenderWhitespace");
    capture(cx, "guides-off", 0);
    view.read_with(cx,|a,_|a.send(json!({"type":"command","id":"test.options","args":[null,"editor.action.toggleRenderWhitespace"]})));
    wait_until!(
        view,
        cx,
        |a: &Workbench, _: &App| a.settings.workspace["editor.renderWhitespace"] == "all"
    );
    view.update(cx, |a, _| a.toast = None);
    capture(cx, "guides-all", 10);
    view.update(cx, |_, cx| {
        editor.update(cx, |s, cx| {
            s.set_scroll_offset(gpui::point(px(-65.), px(0.)), cx)
        })
    });
    draw(cx, "");
    draw(cx, "guides-scroll");
    // The first line may be partially off screen. Check both clipped rulers.
    let shift = editor.read_with(cx, |s, _| f32::from(s.scroll_offset().x));
    assert!(shift < -30.);
    command(cx, "editor.action.renderWhitespace.none");
    let scrolled = capture(cx, "guides-scrolled-rulers", 0);
    assert!((scrolled.0 - initial.0 - shift).abs() < 1.);
    assert!((scrolled.1 - initial.1 - shift).abs() < 1.);
    command(cx, "wrap");
    command(cx, "editor.action.renderWhitespace.all");
    command(cx, "editor.action.fontZoomIn");
    let zoomed = capture(cx, "guides-wrapped", 10);
    assert!(zoomed.1 - zoomed.0 > initial.1 - initial.0);
    view.read_with(cx, |a, cx| {
        let doc = a.tabs[a.active].doc().unwrap();
        assert_eq!(doc.version, version);
        assert!(!doc.dirty());
        assert_eq!(editor.read(cx).selections().len(), 2);
        assert!(editor.read(cx).display_map().display_row_count() > 6);
    });
    println!(
        "Verified all five whitespace modes and ruler pixels under multi-selection, scroll, zoom and wrapping."
    );
}
