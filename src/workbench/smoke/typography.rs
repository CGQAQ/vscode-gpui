//! Exercise the same editor through settings, commands and extension API updates.
use super::*;
use document::LineNumbers;
use gpui::AsyncApp;
use gpui_kit::component::input::{GutterColumn, InputHitArea};

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .is_loaded("gpui-test.editor-options"));
    let (editor, version) = view.read_with(cx, |a, _| {
        let doc = a.tabs[a.active].doc().unwrap();
        (doc.editor.clone(), doc.version)
    });
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |a, w, cx| a.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let verify = |cx: &mut AsyncApp, name: &str, height: f32, mode: LineNumbers| {
        draw(cx, "");
        draw(cx, name);
        view.read_with(cx, |a, cx| {
            let doc = a.tabs[a.active].doc().unwrap();
            assert_eq!(doc.editor, editor);
            assert_eq!(doc.version, version);
            assert!(!doc.dirty());
            assert_eq!(doc.line_numbers, mode);
            let s = editor.read(cx);
            assert_eq!(s.line_height(), Some(px(height)));
            s.line_number_width()
        })
    };
    verify(cx, "type-default", 20., LineNumbers::On);
    view.update(cx, |a, cx| {
        a.set_preference(true, "editor.fontSize", json!(16), cx);
        a.set_preference(true, "editor.lineHeight", json!(1.5), cx);
        a.set_preference(true, "editor.lineNumbers", json!("relative"), cx);
    });
    for _ in 0..3 {
        key(cx, "down");
    }
    let shown = verify(cx, "type-relative", 24., LineNumbers::Relative);
    assert_eq!(editor.read_with(cx, |s, _| s.cursor_position().line), 3);
    view.read_with(cx,|a,_| a.send(json!({"type":"command","id":"test.options","args":[{"lineNumbers":3},"editor.action.fontZoomIn"]})));
    wait_until!(view, cx, |a: &Workbench, _: &App| a.editor_zoom == 1
        && a.tabs[a.active].doc().unwrap().line_numbers
            == LineNumbers::Interval);
    view.update(cx, |a, _| a.toast = None);
    verify(cx, "type-interval", 26., LineNumbers::Interval);
    command(cx, "editor.action.fontZoomOut");
    verify(cx, "", 24., LineNumbers::Interval);
    command(cx, "editor.action.fontZoomIn");
    command(cx, "editor.action.fontZoomReset");
    view.update(cx, |a, cx| {
        // Notes have no debugger.
        a.set_preference(true, "debug.allowBreakpointsEverywhere", json!(true), cx);
        a.set_preference(true, "editor.lineNumbers", json!("off"), cx)
    });
    let hidden = verify(cx, "type-off", 24., LineNumbers::Off);
    assert!(hidden < shown);
    // Hit a real icon cell to ensure turning labels off didn't also disable breakpoints.
    let point = editor.read_with(cx, |s, _| {
        let bounds = s.row_bounds(2).unwrap();
        (0..f32::from(hidden) as usize)
            .find_map(|x| {
                let point = gpui::point(bounds.left() + px(x as f32), bounds.top() + px(10.));
                matches!(
                    s.hit_test(point)?.area,
                    InputHitArea::Gutter {
                        column: Some(GutterColumn::Icons),
                        ..
                    }
                )
                .then_some(point)
            })
            .unwrap()
    });
    click(cx, f32::from(point.x) + 3., f32::from(point.y));
    wait_until!(view, cx, |a: &Workbench, _: &App| a
        .debug
        .points
        .iter()
        .any(|b| b.line == 3));
    draw(cx, "type-breakpoint");
    view.update(cx, |a, cx| {
        a.set_preference(
            true,
            "[plaintext]",
            json!({"editor.fontSize":18, "editor.lineHeight":28,"editor.lineNumbers":"on"}),
            cx,
        );
    });
    verify(cx, "type-language", 28., LineNumbers::On);
    println!(
        "Verified live editor typography, user commands, extension zoom and options, scoped overrides and breakpoint clicks with line numbers off."
    );
}
