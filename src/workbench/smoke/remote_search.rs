//! Searches in a window for "another computer". The own folder of the window
//! has files with the same names and words, which nobody may find or change.
use super::*;
use crate::{remote, workbench::distant::Reach};
use gpui::AsyncApp;
use search::results::Item;

const FILES: [(&str, &str); 5] = [
    (
        "src/cat.ts",
        "const cat = 'tabby';\nexport const Cat = cat;\n",
    ),
    ("src/dog.ts", "const dog = 'cat chaser';\n"),
    ("docs/guide.md", "# Cat guide\n\ncat one\ncat two\n"),
    ("top.txt", "no match\n\n  cat\n"),
    ("built/out.js", "cat\n"),
];
const HERE: &str = "cat cat cat here\n";

/// The folder as the window knows it, and where it really is.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let real = there.join("files");
    let path = real.to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), real)
}

fn write(base: &Path, name: &str, text: &str) {
    let path = base.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

pub(super) fn launch(root: &Path, cx: &mut App) -> Launch {
    // Searching needs no trust, as in VS Code.
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Restricted Mode");
    let (folder, there) = folder();
    for (name, text) in FILES {
        write(&there, name, text);
        write(root, name, HERE);
    }
    write(&there, ".gitignore", "built\n");
    write(root, "only-here.txt", HERE);
    let extension = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![extension],
        disable_extensions: false,
    }
}

/// Matches with their files, in the order of the list.
fn rows(app: &Workbench) -> Vec<String> {
    let matches = &app.search.matches;
    let line = |row: &search::results::Row| {
        let hit = &matches[row.hits.start];
        match &row.item {
            Item::Folder { name, .. } => format!("{name}/"),
            Item::File => format!("{} {}", name(&hit.path), row.hits.len()),
            Item::Hit => format!(" {}:{}", hit.start.line + 1, hit.start.character + 1),
        }
    };
    app.found.results.rows().iter().map(line).collect()
}

fn found(app: &Workbench, count: usize) -> bool {
    !app.search.searching && !app.search.applying && app.search.matches.len() == count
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
    let (folder, there) = &folder();
    let run = |cx: &mut AsyncApp, id: &'static str| {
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
    let go = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let row = rows(app).iter().position(|row| row == text);
                let row = row.unwrap_or_else(|| panic!("{text}: {:?}", rows(app)));
                let key = app.found.results.rows()[row].key(&app.search.matches);
                app.found.results.choose(key.unwrap());
                w.focus(&app.found.focus, cx);
                cx.notify();
            })
            .unwrap();
        draw(cx, "");
    };
    let place = |app: &Workbench, cx: &App| {
        let doc = app.tabs.get(app.active)?.doc()?;
        let (start, end) = doc.current_selection(cx);
        let at = |pos: Pos| (pos.line + 1, pos.character + 1);
        Some((doc.path.clone()?, at(start), at(end)))
    };
    let read = |name: &str| fs::read_to_string(there.join(name)).unwrap();
    let typed_name = |cx: &mut AsyncApp, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = app.query.clone();
                query.update(cx, |query, cx| query.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let titles = |app: &Workbench| {
        let titles = app.choices.iter().map(|row| row.title.clone());
        titles.collect::<Vec<_>>()
    };

    wait_for!(|app: &Workbench, cx: &App| {
        app.distant.reach() == Reach::Here && answers::done(cx) && !app.trust.prompting
    });

    // The files over there, without those that Git ignores.
    key(cx, "cmd-shift-f");
    typed(cx, |app| &app.search.query, "cat");
    wait_for!(|app: &Workbench, _: &App| found(app, 8));
    let all = [
        "top.txt 1",
        " 3:3",
        "guide.md 3",
        " 1:3",
        " 3:1",
        " 4:1",
        "cat.ts 3",
        " 1:7",
        " 2:14",
        " 2:20",
        "dog.ts 1",
        " 1:14",
    ];
    draw(cx, "remote-search");
    view.read_with(cx, |app, _| {
        assert_eq!(rows(app), all);
        assert_eq!(app.search.result_summary(), "8 results in 4 files");
        assert!(
            app.search
                .matches
                .iter()
                .all(|hit| hit.path.starts_with(folder))
        );
    });
    typed(cx, |app| &app.search.include, "src");
    wait_for!(|app: &Workbench, _: &App| found(app, 4));
    typed(cx, |app| &app.search.include, "");
    wait_for!(|app: &Workbench, _: &App| found(app, 8));

    // A closed file comes first, then its match is selected.
    go(cx, " 3:3");
    key(cx, "enter");
    let top = folder.join("top.txt");
    wait_for!(|app: &Workbench, cx: &App| {
        place(app, cx) == Some((top.clone(), (3, 3), (3, 6)))
    });

    // The open file counts with the text of its editor.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |state, cx| state.replace_all("cat cat\n", w, cx));
        })
        .unwrap();
    run(cx, "search.action.refreshSearchResults");
    wait_for!(|app: &Workbench, _: &App| found(app, 9));
    assert_eq!(read("top.txt"), FILES[3].1);
    run(cx, "save");
    wait_for!(|_: &Workbench, _: &App| read("top.txt") == "cat cat\n");

    // Another program changes a file, so nothing is replaced in it.
    key(cx, "cmd-shift-h");
    typed(cx, |app| &app.search.replacement, "bird");
    let ready = |app: &Workbench| {
        app.search
            .matches
            .iter()
            .all(|hit| hit.replacement.is_some())
    };
    wait_for!(|app: &Workbench, _: &App| found(app, 9) && ready(app));
    write(there, "docs/guide.md", "# Cat guide\n");
    go(cx, "guide.md 3");
    key(cx, "cmd-shift-enter");
    wait_for!(|app: &Workbench, _: &App| {
        let text = "guide.md changed. Refresh Search before replacing.";
        let mut said = app.notices.list.items().iter();
        said.any(|notice| notice.text.raw.ends_with(text))
    });
    assert_eq!(read("docs/guide.md"), "# Cat guide\n");
    wait_for!(|app: &Workbench, _: &App| found(app, 7) && ready(app));

    // A preview, one file and then the rest are replaced over there.
    go(cx, " 1:14");
    key(cx, "space");
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.front_tab(),
        Some(Tab::Diff(diff, _)) if diff.new_text() == "const dog = 'bird chaser';\n"
    ));
    draw(cx, "remote-search-replace");
    go(cx, "dog.ts 1");
    key(cx, "cmd-shift-enter");
    wait_for!(|app: &Workbench, _: &App| found(app, 6));
    assert_eq!(read("src/dog.ts"), "const dog = 'bird chaser';\n");
    view.update(cx, |app, cx| {
        app.write_preference(false, "search.useReplacePreview", json!(false), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    let question = "Replace 6 occurrences across 3 files with 'bird'?";
    cx.update(|cx| answers::expect(cx, question, "Replace"));
    key(cx, "cmd-alt-enter");
    wait_for!(|app: &Workbench, cx: &App| found(app, 0) && answers::done(cx));
    for (name, text) in [
        ("top.txt", "bird bird\n"),
        ("docs/guide.md", "# bird guide\n"),
        (
            "src/cat.ts",
            "const bird = 'tabby';\nexport const bird = bird;\n",
        ),
        ("built/out.js", "cat\n"),
    ] {
        assert_eq!(read(name), text, "{name}");
    }
    draw(cx, "remote-search-replaced");
    run(cx, "closeReplaceInFilesWidget");

    // Quick Open knows the names over there, and the text in the files.
    run(cx, "workbench.action.closeAllEditors");
    key(cx, "cmd-p");
    typed_name(cx, "guide");
    wait_for!(|app: &Workbench, _: &App| titles(app) == ["guide.md"]);
    draw(cx, "remote-search-names");
    key(cx, "enter");
    let guide = folder.join("docs/guide.md");
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| { remote::there(path) == remote::there(&guide) }));
    key(cx, "cmd-p");
    typed_name(cx, "only-here");
    wait_for!(|app: &Workbench, _: &App| !titles(app).iter().any(|row| row.contains("only")));
    // One that searches leave out opens by its path.
    typed_name(cx, "built/out.js:1:2");
    wait_for!(|app: &Workbench, _: &App| titles(app).iter().any(|row| row == "out.js"));
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        place(app, cx).is_some_and(|(path, start, _)| path.ends_with("out.js") && start == (1, 2))
    });
    key(cx, "cmd-p");
    typed_name(cx, "%chaser");
    wait_for!(|app: &Workbench, _: &App| {
        titles(app).iter().any(|row| row.contains("bird chaser"))
    });
    draw(cx, "remote-search-text");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        app.picker.is_none()
            && place(app, cx).is_some_and(|(path, start, end)| {
                path.ends_with("dog.ts") && (start, end) == ((1, 19), (1, 25))
            })
    });

    // Explorer finds names in closed folders, also what Git ignores.
    let names = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_side(Sidebar::Explorer, w, cx);
                app.find_in_files_tree(tree_find::FIND, w, cx);
                if !app.filters_files() {
                    app.find_in_files_tree(tree_find::MODE, w, cx);
                }
            })
            .unwrap();
        typed(cx, |app| &app.explorer.find.input, text);
    };
    let tree = |app: &Workbench| {
        let rows = app.workspace.rows().iter();
        let rows = rows.filter_map(|row| row.path.strip_prefix(folder).ok());
        let rows = rows.map(|path| path.to_str().unwrap().replace('\\', "/"));
        match app.explorer.find.searching() {
            true => vec![],
            false => rows.collect::<Vec<_>>(),
        }
    };
    names(cx, "out");
    wait_for!(|app: &Workbench, _: &App| tree(app) == ["built", "built/out.js"]);
    names(cx, "o");
    wait_for!(|app: &Workbench, _: &App| {
        tree(app)
            == [
                "built",
                "built/out.js",
                "docs",
                "src",
                "src/dog.ts",
                ".gitignore",
                "top.txt",
            ]
    });
    draw(cx, "remote-search-tree");
    names(cx, "owl");
    wait_for!(|app: &Workbench, _: &App| {
        app.explorer
            .find
            .found
            .as_ref()
            .is_some_and(|found| found.is_empty())
            && !app.explorer.find.searching()
    });
    // A new file over there shows up while the search is open.
    write(there, "docs/deep/owl.txt", "");
    wait_for!(
        |app: &Workbench, _: &App| tree(app) == ["docs", "docs/deep", "docs/deep/owl.txt"]
            || tree(app) == ["docs/deep", "docs/deep/owl.txt"]
    );
    fs::remove_file(there.join("docs/deep/owl.txt")).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.find_in_files_tree(tree_find::CLOSE, w, cx)
        })
        .unwrap();
    draw(cx, "");

    // The results in an editor lead to their files.
    typed(cx, |app| &app.search.query, "bird");
    wait_for!(|app: &Workbench, _: &App| found(app, 7));
    run(cx, "search.action.openInEditor");
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Search(page)) if page.doc.text.contains("7 results - 4 files")
    ));
    draw(cx, "remote-search-editor");
    view.read_with(cx, |app, _| {
        let Some(Tab::Search(page)) = app.tabs.get(app.active) else {
            unreachable!()
        };
        assert!(!page.doc.text.contains(['\0', '\u{fffd}']));
        assert!(page.doc.text.contains("\ndocs/guide.md:\n"));
    });

    // The search gets a file over there. What changes later goes there, too.
    let file = &folder.join("birds.code-search");
    let page = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Search(page)) if page.path() == Some(file) => {
            Some((page.dirty, page.stuck, page.doc.text.to_string()))
        }
        _ => None,
    };
    let edit = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let Some(Tab::Search(page)) = app.tabs.get(app.active) else {
                    unreachable!()
                };
                let state = page.doc.editor.clone();
                w.focus(&state.focus_handle(cx), cx);
                state.update(cx, |state, cx| {
                    state.set_selected_range(0..0, cx);
                    state.insert(text, w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    view.update(cx, |app, _| {
        let place = Some(folder.join("birds"));
        app.saves.destinations.push_back(place);
    });
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| page(app).is_some_and(|(dirty, ..)| !dirty));
    let written = read("birds.code-search");
    assert!(
        written.starts_with("# Query: bird\n# ContextLines: 1\n\n7 results - 4 files\n"),
        "{written}"
    );
    edit(cx, "Mine: ");
    assert!(view.read_with(cx, |app, _| page(app).unwrap().0));
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| page(app).is_some_and(|(dirty, ..)| !dirty));
    let written = read("birds.code-search");
    assert!(written.starts_with("# Query: bird\n# ContextLines: 1\n\nMine: 7 results"));
    draw(cx, "remote-search-saved");

    // Another program was faster. Both texts stay until the user decides.
    let theirs = "# Query: other\n\nTheirs\n";
    write(there, "birds.code-search", theirs);
    edit(cx, "Again: ");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| page(app).is_some_and(|(_, stuck, _)| stuck));
    assert!(view.read_with(cx, |app, _| page(app).unwrap().0));
    assert_eq!(read("birds.code-search"), theirs);
    draw(cx, "remote-search-conflict");
    let question = "Revert Search: birds to the version on disk?";
    cx.update(|cx| answers::expect(cx, question, "Revert"));
    run(cx, "revert");
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx)
        && page(app) == Some((false, false, "Theirs\n".to_owned())));

    // It opens as a search again.
    run(cx, "close");
    assert!(view.read_with(cx, |app, _| page(app).is_none()));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(file, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| page(app).is_some_and(|(.., text)| text == "Theirs\n"));
    view.read_with(cx, |app, cx| {
        let Some(Tab::Search(page)) = app.tabs.get(app.active) else {
            unreachable!()
        };
        assert_eq!(page.search.settings(cx).term, "other");
    });

    // Without a connection a search says so.
    let go_on = view.read_with(cx, |app, _| app.distant.crash());
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Lost);
    view.update(cx, |app, _| go_on(&mut app.distant));
    typed(cx, |app| &app.search.query, "cat");
    wait_for!(|app: &Workbench, _: &App| {
        let error = app.search.error.as_deref();
        error == Some("This window isn't connected to Test: box.")
    });
    draw(cx, "remote-search-lost");

    // This computer has its files as they were.
    for (name, _) in FILES {
        assert_eq!(fs::read_to_string(root.join(name)).unwrap(), HERE);
    }
    println!(
        "Verified searches on another computer: results, a changed and an open file, replacements, names and text in Quick Open, names in Explorer, a Search Editor and its file, a lost connection, and nothing of this computer."
    );
}
