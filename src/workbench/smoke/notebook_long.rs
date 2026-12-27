//! A notebook with many cells: only those near the page are laid out, and the
//! page goes where it should although nobody has seen the others yet.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp, PlatformInput, ScrollDelta, ScrollEvent, point};
use std::time::{Duration, Instant};

const CELLS: usize = 2000;

fn text(index: usize) -> String {
    match index % 4 {
        0 => format!("## Part {index}\n\nWords about it that nobody has laid out before."),
        // Taller than others, so that guesses are wrong.
        1 => (0..1 + index % 23)
            .map(|line| format!("value{line} = {index}\n"))
            .collect(),
        2 => format!("print('cell {index}')"),
        _ => format!("Between the parts\n\n- one\n- two\n\nNumber {index}."),
    }
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-long");
    fs::create_dir_all(&base).unwrap();
    let cell = |index: usize| {
        let language = match index % 4 {
            0 | 3 => "markdown",
            _ => "python",
        };
        json!({ "language": language, "text": text(index) })
    };
    let cells: Vec<_> = (0..CELLS).map(cell).collect();
    fs::write(
        base.join("long.gpnb"),
        json!({ "cells": cells }).to_string(),
    )
    .unwrap();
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
    let base = workspace::canonicalize(root.with_file_name("notebook-long")).unwrap();
    let path = base.join("long.gpnb");
    let settle = |cx: &mut AsyncApp| (0..4).for_each(|_| draw(cx, ""));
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
    // The page, and a cell in the window.
    let stands = |cx: &mut AsyncApp, index: usize| {
        view.read_with(cx, |app, _| book(app).stands(index).unwrap())
    };
    let is_seen = |cx: &mut AsyncApp, index: usize| {
        let [page, cell] = stands(cx, index);
        let laid = view.read_with(cx, |app, _| book(app).laid_cells().contains(&index));
        laid && cell.top() >= page.top() - px(1.) && cell.top() < page.bottom()
    };
    let shows = |cx: &mut AsyncApp, index: usize| {
        let place = stands(cx, index);
        assert!(is_seen(cx, index), "{index}: {place:?}");
    };
    let laid = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).laid_cells());
    let wheel = |cx: &mut AsyncApp, by: f32| {
        let position = view.read_with(cx, |app, _| book(app).page_bounds().center());
        let event = PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(by))),
            ..Default::default()
        });
        handle
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(cx, "");
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.text-notebook"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    settle(cx);

    // Only a few cells are laid out, and frames are quick.
    let first = laid(cx);
    assert!(first.contains(&0) && first.len() < 40, "{first:?}");
    draw(cx, "long-notebook-start");
    let start = Instant::now();
    (0..20).for_each(|_| {
        draw(cx, "");
    });
    let frame = start.elapsed() / 20;
    assert!(frame < Duration::from_secs(1), "A frame takes {frame:?}");

    // The wheel moves everything by the same distance, also where cells turn
    // out to have other heights.
    let mut last = 0;
    for _ in 0..80 {
        let [page, _] = stands(cx, 0);
        let there: Vec<_> = laid(cx);
        let seen = there.into_iter().find(|ix| {
            let [_, cell] = stands(cx, *ix);
            cell.top() > page.top() + px(130.)
        });
        let seen = seen.unwrap();
        let [_, before] = stands(cx, seen);
        wheel(cx, -120.);
        let [_, after] = stands(cx, seen);
        assert!(
            (before.top() - after.top() - px(120.)).abs() < px(1.),
            "{seen}: {before:?} {after:?}"
        );
        last = seen;
    }
    assert!(last > 40, "{last}");
    let few = laid(cx);
    assert!(few.len() < 40 && few.contains(&last), "{few:?}");
    for _ in 0..80 {
        wheel(cx, 130.);
    }
    let [page, cell] = stands(cx, 0);
    assert_eq!(cell.top(), page.top() + px(12.));

    // The last cell is at the end of the page, and the first one again at its
    // start.
    run(cx, "notebook.focusBottom");
    shows(cx, CELLS - 1);
    let [page, cell] = stands(cx, CELLS - 1);
    let below = page.bottom() - cell.bottom();
    assert!(below > px(-1.) && below < px(13.), "{below:?}");
    draw(cx, "long-notebook-end");
    // Up goes through cells that nobody has seen.
    for index in (CELLS - 9..CELLS - 1).rev() {
        press(cx, "up");
        shows(cx, index);
    }
    run(cx, "notebook.focusTop");
    shows(cx, 0);

    // A cell in the middle, by its line in the outline.
    let to = CELLS / 2;
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_entry_of_cell(to, w, cx);
        })
        .unwrap();
    settle(cx);
    shows(cx, to);
    draw(cx, "long-notebook-middle");
    let here = stands(cx, to)[1].top();

    // Typing is quick, too.
    run(cx, "notebook.cell.edit");
    let start = Instant::now();
    for name in ["a", "b", "c", "backspace", "backspace", "backspace"] {
        key(cx, name);
        draw(cx, "");
    }
    let each = start.elapsed() / 6;
    assert!(each < Duration::from_secs(1), "A key takes {each:?}");
    press(cx, "escape");

    // Searching goes to matches far away, in texts and formatted cells.
    press(cx, "cmd-f");
    for name in ["c", "e", "l", "l", "space", "1", "9", "0", "2"] {
        press(cx, name);
    }
    wait_for!(|app: &Workbench, cx: &App| book(app).found(cx).contains("of 1"));
    press(cx, "enter");
    settle(cx);
    shows(cx, 1902);
    draw(cx, "long-notebook-find");
    press(cx, "ctrl-a");
    for name in ["n", "u", "m", "b", "e", "r", "space", "4", "0", "3"] {
        press(cx, name);
    }
    wait_for!(|app: &Workbench, cx: &App| book(app).found(cx).contains("403"));
    press(cx, "enter");
    settle(cx);
    assert!(view.read_with(cx, |app, _| book(app).shows_match()));
    press(cx, "escape");

    // A new cell above the page moves nothing on it.
    let show = |cx: &mut AsyncApp, index: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_entry_of_cell(index, w, cx))
            .unwrap();
        settle(cx);
    };
    show(cx, to);
    let place = stands(cx, to)[1].top();
    assert!((place - here).abs() < px(1.), "{place:?} {here:?}");
    let mut book_now: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let cells = book_now["cells"].as_array_mut().unwrap();
    cells.insert(
        3,
        json!({ "language": "python", "text": "one = 1\ntwo = 2" }),
    );
    fs::write(&path, book_now.to_string()).unwrap();
    wait_for!(|app: &Workbench, _: &App| book(app).stands(CELLS).is_some());
    settle(cx);
    let place = stands(cx, to + 1)[1].top();
    assert!((place - here).abs() < px(1.), "{place:?} {here:?}");
    println!(
        "Verified a long notebook: only cells near the page, quick frames, the wheel, both ends, the outline, and searching far away."
    );
}
