//! Jupyter notebooks: opening, outputs, what can be done with them, saving,
//! and files that can't be read. The kernel is an extension that only prints.
use super::*;
use gpui::AsyncApp;

const COPY: &str = "notebook.cellOutput.copy";
const OPEN: &str = "notebook.cellOutput.openInTextEditor";

fn picture() -> String {
    let mut png = std::io::Cursor::new(Vec::new());
    let blue = image::RgbaImage::from_pixel(160, 60, image::Rgba([40, 110, 200, 255]));
    blue.write_to(&mut png, image::ImageFormat::Png).unwrap();
    base64::Engine::encode(&base64::prelude::BASE64_STANDARD, png.into_inner())
}

/// As the notebooks of other programs, with two spaces.
fn example() -> String {
    let lines: Vec<_> = (1..=60).map(|line| format!("line {line}\n")).collect();
    let code = |id: &str, count: Value, source: &str, outputs: Value| {
        json!({"cell_type": "code", "execution_count": count, "id": id, "metadata": {},
            "outputs": outputs, "source": source.split_inclusive('\n').collect::<Vec<_>>()})
    };
    let shows =
        |data: Value| json!([{"data": data, "metadata": {}, "output_type": "display_data"}]);
    let stream = |text: Value| json!([{"name": "stdout", "output_type": "stream", "text": text}]);
    let book = json!({
        "cells": [
            {"attachments": {"blue.png": {"image/png": picture()}}, "cell_type": "markdown",
                "id": "intro", "metadata": {},
                "source": ["# Results\n", "\n", "![blue](attachment:blue.png) and *text*"]},
            code("colors", json!(1), "colors", stream(json!([
                "\u{1b}[31mred\u{1b}[0m \u{1b}[1;32mgreen\u{1b}[0m \u{1b}[44mon blue\u{1b}[0m\n",
                "See https://example.com/docs."]))),
            code("long", json!(2), "long", stream(json!(lines))),
            code("failed", json!(3), "a = 1\nfail()", json!([{"ename": "ValueError",
                "evalue": "no such number", "output_type": "error", "traceback": [
                    "\u{1b}[31mValueError\u{1b}[39m   Traceback (most recent call last)",
                    "\u{1b}[36mCell\u{1b}[39m\u{1b}[36m \u{1b}[39m\u{1b}[32mIn[3]\u{1b}[39m\u{1b}[32m, line 2\u{1b}[39m\n\u{1b}[32m      1\u{1b}[39m a = 1\n\u{1b}[32m----> 2\u{1b}[39m fail()",
                    "\u{1b}[31mValueError\u{1b}[39m: no such number"]}])),
            code("picture", Value::Null, "picture", shows(json!({
                "image/png": picture(), "text/plain": ["<Figure>"]}))),
            code("table", json!(4), "table", shows(json!({
                "text/html": ["<table id=t><tr><td>cell</td></tr></table>\n",
                    "<script>t.dataset.ran = 1</script>"],
                "text/plain": ["cell"]}))),
            code("empty", Value::Null, "print one two", json!([])),
        ],
        "metadata": {"language_info": {"name": "python"}},
        "nbformat": 4, "nbformat_minor": 5
    });
    serde_json::to_string_pretty(&book).unwrap() + "\n"
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("jupyter");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("results.ipynb"), example()).unwrap();
    fs::write(base.join("broken.ipynb"), "{\"cells\": [").unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/jupyter-kernel-fixture"),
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
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("jupyter")).unwrap();
    let path = base.join("results.ipynb");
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
    let open = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| assert!(app.open_file(path, None, w, cx)))
            .unwrap();
        draw(cx, "");
    };
    let select = |cx: &mut AsyncApp, index: usize| {
        run(cx, "notebook.focusTop");
        for _ in 0..index {
            run(cx, "notebook.focusNextEditor");
        }
        draw(cx, "");
    };
    let parts = |cx: &mut AsyncApp, index: usize| {
        view.read_with(cx, |app, _| book(app).parts_of(index, app))
    };
    // Click a link or button of the output of a cell.
    let press = |cx: &mut AsyncApp, name: &str, index: usize| {
        let find = |cx: &mut AsyncApp| {
            draw(cx, "");
            draw(cx, "");
            let at = view.read_with(cx, |app, _| book(app).link_of(name, index));
            at.unwrap_or_else(|| panic!("{name} of {index} is not shown"))
                .center()
        };
        let below = f32::from(find(cx).y) - 400.;
        if below > 0. {
            view.read_with(cx, |app, _| book(app).roll(below));
        }
        let at = find(cx);
        click(cx, at.x.into(), at.y.into());
        draw(cx, "");
    };
    let copied = |cx: &mut AsyncApp| cx.update(|cx| clipboard::get(cx)?.text());
    let forget = |cx: &mut AsyncApp| {
        cx.update(|cx| clipboard::put(gpui::ClipboardItem::new_string("-".into()), cx));
    };
    let text = |app: &Workbench| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.map(|doc| doc.text.to_string())
    };

    // The file opens as a notebook without a detour through its text.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.jupyter-kernel-fixture"));
    let tabs = view.read_with(cx, |app, _| app.tabs.len());
    open(cx, &path);
    view.read_with(cx, |app, _| {
        assert!(app.awaits_notebooks() && app.index(&path).is_none());
    });
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), tabs + 1);
        assert!(!app.tabs[app.active].dirty());
    });
    // The only kernel counts its runs, so cells that never ran show it too.
    wait_for!(|app: &Workbench, _: &App| book(app).counts()
        == ["", "[1]", "[2]", "[3]", "[ ]", "[4]", "[ ]"]);
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| book(app).has_pictures(0));
    draw(cx, "jupyter-notebook");
    assert_eq!(
        parts(cx, 1),
        ["text: red green on blue\nSee https://example.com/docs."]
    );
    let long = parts(cx, 2).remove(0);
    assert!(long.starts_with("cut text: line 1\nline 2\n"), "{long}");
    assert!(
        long.ends_with("line 25\n...\nline 56\nline 57\nline 58\nline 59\nline 60"),
        "{long}"
    );

    // Ways to see all of a long output.
    select(cx, 2);
    draw(cx, "jupyter-long");
    press(cx, "scroll", 2);
    let long = parts(cx, 2).remove(0);
    assert!(long.starts_with("scrolls text: line 1\nline 2\n"), "{long}");
    draw(cx, "jupyter-scrolls");
    run(cx, OPEN);
    wait_for!(|app: &Workbench, _: &App| text(app).is_some_and(|text| text.contains("line 30\n")));
    run(cx, "close");
    open(cx, &path);

    // An error leads to its line, and can be short.
    select(cx, 3);
    draw(cx, "jupyter-error");
    let error = parts(cx, 3).remove(0);
    assert!(
        error.starts_with("error: ValueError   Traceback"),
        "{error}"
    );
    assert!(
        error.contains("---> 2 fail()\nValueError: no such number"),
        "{error}"
    );
    set(cx, "notebook.output.minimalErrorRendering", json!(true));
    draw(cx, "jupyter-short-error");
    press(cx, "origin", 3);
    view.read_with(cx, |app, cx| {
        let cell = app.focused_cell().unwrap().read(cx);
        let start = Pos {
            line: 1,
            character: 0,
        };
        assert_eq!(document::selections(cell).0, (start, start));
    });
    press(cx, "details", 3);
    draw(cx, "jupyter-details");
    set(cx, "notebook.output.minimalErrorRendering", json!(false));

    // Copies of the output, and not of the cell. Codes for colors stay, as in
    // VS Code.
    select(cx, 1);
    forget(cx);
    run(cx, COPY);
    for _ in 0..200 {
        if copied(cx).as_deref() != Some("-") {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    assert_eq!(
        copied(cx).as_deref(),
        Some(
            "\u{1b}[31mred\u{1b}[0m \u{1b}[1;32mgreen\u{1b}[0m \u{1b}[44mon blue\u{1b}[0m\nSee https://example.com/docs."
        )
    );
    select(cx, 4);
    assert_eq!(parts(cx, 4), ["picture 160x60, choices"]);
    draw(cx, "jupyter-picture");
    run(cx, COPY);
    let is_picture = |item: gpui::ClipboardItem| {
        let mut entries = item.entries().iter();
        entries.any(|entry| matches!(entry, gpui::ClipboardEntry::Image(_)))
    };
    let mut found = false;
    for _ in 0..200 {
        found = cx.update(|cx| clipboard::get(cx)).is_some_and(is_picture);
        if found {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    assert!(found, "The picture was not copied");

    // HTML is a page of its own, as tall as what it shows. Another form of
    // the output can be chosen.
    select(cx, 5);
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| {
        let parts = book(app).parts_of(5, app);
        parts[0].starts_with("page text/html shown") && !parts[0].contains("shown 96")
    });
    draw(cx, "jupyter-html");
    run(cx, "notebook.output.pickMimetype");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let rows: Vec<_> = app.choices.iter().map(|row| row.title.clone()).collect();
            assert!(rows.iter().any(|row| row == "text/html"), "{rows:?}");
            let plain = rows.iter().position(|row| row == "text/plain");
            app.choose(plain.unwrap(), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| book(app).parts_of(5, app) == ["text: cell, choices"]);

    // A run gives the cell a number, and saving keeps the look of the file.
    select(cx, 6);
    run(cx, "notebook.cell.execute");
    wait_for!(|app: &Workbench, _: &App| book(app).has_output("one\ntwo"));
    view.read_with(cx, |app, _| {
        assert_eq!(book(app).counts()[4..], ["[ ]", "[4]", "[1]"]);
    });
    draw(cx, "jupyter-ran");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.starts_with("{\n  \"cells\": [\n    {\n"));
    let cells = |text: &str| {
        let book: Value = serde_json::from_str(text).unwrap();
        book["cells"].as_array().unwrap().clone()
    };
    let (saved, mut wanted) = (cells(&saved), cells(&example()));
    wanted[6]["execution_count"] = json!(1);
    wanted[6]["outputs"] =
        json!([{"name": "stdout", "output_type": "stream", "text": ["one\n", "two\n"]}]);
    for (saved, wanted) in saved.iter().zip(&wanted) {
        assert_eq!(saved, wanted);
    }
    assert_eq!(saved.len(), wanted.len());

    // Each new cell gets an ID, which is a part of the step that made it.
    assert_eq!(view.read_with(cx, |app, _| book(app).steps()), [0, 0]);
    let wait = |cx: &mut AsyncApp| cx.background_executor().timer(Duration::from_millis(800));
    let count = |app: &Workbench| book(app).code().count();
    for _ in 0..2 {
        run(cx, "notebook.cell.insertCodeCellBelow");
        run(cx, "notebook.cell.quitEdit");
    }
    wait(cx).await;
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    let ids = |cells: Vec<Value>| -> Vec<usize> {
        let id = |cell: &Value| cell["id"].as_str().unwrap().len();
        cells[7..].iter().map(id).collect()
    };
    assert_eq!(ids(cells(&fs::read_to_string(&path).unwrap())), [8, 8]);
    assert_eq!(view.read_with(cx, |app, _| book(app).steps()), [2, 0]);
    let all = view.read_with(cx, |app, _| count(app));
    // As an extension runs it.
    let replay = |cx: &mut AsyncApp, id: &'static str| {
        let done = view
            .downgrade()
            .update_in(cx, |app, w, cx| app.native_command(id, &Value::Null, w, cx));
        assert!(done.unwrap(), "{id}");
        draw(cx, "");
    };
    for (step, left) in [(1, 1), (2, 0)] {
        replay(cx, "undo");
        wait(cx).await;
        view.read_with(cx, |app, _| {
            assert_eq!(book(app).steps(), [left, step]);
            assert_eq!(count(app), all - step);
            assert!(app.tabs[app.active].dirty());
        });
    }
    for step in [1, 2] {
        replay(cx, "redo");
        wait(cx).await;
        assert_eq!(
            view.read_with(cx, |app, _| book(app).steps()),
            [step, 2 - step]
        );
    }
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    draw(cx, "");

    // A file that is no notebook tells so, and its text can still be read.
    let broken = base.join("broken.ipynb");
    open(cx, &broken);
    let failed = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Unopened(page)) => {
            matches!(&page.why, unopened::Why::Notebook(Some(_))) && page.path == broken
        }
        _ => false,
    };
    wait_for!(|app: &Workbench, _: &App| failed(app));
    view.read_with(cx, |app, _| app.unopened.buttons.borrow_mut().clear());
    draw(cx, "jupyter-broken");
    let at = view.read_with(cx, |app, _| {
        app.unopened.buttons.borrow()["Open in Text Editor"].center()
    });
    click(cx, at.x.into(), at.y.into());
    wait_for!(|app: &Workbench, _: &App| text(app).as_deref() == Some("{\"cells\": ["));
    view.read_with(cx, |app, _| assert!(app.unopened_index(&broken).is_none()));
    println!(
        "Verified Jupyter notebooks: opening, numbers of runs, colors, long outputs, errors, pictures, HTML, copies, other presentations, saving, Undo of new cells and broken files."
    );
}
