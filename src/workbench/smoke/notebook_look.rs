//! How cells look and what a mouse does with them: buttons, times of runs,
//! frames, dragging. The keyboard in outputs, and keys for pages.
use super::*;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    point, px,
};

fn encoded(text: &str) -> String {
    base64::Engine::encode(&base64::prelude::BASE64_STANDARD, text)
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-look");
    fs::create_dir_all(&base).unwrap();
    let lines: String = (1..=80).map(|line| format!("line {line}\n")).collect();
    let shows = |mime: &str, text: &str| json!([[{"mime": mime, "base64": encoded(text)}]]);
    let mut cells = vec![
        json!({"language": "markdown", "text": "# One\nText"}),
        json!({"language": "plaintext", "text": "alpha"}),
        json!({"language": "plaintext", "text": "wait"}),
        json!({"language": "markdown", "text": "## Two"}),
        json!({"language": "plaintext", "text": "fail"}),
        json!({"language": "plaintext", "text": "page",
            "outputs": shows("text/html", "<input id=box><p>A page</p>")}),
        json!({"language": "plaintext", "text": "print", "outputs": shows("text/plain", &lines)}),
        json!({"language": "plaintext", "text": lines}),
    ];
    let more =
        (1..=12).map(|cell| json!({"language": "plaintext", "text": format!("more {cell}")}));
    cells.extend(more);
    fs::write(
        base.join("look.gpnb"),
        json!({ "cells": cells }).to_string(),
    )
    .unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/notebook-look-fixture"),
        ],
    }
}

fn book(app: &Workbench) -> &notebook::Notebook {
    let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
        panic!("No notebook is in front");
    };
    book
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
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
    let base = workspace::canonicalize(root.with_file_name("notebook-look")).unwrap();
    let path = base.join("look.gpnb");
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
            draw(cx, "");
        }
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let state = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.notebook_state(w, cx).unwrap())
            .unwrap()
    };
    let texts = |cx: &mut AsyncApp| {
        let sketch = view.read_with(cx, |app, _| book(app).sketch());
        let lines = sketch.iter().map(|line| {
            let line = line.split(" =").next().unwrap();
            line.replace("code ", "").replace("md ", "")
        });
        lines.collect::<Vec<_>>()
    };
    let focus = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).selection.focus);
    let select = |cx: &mut AsyncApp, index: usize| {
        run(cx, "notebook.focusTop");
        for _ in 0..index {
            run(cx, "notebook.focusNextEditor");
        }
        press(cx, &["escape"]);
        assert_eq!(focus(cx), index);
    };
    let mouse = |cx: &mut AsyncApp, input: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(input, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let left = MouseButton::Left;
    let go = |cx: &mut AsyncApp, position, is_down: bool, modifiers| {
        mouse(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: is_down.then_some(left),
                modifiers,
            }),
        );
    };
    let down = |cx: &mut AsyncApp, position| {
        mouse(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                button: left,
                click_count: 1,
                ..Default::default()
            }),
        );
    };
    let up = |cx: &mut AsyncApp, position, modifiers| {
        mouse(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button: left,
                click_count: 1,
                modifiers,
            }),
        );
    };
    let none = Modifiers::default();
    let place = |cx: &mut AsyncApp, index: usize| {
        draw(cx, "");
        view.read_with(cx, |app, _| book(app).place_of(index).unwrap())
    };
    // The last button in the heading of a cell deletes it.
    let bin = |cx: &mut AsyncApp, index: usize| {
        let place = place(cx, index);
        point(place.right() - px(24.), place.top() + px(16.))
    };
    let ran = |app: &Workbench, index: usize, verbose: bool| {
        book(app).run_of(index, verbose).unwrap_or_default()
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.notebook-look"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    let count = texts(cx).len();

    // Only the selected cell has its buttons. With another setting, the one
    // under the mouse has them too.
    press(cx, &["down"]);
    let at = bin(cx, 2);
    go(cx, at, false, none);
    draw(cx, "notebook-look");
    down(cx, at);
    up(cx, at, none);
    assert_eq!((texts(cx).len(), focus(cx)), (count, 2));
    set(cx, "notebook.cellToolbarVisibility", json!("hover"));
    let at = bin(cx, 1);
    go(cx, at, false, none);
    draw(cx, "notebook-look-hover");
    down(cx, at);
    up(cx, at, none);
    assert_eq!(texts(cx).len(), count - 1);
    assert_eq!(texts(cx)[1], "> wait");
    press(cx, &["cmd-z"]);
    assert_eq!(texts(cx).len(), count);
    set(cx, "notebook.cellToolbarVisibility", json!("click"));

    // Two kernels fit, so one has to be chosen. The headings say how the runs
    // go and how long they take.
    run(cx, "notebook.selectKernel");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && app.choices.len() == 2);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let slow = app.choices.iter().position(|row| row.title == "Slow Text");
            app.choose(slow.unwrap(), w, cx);
        })
        .unwrap();
    let named = |app: &Workbench| {
        let kernel = &book(app).kernel;
        kernel.selected && kernel.label.as_deref() == Some("Slow Text")
    };
    wait_for!(|app: &Workbench, _: &App| named(app));
    select(cx, 4);
    press(cx, &["ctrl-enter"]);
    wait_for!(|app: &Workbench, _: &App| ran(app, 4, false).starts_with("Failed 0."));
    select(cx, 1);
    press(cx, &["shift-enter"]);
    wait_for!(|app: &Workbench, _: &App| ran(app, 1, false).starts_with("Done 0."));
    wait_for!(|app: &Workbench, _: &App| !book(app).kernel.busy);
    press(cx, &["ctrl-enter"]);
    wait_for!(|app: &Workbench, _: &App| ran(app, 2, false).starts_with("Running 0."));
    wait_for!(|app: &Workbench, _: &App| ran(app, 2, false).starts_with("Running 1."));
    draw(cx, "notebook-look-running");
    assert!(view.read_with(cx, |app, _| book(app).is_ticking()));
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command","id":"look.finish","args":[]}));
    });
    wait_for!(|app: &Workbench, _: &App| ran(app, 2, false).starts_with("Done "));
    wait_for!(|app: &Workbench, _: &App| !book(app).is_ticking());
    let told = view.read_with(cx, |app, _| ran(app, 2, true));
    assert!(told.starts_with("Done Last Execution: "), "{told}");
    assert!(told.contains(", Duration: "), "{told}");
    set(cx, "notebook.cellExecutionTimeVerbosity", json!("verbose"));
    set(cx, "notebook.cellFocusIndicator", json!("border"));
    set(cx, "notebook.compactView", json!(false));
    set(cx, "notebook.showFoldingControls", json!("always"));
    draw(cx, "notebook-look-frames");
    set(cx, "notebook.showFoldingControls", json!("never"));
    set(cx, "notebook.showCellStatusBar", json!("hidden"));
    draw(cx, "notebook-look-hidden");
    for (name, value) in [
        ("notebook.showCellStatusBar", json!("visible")),
        ("notebook.cellFocusIndicator", json!("gutter")),
        ("notebook.compactView", json!(true)),
        ("notebook.showFoldingControls", json!("mouseover")),
    ] {
        set(cx, name, value);
    }

    // Drag a cell below another one, and a copy above the first.
    let order = |cx: &mut AsyncApp| {
        let texts = texts(cx).into_iter().take(6);
        let texts = texts.map(|mut text| text.split_off(2));
        texts.collect::<Vec<_>>()
    };
    let first = ["# One", "alpha", "wait", "## Two", "fail", "page"];
    run(cx, "notebook.focusTop");
    assert_eq!(order(cx), first);
    let drag = |cx: &mut AsyncApp, from: usize, to: usize, below: bool, modifiers, picture| {
        let from = place(cx, from);
        let from = point(from.center().x, from.top() + px(16.));
        down(cx, from);
        go(cx, point(from.x + px(8.), from.y), true, modifiers);
        let to = place(cx, to);
        let to = match below {
            true => point(to.center().x, to.bottom() - px(6.)),
            false => point(to.center().x, to.top() + px(6.)),
        };
        go(cx, to, true, modifiers);
        draw(cx, picture);
        up(cx, to, modifiers);
    };
    drag(cx, 1, 3, true, none, "notebook-look-drag");
    assert_eq!(
        order(cx),
        ["# One", "wait", "## Two", "alpha", "fail", "page"]
    );
    assert_eq!(focus(cx), 3);
    press(cx, &["cmd-z"]);
    let copy = match cfg!(target_os = "macos") {
        true => Modifiers::alt(),
        false => Modifiers::control(),
    };
    drag(cx, 2, 0, false, copy, "");
    assert_eq!(
        order(cx),
        ["wait", "# One", "alpha", "wait", "## Two", "fail"]
    );
    press(cx, &["cmd-z"]);
    set(cx, "notebook.dragAndDropEnabled", json!(false));
    drag(cx, 1, 3, true, none, "");
    assert_eq!(order(cx), first);

    // A page further in the list, and in a text that is longer.
    run(cx, "notebook.focusTop");
    press(cx, &["pagedown"]);
    let there = focus(cx);
    assert!(there > 2, "{there}");
    press(
        cx,
        &["pagedown", "pagedown", "pagedown", "pagedown", "pagedown"],
    );
    let end = focus(cx);
    assert!(end > there, "{end}");
    draw(cx, "notebook-look-paged");
    press(
        cx,
        &[
            "pageup", "pageup", "pageup", "pageup", "pageup", "pageup", "pageup",
        ],
    );
    assert_eq!(focus(cx), 0);
    select(cx, 7);
    press(cx, &["enter"]);
    let lines = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let cell = app.focused_cell().unwrap().read(cx);
            let (range, _) = document::selections(cell);
            (range.0.line, range.1.line)
        })
    };
    press(cx, &["cmd-home", "pagedown"]);
    let (page, _) = lines(cx);
    assert!((10..60).contains(&page), "{page}");
    press(cx, &["shift-pagedown"]);
    let (start, end) = lines(cx);
    assert_eq!(start.min(end), page);
    assert!(start.max(end) > page, "{start} {end}");
    press(cx, &["right", "pageup", "pageup", "pageup"]);
    assert_eq!(lines(cx), (0, 0));

    // The keyboard goes into outputs, scrolls there, and comes back.
    let mac = cfg!(target_os = "macos");
    let into = if mac {
        "ctrl-cmd-down"
    } else {
        "cmd-shift-down"
    };
    let next = if mac { "ctrl-cmd-down" } else { "cmd-down" };
    let out = if mac { "ctrl-cmd-up" } else { "cmd-shift-up" };
    press(cx, &["escape", "up", "cmd-k", "y"]);
    assert_eq!(focus(cx), 6);
    press(cx, &[into]);
    assert!(state(cx).in_output && !state(cx).list);
    let offset = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).output_offset(6));
    // An output shows its last lines at first.
    let end = offset(cx);
    press(cx, &["home"]);
    assert_eq!(offset(cx), 0.);
    press(cx, &["down", "down"]);
    let two = offset(cx);
    assert!(two < 0., "{two}");
    press(cx, &["pagedown"]);
    let page = offset(cx);
    assert!((end..two).contains(&page), "{end} {page} {two}");
    draw(cx, "notebook-look-output");
    press(cx, &["end"]);
    assert_eq!(offset(cx), end);
    press(cx, &["escape"]);
    assert!(state(cx).list);
    press(cx, &[into, out]);
    assert!(state(cx).text);
    assert_eq!(focus(cx), 6);
    press(cx, &[into, next]);
    assert!(state(cx).text);
    assert_eq!(focus(cx), 7);

    // A web page has the keyboard for itself, but gives some keys away.
    press(cx, &["escape", "up", "up"]);
    assert_eq!(focus(cx), 5);
    wait_for!(|app: &Workbench, _: &App| {
        book(app).parts_of(5, app)[0].starts_with("page text/html shown")
    });
    press(cx, &[into]);
    assert!(state(cx).in_output);
    let send = |cx: &mut AsyncApp, name: &str| {
        let script = format!(
            "document.querySelector('#box') && !dispatchEvent(new KeyboardEvent('keydown', {{key: '{name}', cancelable: true}}))"
        );
        let (tx, rx) = std::sync::mpsc::channel();
        view.read_with(cx, |app, _| book(app).ask_page(5, &script, tx));
        rx
    };
    let mut left = false;
    for _ in 0..200 {
        let answer = send(cx, "Escape");
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        draw(cx, "");
        if answer.try_recv().is_ok_and(|text| text == "true") {
            left = true;
            break;
        }
    }
    assert!(left, "The page did not get the key");
    for _ in 0..240 {
        if state(cx).list {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    assert!(state(cx).list);

    // The notebook has the same kernel when it opens again.
    press(cx, &["cmd-s"]);
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    run(cx, "close");
    assert!(view.read_with(cx, |app, _| app.notebook_index(&path).is_none()));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(
        |app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active) && named(app)
    );
    println!(
        "Verified the look of cells: buttons, times of runs, frames, dragging, keys for pages, the keyboard in outputs, and the kernel after opening again."
    );
}
