//! Cells that are taller than the page: their height, the cursor, the wheel,
//! searching, and lines that go on in the next row.
use super::*;
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, ScrollDelta, ScrollEvent, point,
};
use gpui_kit::component::input::RopeExt;

const LINES: usize = 120;

fn lines(name: &str, count: usize) -> String {
    let lines: Vec<_> = (1..=count).map(|n| format!("{name}{n} = {n}")).collect();
    lines.join("\n")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-tall");
    fs::create_dir_all(&base).unwrap();
    let cell = |language: &str, text: String| json!({ "language": language, "text": text });
    let words = "words that go on ".repeat(40);
    let book = json!({ "cells": [
        cell("python", lines("x", LINES)),
        cell("python", format!("long = '{words}'")),
        cell("python", lines("y", LINES).replace("y70 ", "needle ")),
        cell("python", "small = 1".into()),
    ]});
    fs::write(base.join("tall.gpnb"), book.to_string()).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("examples/notebook-extension")],
    }
}

fn book(app: &Workbench) -> &notebook::Notebook {
    let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
        panic!("No notebook is in front");
    };
    book
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("notebook-tall")).unwrap();
    let path = base.join("tall.gpnb");
    let settle = |cx: &mut AsyncApp| (0..3).for_each(|_| draw(cx, ""));
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        settle(cx);
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        settle(cx);
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        settle(cx);
    };
    // The height of the page, the first and last row of a text on it, and
    // whether the text is drawn.
    let rows = |cx: &mut AsyncApp, index: usize| {
        view.read_with(cx, |app, cx| book(app).rows_on_page(index, cx))
    };
    // How far down on the page the cursor is.
    let cursor = |cx: &mut AsyncApp, index: usize| {
        view.read_with(cx, |app, cx| book(app).cursor_on_page(index, cx))
    };
    let is_seen = |cx: &mut AsyncApp, index: usize| {
        let (page, at) = (rows(cx, index).page, cursor(cx, index));
        assert!(at >= -0.5 && at < page, "{index}: {at} of {page}");
        at
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.text-notebook"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    settle(cx);

    // All lines have room, and what is beside the page isn't drawn.
    let first = rows(cx, 0);
    assert_eq!(first.count, LINES);
    assert!(first.page < first.height && first.drawn);
    assert!(!rows(cx, 2).drawn && !rows(cx, 3).drawn);

    // The page follows the cursor.
    run(cx, "notebook.focusTop");
    run(cx, "notebook.cell.edit");
    press(cx, "ctrl-end");
    let end = is_seen(cx, 0);
    assert!(end > first.page / 2., "{end}");
    draw(cx, "tall-cell-end");
    press(cx, "ctrl-home");
    assert!(is_seen(cx, 0) < first.page / 2.);
    let down = |cx: &mut AsyncApp| {
        let position = view.read_with(cx, |app, _| book(app).stands(0).unwrap()[0].center());
        let event = PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(point(0., -8.)),
            ..Default::default()
        });
        handle
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        settle(cx);
    };
    // The wheel moves the page, also above the text of a cell. The keys still
    // go to the text, and bring the page back.
    let before = cursor(cx, 0);
    for _ in 0..12 {
        down(cx);
    }
    assert!(cursor(cx, 0) < before - 1000.);
    press(cx, "a");
    is_seen(cx, 0);
    let text = view.read_with(cx, |app, cx| {
        let (editor, _) = book(app).code().next().unwrap();
        editor.read(cx).value().to_string()
    });
    assert!(text.starts_with("ax1 = 1\n"));

    // What the mouse selects beyond the page brings the page along.
    press(cx, "ctrl-home");
    let [page, _] = view.read_with(cx, |app, _| book(app).stands(0).unwrap());
    let mouse = |cx: &mut AsyncApp, event: PlatformInput| {
        handle
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        settle(cx);
    };
    let at = |down: f32| point(page.center().x, page.bottom() + px(down));
    let button = MouseButton::Left;
    let hold = |down| MouseMoveEvent {
        position: at(down),
        pressed_button: Some(button),
        ..Default::default()
    };
    mouse(cx, PlatformInput::MouseMove(hold(-60.)));
    let down = MouseDownEvent {
        button,
        position: at(-60.),
        click_count: 1,
        ..Default::default()
    };
    mouse(cx, PlatformInput::MouseDown(down));
    let row = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = book(app).code().next().unwrap().0.read(cx);
            state.text().offset_to_point(state.cursor()).row
        })
    };
    let mut last = row(cx);
    for step in 0..4 {
        mouse(cx, PlatformInput::MouseMove(hold(40. + step as f32)));
        let next = row(cx);
        assert!(next > last, "{next} after {last}");
        is_seen(cx, 0);
        last = next;
    }
    let up = MouseUpEvent {
        button,
        position: at(43.),
        click_count: 1,
        ..Default::default()
    };
    mouse(cx, PlatformInput::MouseUp(up));

    // A match in the middle of a long cell.
    press(cx, "cmd-f");
    for name in ["n", "e", "e", "d", "l", "e"] {
        press(cx, name);
    }
    wait_for!(|app: &Workbench, cx: &App| book(app).found(cx).contains("of 1"));
    press(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        let at = book(app).cursor_on_page(2, cx);
        at > 0. && at < book(app).rows_on_page(2, cx).page
    });
    draw(cx, "tall-cell-find");
    press(cx, "escape");

    // What asks for a line gets it where it wants it.
    let reveal = |cx: &mut AsyncApp, line: usize, kind: u8| {
        view.update(cx, |app, cx| {
            let editor = book(app).code().nth(2).unwrap().0.clone();
            let at = Pos { line, character: 0 };
            Workbench::reveal_editor(&editor, at, at, kind, cx);
            cx.notify();
        });
        settle(cx);
        view.read_with(cx, |app, cx| book(app).line_on_page(2, line, cx))
    };
    let at = reveal(cx, 90, 3);
    assert!(at.abs() < 1., "{at}");
    let line = reveal(cx, 91, 3) + reveal(cx, 92, 0);
    assert!(line > 10. && line < 40., "{line}");
    let page = rows(cx, 2).page;
    let at = reveal(cx, 20, 2);
    assert!((at - page / 2.).abs() < 40., "{at} of {page}");

    // Long lines go on in the next row if the setting or the command says so.
    // Otherwise there is room for a scroll bar below them.
    assert_eq!(rows(cx, 1).count, 2);
    set(cx, "editor.wordWrap", json!("on"));
    let wrapped = rows(cx, 1).count;
    assert!(wrapped > 3, "{wrapped}");
    set(cx, "editor.wordWrap", json!("wordWrapColumn"));
    set(cx, "editor.wordWrapColumn", json!(40));
    let narrow = rows(cx, 1).count;
    assert!(narrow > wrapped && narrow > 16, "{narrow}");
    run(cx, "notebook.focusTop");
    run(cx, "notebook.focusNextEditor");
    is_seen(cx, 1);
    draw(cx, "tall-cell-wrapped");
    run(cx, "wrap");
    assert_eq!(rows(cx, 1).count, 2);
    run(cx, "wrap");
    assert_eq!(rows(cx, 1).count, narrow);
    set(cx, "editor.wordWrap", json!("off"));
    assert_eq!(rows(cx, 1).count, 2);

    // Cells can have other settings than files, and one language, too.
    let usual = rows(cx, 1).line;
    let own = json!({ "editor.lineHeight": 40, "editor.wordWrap": "on" });
    set(cx, "notebook.editorOptionsCustomizations", own);
    set(cx, "[python]", json!({ "editor.lineHeight": 30 }));
    let custom = rows(cx, 1);
    assert_eq!((custom.line, custom.count), (40., wrapped));
    draw(cx, "tall-cell-settings");
    set(cx, "notebook.editorOptionsCustomizations", json!({}));
    let python = rows(cx, 1);
    assert_eq!((python.line, python.count), (30., 2));
    assert_ne!(usual, 30.);
    println!(
        "Verified tall cells: all lines, the cursor, the wheel, keys that bring the page back, selecting with the mouse, searching, long lines, and settings for cells."
    );
}
