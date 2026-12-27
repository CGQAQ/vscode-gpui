//! The Search view finds the cells of open notebooks: their source, formatted
//! Markdown and outputs.
use super::*;
use crate::workspace::search::cells::Area;
use gpui::AsyncApp;
use search::{commands::FilterCells, results::Item};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("search-cells");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("fruit.ipynb"), notebook_find_probe::example()).unwrap();
    fs::write(base.join("second.ipynb"), notebook_find_probe::example()).unwrap();
    fs::write(base.join("notes.txt"), "one apple\n").unwrap();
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

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

/// The rows of the results. Matches in cells tell where they are.
fn rows(app: &Workbench) -> Vec<String> {
    let matches = &app.search.matches;
    let line = |row: &search::results::Row| {
        let hit = &matches[row.hits.start];
        let place = format!("{}:{}", hit.start.line + 1, hit.start.character + 1);
        match (&row.item, &hit.cell) {
            (Item::File, _) => format!("{} {}", name(&hit.path), row.hits.len()),
            (_, None) => format!(" {place}"),
            (_, Some(cell)) => {
                let area = match cell.area {
                    Area::Text => String::new(),
                    Area::Formatted => " formatted".into(),
                    Area::Output(at) => format!(" output {at}"),
                };
                format!(" {}{area} {place}", cell.index)
            }
        }
    };
    app.found.results.rows().iter().map(line).collect()
}

fn found(app: &Workbench) -> bool {
    !app.search.searching && !app.search.applying && !app.search.matches.is_empty()
}

const ALL: [&str; 10] = [
    "fruit.ipynb 9",
    " 0 formatted 2:4",
    " 0 formatted 2:17",
    " 1 1:1",
    " 1 2:8",
    " 1 2:16",
    " 1 output 0 1:1",
    " 4 1:9",
    " 4 3:3",
    " 5 output 0 1:4",
];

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
    let base = workspace::canonicalize(root.with_file_name("search-cells")).unwrap();
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let typed = |cx: &mut AsyncApp, pick: fn(&Workbench) -> &Entity<InputState>, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = pick(app).clone();
                w.focus(&input.focus_handle(cx), cx);
                input.update(cx, |input, cx| {
                    input.set_value("", w, cx);
                    input.insert(text, w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let read = |cx: &mut AsyncApp| view.read_with(cx, |app, _| rows(app));
    let filter = |cx: &mut AsyncApp, index: usize| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.dispatch_action(Box::new(FilterCells(index)), cx);
            })
            .unwrap();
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
    let go = |cx: &mut AsyncApp, row: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let key = app.found.results.rows()[row].key(&app.search.matches);
                app.found.results.choose(key.unwrap());
                w.focus(&app.found.focus, cx);
                cx.notify();
            })
            .unwrap();
        draw(cx, "");
    };
    let sources = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let cells = book(app).code().map(|(cell, _)| cell.read(cx).value());
            cells.map(|text| text.to_string()).collect::<Vec<_>>()
        })
    };

    open(cx, "fruit.ipynb");
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Notebook(_))
    ));
    view.read_with(cx, |app, _| assert!(app.filters_cells()));

    // The open notebook is searched cell by cell, the closed one as a file.
    command(cx, "workbench.view.search");
    typed(cx, |app| &app.search.query, "apple");
    // The Markdown of the last output is parsed in the background.
    wait_for!(
        |app: &Workbench, _: &App| found(app) && rows(app).starts_with(&ALL.map(str::to_owned))
    );
    let list = read(cx);
    assert_eq!(list[10], "notes.txt 1");
    assert_eq!(list[12].split(' ').next(), Some("second.ipynb"));
    draw(cx, "search-cells");
    draw(cx, "");
    let marks = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).searched());
    let shown = [
        " 0 Formatted 9..14",
        " 0 Formatted 22..27",
        " 1 Output(0) 0..5",
        " 5 Output(0) 3..8",
    ];
    assert_eq!(marks(cx), shown);

    // Going through the matches shows each one, and the list keeps the keyboard.
    go(cx, 1);
    key(cx, "down");
    draw(cx, "");
    draw(cx, "");
    assert_eq!(marks(cx)[1], ">0 Formatted 22..27");
    let state = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                (app.found.focus.is_focused(w), app.notebook_state(w, cx))
            })
            .unwrap()
    };
    assert!(state(cx).0);
    key(cx, "enter");
    draw(cx, "");
    assert!(!state(cx).0 && state(cx).1.unwrap().list);
    // In the text of a cell, the match is the selection.
    go(cx, 5);
    key(cx, "enter");
    draw(cx, "");
    assert!(state(cx).1.unwrap().text);
    let selected = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let cell = book(app).texts().nth(1).unwrap().editor.read(cx);
            (cell.selected_range().start, cell.selected_range().end)
        })
    };
    assert_eq!(selected(cx), (25, 30));
    draw(cx, "search-cells-text");
    // The last one is far down, below a long output.
    key(cx, "f4");
    key(cx, "f4");
    key(cx, "f4");
    key(cx, "f4");
    draw(cx, "");
    draw(cx, "");
    draw(cx, "search-cells-output");
    assert_eq!(marks(cx)[3], ">5 Output(0) 3..8");

    // The filters of notebooks.
    filter(cx, 3);
    wait_for!(|app: &Workbench, _: &App| found(app) && rows(app)[0] == "fruit.ipynb 7");
    filter(cx, 1);
    wait_for!(|app: &Workbench, _: &App| found(app) && rows(app)[0] == "fruit.ipynb 6");
    assert_eq!(read(cx)[1], " 0 3:19");
    draw(cx, "search-cells-filters");
    let memory = view.read_with(cx, |app, _| {
        serde_json::to_value(app.search_memory()).unwrap()
    });
    let filters = json!({"source": true, "formatted": false, "code": true, "outputs": false});
    assert_eq!(memory["cells"], filters);

    // Changes of a cell show up in the results.
    let write = |cx: &mut AsyncApp, index: usize, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let cell = book(app).texts().nth(index).unwrap().editor.clone();
                cell.update(cx, |cell, cx| {
                    cell.set_value("", w, cx);
                    cell.insert(text, w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    write(cx, 2, "count(60)  # apple");
    wait_for!(|app: &Workbench, _: &App| rows(app)[0] == "fruit.ipynb 7");
    assert_eq!(read(cx)[5], " 2 1:14");

    // Only the source can be replaced. The notebook is saved then.
    filter(cx, 3);
    command(cx, "workbench.action.search.toggleQueryDetails");
    typed(cx, |app| &app.search.include, "fruit.ipynb");
    key(cx, "cmd-shift-h");
    typed(cx, |app| &app.search.replacement, "pear");
    wait_for!(|app: &Workbench, _: &App| {
        found(app)
            && rows(app)[0] == "fruit.ipynb 9"
            && (app.search.matches.iter()).any(|hit| hit.replacement.is_some())
    });
    draw(cx, "search-cells-replace");
    view.read_with(cx, |app, _| {
        for hit in &app.search.matches {
            let is_text = hit.cell.as_ref().unwrap().is_text();
            assert_eq!(hit.replacement.is_some(), is_text, "{hit:?}");
        }
    });
    key(cx, "cmd-alt-enter");
    wait_for!(|app: &Workbench, _: &App| app
        .search
        .review
        .as_ref()
        .is_some_and(|review| review.diff.is_some()));
    draw(cx, "");
    draw(cx, "search-cells-review");
    view.read_with(cx, |app, _| {
        let review = app.search.review.as_ref().unwrap();
        assert_eq!((review.counts(), review.total()), ((7, 1), 7));
    });
    key(cx, "cmd-enter");
    wait_for!(|app: &Workbench, _: &App| app.search.review.is_none()
        && !app.search.applying
        && !app.search.searching);
    assert_eq!(sources(cx)[1], "pear = 1\nprint('pear', pear)");
    let saved = || fs::read_to_string(base.join("fruit.ipynb")).unwrap();
    wait_for!(|_: &Workbench, _: &App| saved().contains("print('pear', pear)"));
    wait_for!(|app: &Workbench, _: &App| !book(app).dirty);
    assert!(saved().contains("Apple 1") && saved().contains("count(60)  # pear"));
    wait_for!(|app: &Workbench, _: &App| rows(app)
        == ["fruit.ipynb 2", " 1 output 0 1:1", " 5 output 0 1:4"]);
    draw(cx, "search-cells-replaced");
    command(cx, "closeReplaceInFilesWidget");

    // A Search Editor has the lines of each cell apart, without outputs.
    filter(cx, 1);
    typed(cx, |app| &app.search.query, "pear");
    wait_for!(|app: &Workbench, _: &App| found(app) && rows(app)[0] == "fruit.ipynb 8");
    command(cx, "search.action.openNewEditorFromView");
    let editor = |app: &Workbench, cx: &App| match app.tabs.get(app.active) {
        Some(Tab::Search(tab)) => tab.doc.editor.read(cx).value().to_string(),
        _ => String::new(),
    };
    wait_for!(|app: &Workbench, cx: &App| editor(app, cx).contains("fruit.ipynb:\n"));
    let text = view.read_with(cx, |app, cx| editor(app, cx));
    draw(cx, "search-cells-editor");
    let blocks = [
        "  3: An *app*le and an pear",
        "  1: pear = 1\n  2: print('pear', pear)",
        "  1: count(60)  # pear",
        "  1: pear = 'pears'\n  2  # one\n  3: # pear",
    ];
    assert!(text.contains(&blocks.join("\n\n")), "{text}");

    // A match in a closed notebook opens it, and goes to its cell.
    typed(cx, |app| &app.search.include, "second.ipynb");
    typed(cx, |app| &app.search.query, "print");
    wait_for!(|app: &Workbench, _: &App| found(app) && rows(app)[0] == "second.ipynb 1");
    view.read_with(cx, |app, _| assert!(app.search.matches[0].cell.is_none()));
    go(cx, 1);
    key(cx, "enter");
    wait_for!(
        |app: &Workbench, _: &App| rows(app) == ["second.ipynb 1", " 1 2:1"]
            && matches!(app.tabs.get(app.active), Some(Tab::Notebook(_)))
    );
    draw(cx, "");
    draw(cx, "search-cells-opened");
    assert_eq!(selected(cx), (10, 15));
    assert!(state(cx).1.unwrap().text);

    // Quick Search has the same matches, and shows them while going through.
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    command(cx, "workbench.action.quickTextSearch");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let query = app.query.clone();
            query.update(cx, |query, cx| query.replace_all("%Apple 1", w, cx));
        })
        .unwrap();
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 4);
    draw(cx, "search-cells-quick");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());
    draw(cx, "");

    // With a setting, extensions read the cells of closed notebooks.
    fs::write(base.join("third.ipynb"), notebook_find_probe::example()).unwrap();
    let name = "search.experimental.closedNotebookRichContentResults";
    set(cx, name, json!(true));
    command(cx, "workbench.view.search");
    typed(cx, |app| &app.search.include, "third.ipynb");
    typed(cx, |app| &app.search.query, "apple");
    // This is the source of the first cell, because nothing shows it formatted.
    let third = [
        "third.ipynb 8",
        " 0 3:19",
        " 1 1:1",
        " 1 2:8",
        " 1 2:16",
        " 1 output 0 1:1",
        " 4 1:9",
        " 4 3:3",
        " 5 output 0 1:6",
    ];
    wait_for!(|app: &Workbench, _: &App| found(app) && rows(app) == third);
    let is_open = |app: &Workbench| app.notebook_index(&base.join("third.ipynb")).is_some();
    view.read_with(cx, |app, _| {
        assert!(!is_open(app));
        assert!(app.search.matches.iter().all(|hit| hit.fixed()));
    });
    draw(cx, "search-cells-closed");
    // The match in the last cell stays the same one when the notebook opens.
    go(cx, 7);
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| is_open(app) && rows(app)[0] == "third.ipynb 9");
    draw(cx, "");
    let at = view.read_with(cx, |app, _| app.found.results.at(&app.search.matches));
    assert_eq!(read(cx)[at.unwrap()], " 4 3:3");
    draw(cx, "search-cells-closed-opened");
    set(cx, name, Value::Null);

    println!(
        "Verified matches in the cells of a notebook: source, formatted Markdown, outputs, marks, filters, changes, replacements that are saved, a Search Editor, Quick Search, a notebook that opens for a match, and the cells of closed notebooks."
    );
}
