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

pub(super) fn indentation(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let (editor, version) = view.update(cx, |a, cx| {
        for (key, value) in [
            ("editor.detectIndentation", json!(false)),
            ("editor.insertSpaces", json!(false)),
            ("editor.tabSize", json!(4)),
            ("editor.indentSize", json!(2)),
            (
                "workbench.colorCustomizations",
                json!({
                    "editorIndentGuide.background1":"#00ff00",
                    "editorIndentGuide.activeBackground1":"#ff00ff",
                    "editorIndentGuide.background2":"#ffff00",
                    "editorIndentGuide.activeBackground2":"#00ffff"
                }),
            ),
        ] {
            a.set_preference(true, key, value, cx);
        }
        let doc = a.tabs[a.active].doc().unwrap();
        let editor = doc.editor.clone();
        editor.update(cx, |s, cx| s.set_selected_range(1..1, cx));
        (editor, doc.version)
    });
    let capture = |cx: &mut AsyncApp, id: &str, expected: &[&str]| {
        draw(cx, "");
        draw(cx, id);
        let image = image::open(format!("target/smoke/{id}.png"))
            .unwrap()
            .into_rgb8();
        let scale = image.width() as f32 / 1180.;
        let coord = |p: gpui::Pixels| (f32::from(p) * scale).round() as u32;
        editor.read_with(cx, |s, _| {
            for (index, &wanted) in expected.iter().enumerate() {
                let row = s.row_bounds(index).unwrap();
                let y = coord(row.top() + s.line_height().unwrap() / 3.);
                let mut marks = String::new();
                let mut prev = ' ';
                for x in coord(row.left())..coord(row.right()).min(image.width()) {
                    let [r, g, b] = image.get_pixel(x, y).0;
                    let mark = match (r > 170, g > 170, b > 170) {
                        (false, true, false) if r < 90 && b < 90 => 'g',
                        (true, false, true) if g < 90 => 'm',
                        (true, true, false) if b < 90 => 'y',
                        (false, true, true) if r < 90 => 'c',
                        _ => ' ',
                    };
                    if mark != ' ' && mark != prev {
                        marks.push(mark);
                    }
                    prev = mark;
                }
                assert_eq!(marks, wanted, "{id} row {index}");
            }
        });
    };
    capture(
        cx,
        "indents-outer",
        &["", "m", "my", "my", "my", "m", "", "gy"],
    );
    view.update(cx, |_, cx| {
        editor.update(cx, |s, cx| s.set_selected_range(17..18, cx))
    });
    capture(
        cx,
        "indents-inner",
        &["", "g", "gc", "gc", "gc", "g", "", "gy"],
    );
    view.update(cx, |a, cx| {
        a.set_preference(
            true,
            "editor.guides.highlightActiveIndentation",
            json!(false),
            cx,
        )
    });
    capture(
        cx,
        "indents-plain",
        &["", "g", "gy", "gy", "gy", "g", "", "gy"],
    );
    view.update(cx, |a, cx| {
        a.set_preference(
            true,
            "editor.guides.highlightActiveIndentation",
            json!("always"),
            cx,
        );
        a.set_preference(true, "editor.tabSize", json!(2), cx);
    });
    capture(
        cx,
        "indents-tab",
        &["", "g", "gc", "gc", "g", "g", "", "gy"],
    );
    view.downgrade()
        .update_in(cx, |a, w, cx| a.command(&Cmd("wrap"), w, cx))
        .unwrap();
    capture(
        cx,
        "indents-wrap",
        &["", "g", "gc", "gc", "g", "g", "", "gy"],
    );
    view.update(cx, |a, cx| {
        a.set_preference(true, "editor.guides.indentation", json!(false), cx)
    });
    capture(cx, "indents-hidden", &[""; 8]);
    view.read_with(cx, |a, cx| {
        let doc = a.tabs[a.active].doc().unwrap();
        assert_eq!(doc.version, version);
        assert!(!doc.dirty());
        assert_eq!(editor.read(cx).selected_range(), 17..18);
        assert!(editor.read(cx).display_map().display_row_count() > 9);
    });
    println!(
        "Verified live indentation guide pixels, active scopes, blank rows, tab changes, wrapping and hiding without edits."
    );
}
