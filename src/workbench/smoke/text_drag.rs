//! Selected text that is dragged to other editors: in groups, halves, windows
//! and cells of notebooks.
use super::{editor_windows_probe::picture, *};
use crate::workbench::view::pointer::{place_in, target_in};
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, point, size,
};

const ONE: &str = "alpha beta gamma\nsecond line\n";

fn two() -> String {
    let rows = (1..=200).map(|row| format!("row {row}\n"));
    format!("start\nend here\n{}", rows.collect::<String>())
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("text-drag");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("one.txt"), ONE).unwrap();
    fs::write(base.join("two.txt"), two()).unwrap();
    fs::write(base.join("locked.txt"), "locked text\n").unwrap();
    fs::write(base.join("book.cells"), "first cell\n--\nsecond cell").unwrap();
    let extension = root.with_file_name("text-drag-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"text-drag","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"notebooks":[
            {"type":"cells","displayName":"Cells","selector":[{"filenamePattern":"*.cells"}]}
        ]}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { workspace, NotebookCellData, NotebookCellKind, NotebookData } = require('vscode');
exports.activate = context => context.subscriptions.push(
  workspace.registerNotebookSerializer('cells', {
    deserializeNotebook: bytes => new NotebookData(Buffer.from(bytes).toString().split('\n--\n')
      .map(text => new NotebookCellData(NotebookCellKind.Code, text, 'plaintext'))),
    serializeNotebook: data => Buffer.from(data.cells.map(cell => cell.value).join('\n--\n')),
  }));
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("one.txt").into()],
        extensions: vec![extension],
    }
}

fn mouse(cx: &mut AsyncApp, window: AnyWindowHandle, event: PlatformInput) {
    window
        .update(cx, |_, w, cx| {
            w.dispatch_event(event, cx);
        })
        .unwrap();
    picture(cx, window, "");
    picture(cx, window, "");
}

fn hover(cx: &mut AsyncApp, window: AnyWindowHandle, at: Point<Pixels>, modifiers: Modifiers) {
    let event = MouseMoveEvent {
        position: at,
        pressed_button: Some(MouseButton::Left),
        modifiers,
    };
    mouse(cx, window, PlatformInput::MouseMove(event));
}

fn take(cx: &mut AsyncApp, window: AnyWindowHandle, at: Point<Pixels>) {
    picture(cx, window, "");
    let event = MouseMoveEvent {
        position: at,
        ..Default::default()
    };
    mouse(cx, window, PlatformInput::MouseMove(event));
    let event = MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        click_count: 1,
        ..Default::default()
    };
    mouse(cx, window, PlatformInput::MouseDown(event));
    hover(cx, window, at + point(px(6.), px(0.)), Modifiers::default());
}

fn release(cx: &mut AsyncApp, window: AnyWindowHandle, at: Point<Pixels>, modifiers: Modifiers) {
    let event = MouseUpEvent {
        button: MouseButton::Left,
        position: at,
        modifiers,
        click_count: 1,
    };
    mouse(cx, window, PlatformInput::MouseUp(event));
}

type Editor = Entity<EditorState>;

fn select(cx: &mut AsyncApp, editor: &Editor, text: &str) {
    editor.update(cx, |state, cx| {
        let at = state.text().to_string().find(text).unwrap();
        state.set_selections(vec![(at..at + text.len(), false)], cx);
    });
}

fn selected(cx: &AsyncApp, editor: &Editor) -> String {
    editor.read_with(cx, |state, _| {
        let (range, _) = state.selections().remove(0);
        state.text().slice(range).to_string()
    })
}

fn value(cx: &AsyncApp, editor: &Editor) -> String {
    editor.read_with(cx, |state, _| state.text().to_string())
}

/// Where a text begins in an editor on the screen.
#[track_caller]
fn start(cx: &AsyncApp, editor: &Editor, text: &str) -> Point<Pixels> {
    let bounds = editor.read_with(cx, |state, _| {
        let at = state.text().to_string().find(text).unwrap();
        state.range_to_bounds(&(at..at))
    });
    let bounds = bounds.expect("the text is not on the screen");
    point(bounds.left() + px(1.), bounds.center().y)
}

/// The editor of a group, of whatever kind.
fn shown(app: &Workbench, group: usize) -> Editor {
    match &app.tabs[app.groups.showing(group).unwrap()] {
        Tab::Linked(view) => view.editor.clone(),
        tab => tab.editor().unwrap().clone(),
    }
}

fn cells(app: &Workbench) -> Vec<Editor> {
    let books = app.tabs.iter().filter_map(|tab| match tab {
        Tab::Notebook(book) => Some(book.code().map(|(editor, _)| editor.clone())),
        _ => None,
    });
    books.flatten().collect()
}

pub(super) async fn exercise(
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
    cx.update(answers::install);
    let base = workspace::canonicalize(root.with_file_name("text-drag")).unwrap();
    let main = view
        .downgrade()
        .update_in(cx, |_, w, _| w.window_handle())
        .unwrap();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&base.join(name), None, w, cx)
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let group = |cx: &mut AsyncApp, group| view.read_with(cx, |app, _| shown(app, group));
    let text = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| {
            app.text_at(&base.join(name)).unwrap().text.to_string()
        })
    };
    let undo = async |cx: &mut AsyncApp, title: &str| {
        let question = format!("Would you like to undo '{title}' across all files?");
        cx.update(|cx| answers::expect(cx, &question, "Undo in 2 Files"));
        key(cx, "cmd-z");
        let path = base.join("one.txt");
        wait_until!(view, cx, |app: &Workbench, cx: &App| {
            answers::done(cx) && app.text_at(&path).unwrap().text == ONE
        });
        draw(cx, "");
        draw(cx, "");
    };
    let none = Modifiers::default();
    let copy = if cfg!(target_os = "macos") {
        Modifiers::alt()
    } else {
        Modifiers::control()
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.text-drag"));

    // From one group to another one. A mark shows where the text goes.
    run(cx, "split");
    open(cx, "two.txt");
    run(cx, "group.previous");
    let (first, second) = (group(cx, 0), group(cx, 1));
    select(cx, &first, "beta ");
    draw(cx, "");
    let (from, to) = (start(cx, &first, "eta"), start(cx, &second, "end"));
    take(cx, main, from);
    hover(cx, main, to, none);
    draw(cx, "text-drag-over");
    let end = |cx: &mut AsyncApp| cx.update(|_| target_in(&second));
    assert_eq!(end(cx), Some(6));
    assert_eq!(cx.update(|_| target_in(&first)), None);
    release(cx, main, to, none);
    draw(cx, "text-drag-moved");
    assert_eq!(end(cx), None);
    assert_eq!(text(cx, "one.txt"), ONE.replace("beta ", ""));
    assert_eq!(text(cx, "two.txt"), two().replace("end", "beta end"));
    // The other editor has the keyboard and the text is selected there.
    view.read_with(cx, |app, _| {
        assert_eq!(app.groups.focused(), 1);
        assert!(app.active_path().unwrap().ends_with("two.txt"));
    });
    assert_eq!(selected(cx, &second), "beta ");
    let focused = main.update(cx, |_, w, cx| second.focus_handle(cx).is_focused(w));
    assert!(focused.unwrap());
    // One step takes it out of here and back into the other file.
    undo(cx, "Move Text").await;
    assert_eq!(text(cx, "one.txt"), ONE);
    assert_eq!(text(cx, "two.txt"), two());

    // Ctrl or Option leaves the text where it was.
    run(cx, "group.previous");
    select(cx, &first, "beta ");
    draw(cx, "");
    take(cx, main, from);
    hover(cx, main, to, copy);
    release(cx, main, to, copy);
    assert_eq!(text(cx, "one.txt"), ONE);
    assert_eq!(text(cx, "two.txt"), two().replace("end", "beta end"));
    key(cx, "cmd-z");
    draw(cx, "");
    assert_eq!(text(cx, "two.txt"), two());

    // Escape ends it. Beside the editors nothing happens.
    run(cx, "group.previous");
    select(cx, &first, "beta ");
    draw(cx, "");
    take(cx, main, from);
    hover(cx, main, to, none);
    key(cx, "escape");
    assert_eq!(end(cx), None);
    release(cx, main, to, none);
    take(cx, main, from);
    let beside = point(px(150.), px(400.));
    hover(cx, main, beside, none);
    release(cx, main, beside, none);
    assert_eq!(text(cx, "one.txt"), ONE);
    assert_eq!(text(cx, "two.txt"), two());

    // The other editor scrolls while the mouse is near its lower edge.
    let scroll = |cx: &App| -second.read(cx).scroll_y_f64();
    let low = second.read_with(cx, |state, _| {
        let view = state.input_bounds();
        point(view.center().x, view.bottom() - px(4.))
    });
    take(cx, main, from);
    hover(cx, main, low, none);
    wait_for!(|_: &Workbench, cx: &App| scroll(cx) > 100.);
    draw(cx, "text-drag-scrolls");
    key(cx, "escape");
    release(cx, main, low, none);
    assert_eq!(text(cx, "two.txt"), two());

    // A file that can't be edited takes nothing.
    view.update(cx, |app, cx| {
        let locked = json!({"locked.txt": true});
        app.write_preference(false, "files.readonlyInclude", locked, cx)
            .unwrap();
        app.apply_settings(cx);
    });
    run(cx, "group.next");
    open(cx, "locked.txt");
    wait_for!(|app: &Workbench, _: &App| {
        app.readonly_reason(&base.join("locked.txt")).is_some()
    });
    draw(cx, "");
    let locked = group(cx, 1);
    let to = start(cx, &locked, "text");
    run(cx, "group.previous");
    select(cx, &first, "beta ");
    draw(cx, "");
    take(cx, main, from);
    hover(cx, main, to, none);
    draw(cx, "text-drag-refused");
    assert_eq!(cx.update(|_| target_in(&locked)), None);
    release(cx, main, to, none);
    assert_eq!(text(cx, "one.txt"), ONE);
    assert_eq!(text(cx, "locked.txt"), "locked text\n");
    run(cx, "group.next");
    run(cx, "close");

    // Two views of one file: the text moves as inside of one editor.
    open(cx, "one.txt");
    run(cx, "group.previous");
    let (first, second) = (group(cx, 0), group(cx, 1));
    assert_ne!(first, second);
    select(cx, &first, "alpha ");
    draw(cx, "");
    let (from, to) = (start(cx, &first, "lpha"), start(cx, &second, "gamma"));
    take(cx, main, from);
    hover(cx, main, to, none);
    release(cx, main, to, none);
    draw(cx, "text-drag-views");
    let moved = ONE.replace("alpha beta", "beta alpha");
    assert_eq!(text(cx, "one.txt"), moved);
    assert_eq!(view.read_with(cx, |app, _| app.groups.focused()), 1);
    let now = group(cx, 1);
    assert_eq!(selected(cx, &now), "alpha ");
    key(cx, "cmd-z");
    draw(cx, "");
    assert_eq!(text(cx, "one.txt"), ONE);
    run(cx, "close");

    // The same between the halves of an editor.
    run(cx, "group.previous");
    open(cx, "one.txt");
    run(cx, halves::SPLIT);
    let half = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let other = app.other_half(app.active).unwrap().0.clone();
            (app.tabs[app.active].editor().unwrap().clone(), other)
        })
    };
    let (own, other) = half(cx);
    select(cx, &own, "alpha ");
    draw(cx, "");
    draw(cx, "");
    let (from, to) = (start(cx, &own, "lpha"), start(cx, &other, "second"));
    take(cx, main, from);
    hover(cx, main, to, none);
    draw(cx, "text-drag-halves");
    assert_eq!(cx.update(|_| target_in(&other)), Some(17));
    release(cx, main, to, none);
    assert_eq!(text(cx, "one.txt"), "beta gamma\nalpha second line\n");
    let (own, _) = half(cx);
    assert_eq!(selected(cx, &own), "alpha ");
    key(cx, "cmd-z");
    draw(cx, "");
    assert_eq!(text(cx, "one.txt"), ONE);
    run(cx, halves::JOIN);

    // Cells of a notebook give and take text.
    run(cx, "group.next");
    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| cells(app).len() == 2);
    draw(cx, "");
    draw(cx, "");
    // A cell gets another editor when a step in several files changes it.
    let last = |cx: &mut AsyncApp| view.read_with(cx, |app, _| cells(app).remove(1));
    run(cx, "group.previous");
    let first = group(cx, 0);
    select(cx, &first, "beta ");
    draw(cx, "");
    let cell = last(cx);
    let (from, to) = (start(cx, &first, "eta"), start(cx, &cell, "cell"));
    take(cx, main, from);
    hover(cx, main, to, none);
    draw(cx, "text-drag-cell");
    assert_eq!(cx.update(|_| target_in(&cell)), Some(7));
    release(cx, main, to, none);
    draw(cx, "text-drag-cell-moved");
    let cell = last(cx);
    assert_eq!(value(cx, &cell), "second beta cell");
    assert_eq!(selected(cx, &cell), "beta ");
    assert_eq!(text(cx, "one.txt"), ONE.replace("beta ", ""));
    undo(cx, "Move Text").await;
    let cell = last(cx);
    assert_eq!(value(cx, &cell), "second cell");
    assert_eq!(text(cx, "one.txt"), ONE);
    select(cx, &cell, "second ");
    draw(cx, "");
    let (from, to) = (start(cx, &cell, "econd"), start(cx, &first, "gamma"));
    take(cx, main, from);
    hover(cx, main, to, none);
    release(cx, main, to, none);
    draw(cx, "");
    let cell = last(cx);
    assert_eq!(value(cx, &cell), "cell");
    assert_eq!(text(cx, "one.txt"), ONE.replace("gamma", "second gamma"));
    undo(cx, "Move Text").await;
    let cell = last(cx);
    assert_eq!(value(cx, &cell), "second cell");

    // A window of its own beside the main one takes text and gives it back.
    main.update(cx, |_, w, _| w.resize(size(px(700.), px(520.))))
        .unwrap();
    run(cx, "group.next");
    run(cx, "close");
    open(cx, "two.txt");
    let edge = main.update(cx, |_, w, _| w.viewport_size().width).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.drop_between_windows(&[app.active], point(edge + px(130.), px(40.)), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    picture(cx, window, "");
    picture(cx, window, "");
    // Files open in the window that was used last.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.turn_home(w, cx))
        .unwrap();
    open(cx, "one.txt");
    let first = view.read_with(cx, |app, _| app.tabs[app.active].editor().unwrap().clone());
    select(cx, &first, "beta ");
    draw(cx, "");
    // A place at the end of a line in the other window that is not over this one.
    let across = |cx: &mut AsyncApp, y: Pixels| {
        let room = main.update(cx, |_, w, _| w.viewport_size()).unwrap();
        let width = window
            .update(cx, |_, w, _| w.viewport_size().width)
            .unwrap();
        // The small map of the text is at the right edge.
        let steps = (8..60).map(|step| width - px(20. * step as f32));
        steps
            .map(|x| place_in(cx, window, point(x, y), main))
            .find(|at| !gpui::Bounds::new(Point::default(), room).contains(at))
            .expect("the windows lie on each other")
    };
    // The view is still scrolled, so take a row in the middle.
    let row = start(cx, &input, "row 12\n").y;
    let (from, to) = (start(cx, &first, "eta"), across(cx, row));
    take(cx, main, from);
    hover(cx, main, to, none);
    picture(cx, window, "text-drag-window");
    let end = two().find("row 12\n").unwrap() + 6;
    assert_eq!(cx.update(|_| target_in(&input)), Some(end));
    release(cx, main, to, none);
    let there = two().replace("row 12\n", "row 12beta \n");
    wait_for!(|_: &Workbench, cx: &App| *input.read(cx).text() == there);
    picture(cx, window, "text-drag-window-moved");
    assert_eq!(text(cx, "two.txt"), there);
    assert_eq!(text(cx, "one.txt"), ONE.replace("beta ", ""));
    assert_eq!(selected(cx, &input), "beta ");

    // Back into the main window, from the one that has the text now.
    let back = place_in(cx, main, start(cx, &first, "gamma"), window);
    let from = start(cx, &input, "eta ");
    take(cx, window, from);
    hover(cx, window, back, none);
    draw(cx, "text-drag-back");
    let target = cx.update(|_| target_in(&first));
    assert_eq!(target, Some(6));
    release(cx, window, back, none);
    wait_for!(|_: &Workbench, cx: &App| *input.read(cx).text() == two());
    assert_eq!(text(cx, "one.txt"), ONE);
    assert_eq!(selected(cx, &first), "beta ");

    println!(
        "Verified selected text that is dragged to another group, another half, a cell, a separate window and back, with copies, undo, Escape, scrolling and files that can't be edited."
    );
}
