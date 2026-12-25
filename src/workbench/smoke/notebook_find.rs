//! Find and replace in a notebook: in source, formatted Markdown and outputs,
//! with keys, filters, a selection, and one undo for all replacements.
use super::*;
use gpui::AsyncApp;

pub(super) fn example() -> String {
    let lines: Vec<_> = (1..=60).map(|line| format!("line {line}\n")).collect();
    let stream = |text: Value| json!([{"name": "stdout", "output_type": "stream", "text": text}]);
    let code = |id: &str, source: &str, outputs: Value| {
        json!({"cell_type": "code", "execution_count": 1, "id": id, "metadata": {},
            "outputs": outputs, "source": source.split_inclusive('\n').collect::<Vec<_>>()})
    };
    let text = |id: &str, source: &str| {
        json!({"cell_type": "markdown", "id": id, "metadata": {},
            "source": source.split_inclusive('\n').collect::<Vec<_>>()})
    };
    let shows = json!([{"data": {"text/markdown": ["An **apple** in Markdown"]},
        "metadata": {}, "output_type": "display_data"}]);
    let book = json!({
        "cells": [
            text("title", "# Fruit\n\nAn *app*le and an apple"),
            code("one", "apple = 1\nprint('Apple', apple)", stream(json!(["Apple 1\n"]))),
            code("long", "count(60)", stream(json!(lines))),
            text("part", "## Part\n\nNothing here"),
            code("two", "pear = 'apples'\n# one\n# apple", json!([])),
            code("shown", "show()", shows),
        ],
        "metadata": {"language_info": {"name": "python"}},
        "nbformat": 4, "nbformat_minor": 5
    });
    serde_json::to_string_pretty(&book).unwrap() + "\n"
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-find");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("fruit.ipynb"), example()).unwrap();
    fs::write(base.join("second.ipynb"), example()).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![],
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
    let base = workspace::canonicalize(root.with_file_name("notebook-find")).unwrap();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, key: &'static str| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    w.dispatch_keystroke(keystroke(key, cx), cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| book(app).write_in_find_box(text, w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    // A button of the first row, counted from the right edge of the box.
    let button = |cx: &mut AsyncApp, index: usize| {
        let at = view.read_with(cx, |app, _| book(app).find_button_at(index));
        click(cx, at.x.into(), at.y.into());
        draw(cx, "");
        draw(cx, "");
    };
    // The number of the match, all matches, and the place of the current one.
    let found = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| book(app).found(cx));
    let sketch = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).sketch());
    let texts = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let texts = book(app).code().map(|(cell, _)| cell.read(cx).value());
            texts.map(|text| text.to_string()).collect::<Vec<_>>()
        })
    };
    let state = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.notebook_state(w, cx).unwrap())
            .unwrap()
    };
    let filter = |cx: &mut AsyncApp, index: usize| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.dispatch_action(Box::new(notebook::Filter(index)), cx);
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };

    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&base.join(name), None, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    open(cx, "fruit.ipynb");
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Notebook(_))
    ));
    draw(cx, "");
    run(cx, "notebook.focusTop");

    // From the list, the box opens empty.
    press(cx, "cmd-f");
    assert!(state(cx).in_box);
    assert_eq!(found(cx), "0 of 0");
    write(cx, "apple");
    draw(cx, "notebook-find-first");
    // Markdown is searched as it is shown, so "app" and "le" are one word.
    // The Markdown of the last output is parsed in the background.
    for _ in 0..40 {
        if found(cx) == "1 of 9: 0 Formatted apple" {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
        draw(cx, "");
    }
    assert_eq!(found(cx), "1 of 9: 0 Formatted apple");
    button(cx, 2);
    assert_eq!(found(cx), "2 of 9: 0 Formatted apple");
    button(cx, 3);
    assert_eq!(found(cx), "1 of 9: 0 Formatted apple");
    button(cx, 1);
    assert_eq!(found(cx), "1 of 2: 0 Formatted apple");
    button(cx, 1);
    assert!(state(cx).in_box);
    press(cx, "enter");
    assert_eq!(found(cx), "2 of 9: 0 Formatted apple");
    press(cx, "enter");
    assert_eq!(found(cx), "3 of 9: 1 Text apple");
    assert!(state(cx).in_box);
    assert_eq!(sketch(cx)[1], "> code apple = 1 =Apple 1");
    for _ in 0..3 {
        press(cx, "enter");
    }
    assert_eq!(found(cx), "6 of 9: 1 Output(0) Apple");
    draw(cx, "notebook-find-output");
    press(cx, "shift-enter");
    assert_eq!(found(cx), "5 of 9: 1 Text apple");
    // After the last match it goes on at the top.
    for _ in 0..4 {
        press(cx, "f3");
    }
    assert_eq!(found(cx), "9 of 9: 5 Output(0) apple");
    draw(cx, "");
    draw(cx, "notebook-find-last");
    let shown = view.read_with(cx, |app, _| book(app).shows_match());
    assert!(shown, "the match in the last cell is not on the screen");
    press(cx, "f3");
    assert_eq!(found(cx), "1 of 9: 0 Formatted apple");

    // Options and filters.
    run(cx, finder::CASE);
    assert_eq!(found(cx), "1 of 7: 0 Formatted apple");
    run(cx, finder::WORD);
    assert_eq!(found(cx), "1 of 6: 0 Formatted apple");
    filter(cx, 3);
    assert_eq!(found(cx), "1 of 5: 0 Formatted apple");
    filter(cx, 1);
    // The source has only one whole word.
    assert_eq!(found(cx), "1 of 4: 0 Text apple");
    press(cx, "enter");
    press(cx, "shift-enter");
    assert_eq!(sketch(cx)[0], "> md edit # Fruit");
    draw(cx, "notebook-find-source");
    run(cx, finder::REGEX);
    write(cx, "(ap+)le(?");
    assert_eq!(found(cx), "0 of 0");
    draw(cx, "notebook-find-invalid");
    write(cx, "(ap+)le");
    assert_eq!(found(cx), "1 of 4: 0 Text apple");

    // Escape closes the box, and Markdown is formatted again.
    press(cx, "escape");
    assert_eq!(sketch(cx)[0], "> md # Fruit");
    assert!(state(cx).list && !state(cx).finding);
    view.read_with(cx, |app, _| assert!(!book(app).finds()));

    // In the text of a cell, the word at the cursor is what to look for.
    run(cx, "notebook.focusTop");
    run(cx, "notebook.focusNextEditor");
    assert!(state(cx).text);
    run(cx, finder::REGEX);
    press(cx, "f3");
    assert!(state(cx).text && state(cx).finding);
    run(cx, finder::REGEX);
    assert_eq!(found(cx), "2 of 4: 1 Text apple");
    press(cx, "f3");
    assert!(state(cx).text);
    assert_eq!(found(cx), "3 of 4: 1 Text apple");
    press(cx, "f3");
    // The keyboard goes along into the next cell.
    assert_eq!(found(cx), "4 of 4: 4 Text apple");
    assert_eq!(sketch(cx)[4], "> code pear = 'apples'");
    assert!(state(cx).text);
    press(cx, "escape");
    assert!(state(cx).text && !state(cx).finding);

    // Replace one, then all. One undo takes back all of the last step.
    run(cx, "notebook.focusTop");
    run(cx, finder::REPLACE);
    assert!(state(cx).in_box);
    write(cx, "$1roach");
    run(cx, finder::REGEX);
    // The buttons of the first row are between the two fields.
    run(cx, finder::FIND);
    write(cx, "(ap+)le");
    run(cx, finder::REPLACE);
    assert_eq!(found(cx), "1 of 4: 0 Text apple");
    press(cx, "enter");
    draw(cx, "");
    assert_eq!(texts(cx)[0], "# Fruit\n\nAn *app*le and an approach");
    assert_eq!(found(cx), "1 of 3: 1 Text apple");
    draw(cx, "notebook-find-replace");
    run(cx, finder::WORD);
    run(cx, finder::REPLACE_ALL);
    draw(cx, "");
    assert_eq!(found(cx), "0 of 0");
    let after = texts(cx);
    assert_eq!(after[1], "approach = 1\nprint('Apple', approach)");
    assert_eq!(after[4], "pear = 'approachs'\n# one\n# approach");
    press(cx, "escape");
    press(cx, "cmd-z");
    draw(cx, "");
    let before = texts(cx);
    assert_eq!(before[1], "apple = 1\nprint('Apple', apple)");
    assert_eq!(before[4], "pear = 'apples'\n# one\n# apple");
    assert_eq!(before[0], "# Fruit\n\nAn *app*le and an approach");
    press(cx, "cmd-shift-z");
    draw(cx, "");
    assert_eq!(texts(cx), after);
    press(cx, "cmd-z");

    // Both kinds of Markdown: cells with text to replace show their source.
    press(cx, "cmd-f");
    run(cx, finder::REGEX);
    filter(cx, 1);
    write(cx, "approach");
    assert_eq!(found(cx), "1 of 1: 0 Formatted approach");
    assert_eq!(sketch(cx)[0], "> md # Fruit");
    run(cx, finder::REPLACE);
    assert_eq!(found(cx), "1 of 1: 0 Text approach");
    assert_eq!(sketch(cx)[0], "> md edit # Fruit");
    press(cx, "escape");
    assert_eq!(sketch(cx)[0], "> md # Fruit");

    // Folded cells open for a match, and a search can stay in some cells.
    run(cx, "notebook.focusTop");
    run(cx, "notebook.fold");
    assert!(sketch(cx)[4].starts_with("  hidden"));
    press(cx, "cmd-f");
    write(cx, "pear");
    press(cx, "enter");
    assert_eq!(found(cx), "1 of 1: 4 Text pear");
    assert!(sketch(cx)[4].starts_with("> code"));
    write(cx, "apple");
    run(cx, finder::SCOPE);
    assert_eq!(found(cx), "1 of 2: 4 Text apple");
    draw(cx, "notebook-find-scope");
    run(cx, finder::SCOPE);
    assert_eq!(found(cx).split(':').next(), Some("4 of 5"));
    press(cx, "escape");

    // The setting says where a search in another notebook looks at first.
    view.update(cx, |app, cx| {
        let filters = json!({"codeOutput": false, "markupPreview": false});
        app.write_preference(false, "notebook.find.filters", filters, cx)
            .unwrap();
        app.apply_settings(cx);
    });
    open(cx, "second.ipynb");
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Notebook(book)) if !book.finds() && !book.dirty
    ));
    draw(cx, "");
    run(cx, "notebook.focusTop");
    press(cx, "cmd-f");
    write(cx, "apple");
    assert_eq!(found(cx), "1 of 6: 0 Text apple");
    filter(cx, 3);
    assert_eq!(found(cx).split(':').next(), Some("1 of 8"));

    println!(
        "Verified find and replace in a notebook: source, formatted Markdown, outputs, options, filters, keys, folded cells, a selection of cells and undo."
    );
}
