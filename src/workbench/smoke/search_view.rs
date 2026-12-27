//! The results of the Search view: rows, keys, menus, replacements, filters,
//! the history of its fields and its settings.
use super::*;
use gpui::{AsyncApp, Modifiers};
use search::results::{Item, Key};

const CAT: &str = "const cat = 'tabby';\nexport const Cat = cat;\n";
const DOG: &str = "const dog = 'cat chaser';\n";
const INDEX: &str = "import { Cat } from './animals/cat';\nconsole.log(Cat, 'cat');\n";
const GUIDE: &str = "# Cat guide\n\ncat one\ncat two\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("pets");
    for (path, text) in [
        ("src/animals/cat.ts", CAT),
        ("src/animals/dog.ts", DOG),
        ("src/index.ts", INDEX),
        ("docs/guide.md", GUIDE),
        ("top.txt", "no match\n\n  cat\n"),
    ] {
        let path = base.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    // It takes its time before a Markdown file is saved.
    let extension = root.with_file_name("slow-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"slow","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"]
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { window, workspace, TextEdit } = require('vscode');
exports.activate = context => {
  context.subscriptions.push(workspace.onWillSaveTextDocument(event => {
    const { document } = event;
    if (!document.fileName.endsWith('.md')) return;
    const line = TextEdit.insert(document.positionAt(document.getText().length), 'saved\n');
    event.waitUntil(new Promise(done => setTimeout(() => done([line]), 700)));
  }));
  window.showInformationMessage('slow ready');
};
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

/// Rows as indented text. Matches show their place.
fn rows(app: &Workbench) -> Vec<String> {
    let matches = &app.search.matches;
    let line = |row: &search::results::Row| {
        let hit = &matches[row.hits.start];
        let mark = if row.open || row.item == Item::Hit {
            ""
        } else {
            "+"
        };
        let text = match &row.item {
            Item::Folder { name, files, .. } => format!("{}/ {files}", name.replace('\\', "/")),
            Item::File => format!("{} {}", name(&hit.path), row.hits.len()),
            Item::Hit => format!("{}:{}", hit.start.line + 1, hit.start.character + 1),
        };
        format!("{}{mark}{text}", " ".repeat(row.depth))
    };
    app.found.results.rows().iter().map(line).collect()
}

fn cursor(app: &Workbench) -> Option<String> {
    let row = app.found.results.at(&app.search.matches)?;
    Some(rows(app)[row].trim().to_owned())
}

fn selection(app: &Workbench) -> Option<(String, Pos, Pos)> {
    let doc = app.tabs.get(app.active)?.doc()?;
    let name = name(doc.path.as_ref()?);
    Some((name, doc.selection.0, doc.selection.1))
}

fn copied(cx: &App) -> String {
    let text = clipboard::get(cx).and_then(|item| item.text());
    text.unwrap_or_default().replace("\r\n", "\n")
}

fn found(app: &Workbench, _: &App) -> bool {
    !app.search.searching && !app.search.applying && !app.search.matches.is_empty()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    let command = |cx: &mut AsyncApp, id: &'static str| {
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
    };
    let read = |cx: &mut AsyncApp| view.read_with(cx, |app, _| rows(app));
    // Text goes into a field as if it was typed there.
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
    let go = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let row = rows(app).iter().position(|row| row.trim() == text);
                let row = &app.found.results.rows()[row.unwrap_or_else(|| panic!("{text}"))];
                let key = row.key(&app.search.matches).unwrap();
                app.found.results.choose(key);
                w.focus(&app.found.focus, cx);
                cx.notify();
            })
            .unwrap();
        draw(cx, "");
    };
    let quiet = |time: u64| Duration::from_millis(time);

    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.output.iter().any(|line| line.contains("slow ready"))
    });
    // A search starts while typing. Files come before folders in a list.
    key(cx, "cmd-shift-f");
    typed(cx, |app| &app.search.query, "cat");
    assert!(view.read_with(cx, |app, _| app.search.searching));
    wait_until!(view, cx, found);
    let list = [
        "top.txt 1",
        " 3:3",
        "guide.md 3",
        " 1:3",
        " 3:1",
        " 4:1",
        "index.ts 4",
        " 1:10",
        " 1:32",
        " 2:13",
        " 2:19",
        "cat.ts 3",
        " 1:7",
        " 2:14",
        " 2:20",
        "dog.ts 1",
        " 1:14",
    ];
    draw(cx, "search-list");
    assert_eq!(read(cx), list);
    view.read_with(cx, |app, _| {
        assert_eq!(app.search.result_summary(), "12 results in 5 files");
        assert!(app.search_available("search.action.viewAsTree"));
        assert!(!app.search_available("search.action.viewAsList"));
    });

    // The same matches as a tree, closed one level at a time.
    command(cx, "search.action.viewAsTree");
    let tree = [
        "docs/ 1",
        " guide.md 3",
        "  1:3",
        "  3:1",
        "  4:1",
        "src/ 3",
        " animals/ 2",
        "  cat.ts 3",
        "   1:7",
        "   2:14",
        "   2:20",
        "  dog.ts 1",
        "   1:14",
        " index.ts 4",
        "  1:10",
        "  1:32",
        "  2:13",
        "  2:19",
        "top.txt 1",
        " 3:3",
    ];
    assert_eq!(read(cx), tree);
    draw(cx, "search-tree");
    go(cx, "2:14");
    command(cx, "search.action.collapseSearchResults");
    let files = [
        "docs/ 1",
        " +guide.md 3",
        "src/ 3",
        " animals/ 2",
        "  +cat.ts 3",
        "  +dog.ts 1",
        " +index.ts 4",
        "+top.txt 1",
    ];
    assert_eq!(read(cx), files);
    assert_eq!(
        view.read_with(cx, |app, _| cursor(app)).unwrap(),
        "+cat.ts 3"
    );
    command(cx, "search.action.collapseSearchResults");
    assert_eq!(read(cx), ["+docs/ 1", "+src/ 3", "+top.txt 1"]);
    // Right opens a row and goes inside, left goes out and closes it.
    for _ in 0..6 {
        key(cx, "right");
    }
    let at = |cx: &mut AsyncApp| view.read_with(cx, |app, _| cursor(app)).unwrap();
    assert_eq!(at(cx), "1:7");
    key(cx, "left");
    key(cx, "left");
    assert_eq!(at(cx), "+cat.ts 3");
    command(cx, "search.action.expandSearchResults");
    assert_eq!(read(cx), tree);
    view.read_with(cx, |app, _| {
        assert!(app.search_available("search.action.collapseSearchResults"));
        assert!(app.search_available("search.action.viewAsList"));
    });

    // Moving shows a match in a preview and keeps the keyboard in the list.
    key(cx, "down");
    key(cx, "down");
    let second = (
        "cat.ts".to_owned(),
        Pos {
            line: 1,
            character: 13,
        },
        Pos {
            line: 1,
            character: 16,
        },
    );
    let expected = second.clone();
    wait_until!(view, cx, |app: &Workbench, _: &App| selection(app).as_ref()
        == Some(&expected));
    let focus = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| {
                let preview = app.groups.preview(app.groups.focused()).is_some();
                (app.found.focus.is_focused(w), preview)
            })
            .unwrap()
    };
    assert_eq!(focus(cx), (true, true));
    let marks = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let doc = app.tabs[app.active].doc().unwrap();
            let marks = &app.found.marks;
            (marks.lines(doc.editor.entity_id()).to_vec(), marks.band())
        })
    };
    draw(cx, "search-preview");
    assert_eq!(marks(cx), (vec![0..1, 1..2], Some(1..2)));
    key(cx, "enter");
    draw(cx, "");
    assert_eq!(focus(cx), (false, false));
    assert_eq!(marks(cx), (vec![0..1, 1..2], None));
    command(cx, "explorer");
    assert_eq!(marks(cx), (vec![], None));
    command(cx, "workbench.view.search");
    command(cx, "workbench.action.focusActiveEditorGroup");
    assert_eq!(marks(cx).0, [0..1, 1..2]);
    // F4 goes on from there, with the keyboard in the editor.
    key(cx, "f4");
    draw(cx, "");
    let place = |cx: &mut AsyncApp| view.read_with(cx, |app, _| selection(app)).unwrap();
    assert_eq!(
        place(cx).1,
        Pos {
            line: 1,
            character: 19
        }
    );
    key(cx, "f4");
    draw(cx, "");
    assert_eq!((place(cx).0.as_str(), at(cx).as_str()), ("dog.ts", "1:14"));
    key(cx, "shift-f4");
    key(cx, "shift-f4");
    draw(cx, "");
    assert_eq!(place(cx), second);
    assert!(!focus(cx).0);

    // Keys walk through the fields into the results and back.
    command(cx, "workbench.view.search");
    let field = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let search = &app.search;
                let fields = [
                    ("query", &search.query),
                    ("replace", &search.replacement),
                    ("include", &search.include),
                    ("exclude", &search.exclude),
                ];
                let focused = fields
                    .iter()
                    .find(|(_, input)| input.focus_handle(cx).is_focused(w));
                focused.map_or("none", |(name, _)| *name)
            })
            .unwrap()
    };
    assert_eq!(field(cx), "query");
    key(cx, "cmd-shift-j");
    draw(cx, "");
    assert_eq!(field(cx), "include");
    key(cx, "cmd-down");
    assert_eq!(field(cx), "exclude");
    key(cx, "cmd-down");
    draw(cx, "");
    assert!(focus(cx).0);
    key(cx, "cmd-up");
    assert_eq!(field(cx), "exclude");
    draw(cx, "search-details");
    for _ in 0..2 {
        key(cx, "cmd-up");
    }
    assert_eq!(field(cx), "query");
    key(cx, "alt-c");
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.matches.len() == 8);
    key(cx, "alt-c");
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.matches.len() == 12);

    // Dismissed matches stay away until the user asks for all of them.
    command(cx, "search.action.viewAsList");
    go(cx, "1:32");
    key(cx, "delete");
    draw(cx, "");
    assert_eq!(at(cx), "2:13");
    let count = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.search.matches.len());
    assert_eq!(count(cx), 11);
    go(cx, "guide.md 3");
    key(cx, "shift-down");
    key(cx, "delete");
    draw(cx, "");
    assert_eq!((count(cx), at(cx).as_str()), (8, "1:10"));
    // A change elsewhere in the file finds the others again, not this one.
    let edit = |cx: &mut AsyncApp, name: &str, from: &str, to: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let folder = app.workspace.root.clone();
                assert!(app.open_file(&folder.join(name), None, w, cx));
                let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                editor.update(cx, |state, cx| {
                    let text = state.value().replacen(from, to, 1);
                    state.set_value("", w, cx);
                    state.insert(text, w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    edit(cx, "src/index.ts", "import", "// one cat more\nimport");
    wait_until!(view, cx, |app: &Workbench, _: &App| rows(app)
        .contains(&"index.ts 4".to_owned()));
    let index = read(cx);
    let from = index.iter().position(|row| row == "index.ts 4").unwrap();
    assert_eq!(
        index[from + 1..from + 5],
        [" 1:8", " 2:10", " 3:13", " 3:19"]
    );
    draw(cx, "search-marks");
    assert_eq!(marks(cx).0, [0..1, 1..2, 2..3]);
    command(cx, "search.action.refreshSearchResults");
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.matches.len() == 13);

    // Copies have places in front of the lines.
    go(cx, "1:7");
    key(cx, "cmd-c");
    let clipboard = |cx: &mut AsyncApp| view.read_with(cx, |_, cx| copied(cx));
    wait_until!(view, cx, |_: &Workbench, cx: &App| copied(cx)
        == "1,7: const cat = 'tabby';");
    go(cx, "dog.ts 1");
    key(cx, "cmd-c");
    wait_until!(view, cx, |_: &Workbench, cx: &App| copied(cx)
        .ends_with("dog.ts\n  1,14: const dog = 'cat chaser';"));
    key(
        cx,
        if cfg!(windows) {
            "shift-alt-c"
        } else {
            "ctrl-alt-c"
        },
    );
    draw(cx, "");
    assert!(clipboard(cx).ends_with("dog.ts"), "{}", clipboard(cx));
    command(cx, "search.action.copyAll");
    wait_until!(view, cx, |_: &Workbench, cx: &App| {
        let text = copied(cx);
        text.split("\n\n").count() == 5 && text.contains("\n  3,3:   cat\n")
    });

    // A match opens a comparison while there is something to replace it with.
    key(cx, "cmd-shift-h");
    view.read_with(cx, |app, _| assert!(app.search.replacing));
    typed(cx, |app| &app.search.replacement, "bird");
    key(cx, "alt-p");
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.preserve_case
        && app
            .search
            .matches
            .iter()
            .all(|hit| hit.replacement.is_some()));
    go(cx, "2:14");
    key(cx, "space");
    let proposed = |app: &Workbench| match app.front_tab() {
        Some(Tab::Diff(diff, _)) => Some((diff.title.clone(), diff.new_text().to_owned())),
        _ => None,
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| proposed(app).is_some());
    let (title, text) = view.read_with(cx, |app, _| proposed(app)).unwrap();
    assert_eq!(title, "cat.ts ↔ cat.ts (Replace Preview)");
    assert_eq!(text, "const bird = 'tabby';\nexport const Bird = bird;\n");
    draw(cx, "search-replace");
    // Replacing one goes on to the next and shows what is left.
    key(cx, "cmd-shift-1");
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.matches.len() == 12
        && cursor(app).as_deref() == Some("2:21"));
    // Replacing saves the files.
    let document = |app: &Workbench, name: &str| {
        let path = app.workspace.root.join(name);
        let text = fs::read_to_string(&path).unwrap();
        if let Some(doc) = app.index(&path).and_then(|ix| app.tabs[ix].doc()) {
            assert!(!doc.dirty() && *doc.text == *text);
        }
        text
    };
    let tabs = |app: &Workbench| {
        let names = (0..app.tabs.len()).map(|ix| app.tab_name(ix));
        names.collect::<Vec<_>>()
    };
    view.read_with(cx, |app, _| {
        let text = document(app, "src/animals/cat.ts");
        assert_eq!(text, "const cat = 'tabby';\nexport const Bird = cat;\n");
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| proposed(app)
        .is_some_and(|(_, text)| text.starts_with("const bird")));
    // A whole file, then nothing is left to compare in it.
    go(cx, "cat.ts 2");
    key(cx, "cmd-shift-enter");
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.matches.len() == 10);
    assert_eq!(at(cx), "dog.ts 1");
    view.read_with(cx, |app, _| {
        assert!(app.tabs.iter().all(|tab| !matches!(tab, Tab::Diff(..))));
        let text = document(app, "src/animals/cat.ts");
        assert_eq!(text, "const bird = 'tabby';\nexport const Bird = bird;\n");
    });
    // All of them after one question, without a review.
    set(cx, "search.useReplacePreview", json!(false));
    cx.update(answers::install);
    cx.update(|cx| {
        answers::expect(
            cx,
            "Replace 10 occurrences across 4 files with 'bird'?",
            "Replace",
        )
    });
    key(cx, "cmd-alt-enter");
    // A closed file that is changed and saved does not show up as an editor.
    let guide = |app: &Workbench| app.index(&app.workspace.root.join("docs/guide.md"));
    wait_until!(view, cx, |app: &Workbench, _: &App| guide(app)
        .is_some_and(|ix| app.passing(ix)));
    draw(cx, "search-replacing");
    view.read_with(cx, |app, _| {
        let ix = guide(app).unwrap();
        let rows = app.open_editor_rows().into_iter();
        let mut open = rows.filter_map(|row| match row {
            open_editors::Row::Editor { ix, .. } => Some(ix),
            open_editors::Row::Group(_) => None,
        });
        assert!(open.all(|other| other != ix) && app.search.applying);
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.search.applying
        && !app.search.searching
        && app.search.matches.is_empty());
    assert!(cx.update(|cx| answers::done(cx)));
    cx.update(|cx| cx.reset_prompt_builder());
    view.read_with(cx, |app, _| {
        let text = document(app, "docs/guide.md");
        assert_eq!(text, "# Bird guide\n\nbird one\nbird two\nsaved\n");
        assert!(app.found.results.rows().is_empty());
        assert_eq!(
            app.found.notice.as_deref(),
            Some("Replaced 10 occurrences across 4 files with 'bird'.")
        );
        // Files that were closed are closed again. Their texts stay in the history.
        assert_eq!(tabs(app), ["cat.ts", "dog.ts", "index.ts"]);
        let guide = app.workspace.root.join("docs/guide.md");
        assert_eq!(app.history_texts(&guide).unwrap(), [text.as_str(), GUIDE]);
    });
    draw(cx, "search-replaced");
    set(cx, "search.useReplacePreview", json!(true));
    assert!(focus(cx).0);
    key(cx, "alt-p");
    command(cx, "closeReplaceInFilesWidget");
    view.read_with(cx, |app, _| {
        assert!(!app.search.replacing && !app.search.preserve_case)
    });

    // Filters from a row, and a way back when they leave nothing.
    typed(cx, |app| &app.search.query, "bird");
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.matches.len() == 13);
    command(cx, "search.action.viewAsTree");
    go(cx, "animals/ 2");
    key(cx, "shift-alt-f");
    let include = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let search = &app.search;
            (
                search.include.read(cx).value(),
                search.exclude.read(cx).value(),
            )
        })
    };
    assert_eq!(include(cx).0, "./src/animals");
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.matches.len() == 4);
    // A filter is worth remembering once its search rests for a while.
    let remembered = |app: &Workbench| serde_json::to_value(app.search_memory()).unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        remembered(app)["history"]["include"] == json!(["./src/animals"])
    });
    go(cx, "cat.ts 3");
    command(cx, "search.action.excludeFileTypeFromSearch");
    assert_eq!(include(cx).1, "*.ts");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.search.searching);
    assert_eq!(count(cx), 0);
    draw(cx, "search-nothing");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.search_link(view::SearchLink::Everywhere, w, cx)
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.matches.len() == 13);
    assert_eq!(include(cx), Default::default());

    // Up and down go through earlier texts of a field.
    let text = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| app.search.query.read(cx).value());
    // The simulated Enter key would replace selected text with a line break.
    key(cx, "end");
    key(cx, "enter");
    draw(cx, "");
    key(cx, "up");
    assert_eq!(text(cx), "cat");
    key(cx, "up");
    assert_eq!(text(cx), "cat");
    key(cx, "down");
    assert_eq!(text(cx), "bird");
    key(cx, "down");
    assert_eq!(text(cx), "");
    let memory = view.read_with(cx, |app, _| remembered(app));
    assert_eq!(memory["tree"], true);
    assert_eq!(memory["history"]["query"], json!(["cat", "bird"]));

    // Without search on type only Enter starts one.
    command(cx, "workbench.action.toggleSearchOnType");
    typed(cx, |app| &app.search.query, "const");
    cx.background_executor().timer(quiet(500)).await;
    view.read_with(cx, |app, _| {
        assert_eq!(app.settings.user["search.searchOnType"], false);
        assert!(!app.search.searching && app.search.matches.is_empty());
    });
    key(cx, "enter");
    wait_until!(view, cx, found);
    let names = |cx: &mut AsyncApp| {
        let rows = read(cx).into_iter().filter(|row| row.contains(".ts "));
        rows.map(|row| row.trim().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(names(cx), ["cat.ts 2", "dog.ts 1"]);
    set(cx, "search.sortOrder", json!("countAscending"));
    assert_eq!(names(cx), ["dog.ts 1", "cat.ts 2"]);
    set(cx, "search.maxResults", json!(1));
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.truncated
        && app.search.matches.len() == 1);
    set(cx, "search.maxResults", Value::Null);
    set(cx, "search.showLineNumbers", json!(true));
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.matches.len() == 3);
    draw(cx, "search-lines");

    // The pointer: open, choose several, and the buttons of a row.
    let middle = |cx: &mut AsyncApp, row: &str| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let ix = rows(app).iter().position(|other| other.trim() == row);
            let area = app.found.bounds[0];
            let top = area.top().as_f32() + 22. * ix.unwrap() as f32 + 11.;
            (area.left().as_f32(), area.right().as_f32(), top)
        })
    };
    let (left, _, y) = middle(cx, "dog.ts 1");
    click(cx, left + 60., y, 1, Modifiers::default());
    draw(cx, "");
    assert!(read(cx).iter().any(|row| row.trim() == "+dog.ts 1"));
    let (left, _, y) = middle(cx, "1:1");
    click(cx, left + 80., y, 1, Modifiers::default());
    draw(cx, "");
    assert_eq!((place(cx).0.as_str(), focus(cx).0), ("cat.ts", true));
    let (left, _, y) = middle(cx, "2:8");
    let several = cx.update(|cx| Modifiers::secondary_key(cx));
    click(cx, left + 80., y, 1, several);
    draw(cx, "search-several");
    view.read_with(cx, |app, _| {
        let chosen = |line, character| {
            let path = app.workspace.root.join("src/animals/cat.ts");
            let start = Pos { line, character };
            let spot = workspace::search::cells::Spot { cell: None, start };
            (app.found.results).is_chosen(&Key::Hit(path, spot))
        };
        assert!(chosen(0, 0) && chosen(1, 7) && app.found.results.many());
    });
    let (_, right, y) = middle(cx, "1:1");
    click(cx, right - 17., y, 1, Modifiers::default());
    draw(cx, "");
    assert_eq!(read(cx).last().unwrap().trim(), "+dog.ts 1");
    assert_eq!(count(cx), 1);

    // The selection of an editor fills in the search text.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let path = app.workspace.root.join("src/animals/dog.ts");
            assert!(app.open_file(&path, None, w, cx));
            let at = |character| Pos { line: 0, character };
            app.set_selection(app.active, at(6), at(9), cx);
        })
        .unwrap();
    command(cx, "workbench.action.toggleSearchOnType");
    key(cx, "cmd-shift-f");
    assert_eq!((text(cx).as_ref(), field(cx)), ("dog", "query"));
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.matches.len() == 1);
    // A cursor for each match in a file.
    typed(cx, |app| &app.search.query, "bird");
    wait_until!(view, cx, |app: &Workbench, cx: &App| found(app, cx)
        && app.search.matches.len() == 13);
    go(cx, "guide.md 3");
    key(cx, "cmd-shift-l");
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].doc().unwrap();
        assert_eq!(doc.editor.read(cx).selections().len(), 3);
        assert_eq!(selection(app).unwrap().0, "guide.md");
    });
    // Searches can open in an editor instead.
    set(cx, "search.mode", json!("reuseEditor"));
    let editors = |app: &Workbench| {
        let tabs = app.tabs.iter();
        tabs.filter(|tab| matches!(tab, Tab::Search(_))).count()
    };
    key(cx, "cmd-shift-f");
    draw(cx, "");
    command(cx, "explorer");
    key(cx, "cmd-shift-f");
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert!(matches!(app.tabs[app.active], Tab::Search(_)));
        assert_eq!(editors(app), 1);
    });
    set(cx, "search.mode", Value::Null);

    // Clearing leaves nothing but the history.
    command(cx, "workbench.view.search");
    command(cx, "search.action.clearSearchResults");
    view.read_with(cx, |app, cx| {
        assert!(app.search.query.read(cx).value().is_empty());
        assert!(app.found.results.rows().is_empty() && app.found.asked.is_none());
        assert!(app.search_available("search.action.clearHistory"));
    });
    command(cx, "search.action.clearHistory");
    view.read_with(cx, |app, _| {
        assert!(!app.search_available("search.action.clearHistory"))
    });
    println!(
        "Verified Search results as a list and a tree, their keys, menus, copies, replacements, filters, changed files, history and settings."
    );
}
