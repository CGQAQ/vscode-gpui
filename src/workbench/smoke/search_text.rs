//! The results of a Search Editor are a text: cursors, changes, Undo, Find,
//! folding, links, definitions, the view of an extension and saving.
use super::*;
use crate::workbench::search_editor::{self as editor, Editor};
use gpui::AsyncApp;

const LONG: usize = 1_500;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("found");
    fs::create_dir_all(base.join("src")).unwrap();
    let long = format!("{}needle end\n", "x".repeat(LONG));
    for (name, text) in [
        ("src/one.rs", "fn main() {\n    let needle = 1;\n}\n"),
        ("src/long.txt", long.as_str()),
        ("top.md", "# top\nneedle needle\nlast\nother\n\nneedle\n"),
    ] {
        fs::write(base.join(name), text).unwrap();
    }
    let extension = root.with_file_name("found-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"found","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window, workspace } = require('vscode');
const { writeFileSync } = require('node:fs');
const { join } = require('node:path');
const write = (name, value) => writeFileSync(join(__dirname, name), JSON.stringify(value));
exports.activate = context => {
  const changes = [];
  context.subscriptions.push(
  workspace.onDidChangeTextDocument(e => e.document.languageId === 'search-result' && changes.push(e.contentChanges.length)),
  commands.registerCommand('found.look', () => {
    const { document, selection } = window.activeTextEditor;
    write('seen.json', {
      scheme: document.uri.scheme, language: document.languageId, dirty: document.isDirty,
      text: document.getText(), line: selection.active.line, changed: changes.length > 0,
    });
  }));
  write('ready.json', true);
};
",
    )
    .unwrap();
    Launch {
        files: vec![base.join("top.md").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![extension],
    }
}

fn active(app: &Workbench) -> &Editor {
    let Some(Tab::Search(page)) = app.tabs.get(app.active) else {
        panic!("Expected a Search Editor")
    };
    page
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition);
            draw(cx, "");
        };
    }
    cx.update(answers::install);
    let base = root.with_file_name("found");
    let (one, top) = (base.join("src").join("one.rs"), base.join("top.md"));
    let long = base.join("src").join("long.txt");
    let extension = root.with_file_name("found-extension");
    let told = |name: &str| -> Option<Value> {
        serde_json::from_str(&fs::read_to_string(extension.join(name)).ok()?).ok()
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let text = |cx: &mut AsyncApp| view.read_with(cx, |app, _| active(app).doc.text.to_string());
    let selected = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = app.tabs[app.active].editor().unwrap().read(cx);
            let ranges = state.selections().into_iter();
            ranges.map(|(range, _)| range).collect::<Vec<_>>()
        })
    };
    // Put the cursor in front of some text of the results.
    let place = |cx: &mut AsyncApp, word: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let page = active(app);
                let at = page.doc.text.find(word).unwrap();
                let state = page.doc.editor.clone();
                w.focus(&state.focus_handle(cx), cx);
                state.update(cx, |state, cx| state.set_selected_range(at..at, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let bounds = |cx: &mut AsyncApp, word: &str| {
        view.read_with(cx, |app, cx| {
            let page = active(app);
            let at = page.doc.text.find(word).unwrap();
            let state = page.doc.editor.read(cx);
            let place = state.range_to_bounds(&(at..at)).unwrap();
            (f32::from(place.left()) + 2., f32::from(place.center().y))
        })
    };
    // The file in front with the line and the column of its cursor.
    let at = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = app.tabs[app.active].editor().unwrap().read(cx);
            let at = Pos::at(state.text(), state.cursor());
            let path = app.active_path().map(Path::to_owned);
            (path, at.line, at.character)
        })
    };
    let search = |cx: &mut AsyncApp, term: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = active(app).search.query.clone();
                w.focus(&query.focus_handle(cx), cx);
                query.update(cx, |input, cx| input.replace_all(term, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };

    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded("fixture.found") && told("ready.json").is_some()
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let fields = json!({"query": "needle", "contextLines": 1, "triggerSearch": true});
            app.native_command(editor::NEW, &fields, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| !active(app).marks.is_empty());
    let skipped = LONG - 200;
    let results = [
        "5 results - 3 files\n\ntop.md:\n  1  # top\n  2: needle needle\n  3  last\n".to_owned(),
        "\n  5  \n  6: needle\n\n".to_owned(),
        format!(
            "src/long.txt:\n  1: ⟪ {skipped} characters skipped ⟫{}needle end\n\n",
            "x".repeat(200)
        ),
        "src/one.rs:\n  1  fn main() {\n  2:     let needle = 1;\n  3  }\n".to_owned(),
    ]
    .concat()
    .replace("src/", &format!("src{}", std::path::MAIN_SEPARATOR));
    assert_eq!(text(cx), results);
    view.read_with(cx, |app, _| {
        let page = active(app);
        assert!(!page.dirty && page.title == "Search: needle");
        let marked = page.marks.iter().map(|mark| &page.doc.text[mark.clone()]);
        assert!(marked.count() == 5 && page.path().is_none());
    });
    // Names, numbers and the code of each language have colors.
    wait_for!(|app: &Workbench, _: &App| {
        let key = active(app).doc.key().unwrap();
        let colors = app.layers.tokens.answer(key);
        colors.is_some_and(|(names, _)| names.len() > 4)
    });
    cx.background_executor()
        .timer(Duration::from_millis(200))
        .await;
    draw(cx, "search-text");

    // An extension has the same text as the editor in front.
    place(cx, "  2: needle");
    view.read_with(cx, |app, _| app.execute("found.look"));
    wait_for!(|_: &Workbench, _: &App| told("seen.json").is_some());
    let seen = told("seen.json").unwrap();
    assert_eq!(seen["scheme"], "search-editor");
    assert_eq!(seen["language"], "search-result");
    assert_eq!(seen["text"], json!(results));
    assert_eq!((&seen["line"], &seen["dirty"]), (&json!(4), &json!(false)));
    assert_eq!(seen["changed"], true);

    // All matches at once take what is typed, and one step takes it back.
    key(cx, "cmd-shift-l");
    let marks = view.read_with(cx, |app, _| active(app).marks.to_vec());
    assert_eq!(selected(cx), marks);
    draw(cx, "search-text-all");
    key(cx, "n");
    assert_eq!(text(cx), results.replace("needle", "n"));
    view.read_with(cx, |app, _| assert!(active(app).dirty));
    key(cx, "cmd-z");
    assert_eq!(text(cx), results);
    assert_eq!(selected(cx), marks);

    // Find works in the results, and Escape leads back to the query.
    place(cx, "5 results");
    key(cx, "cmd-f");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let finder = app.active_finder(cx).unwrap();
            let query = finder.query.clone();
            query.update(cx, |input, cx| input.replace_all("last", w, cx));
        })
        .unwrap();
    key(cx, "enter");
    let last = results.find("last").unwrap();
    let found = last..last + 4;
    assert_eq!(selected(cx), [found]);
    key(cx, "escape");
    key(cx, "escape");
    let in_query = view.downgrade().update_in(cx, |app, w, cx| {
        active(app).search.query.focus_handle(cx).is_focused(w)
    });
    assert!(in_query.unwrap());

    // A file folds with all its lines.
    command(cx, "editor.foldAll");
    view.read_with(cx, |app, cx| {
        let state = active(app).doc.editor.read(cx);
        let map = state.display_map();
        let folded = map.folded_ranges().iter().map(|fold| fold.start_line);
        let folded: Vec<_> = folded.collect();
        assert!(
            [2, 10, 13].iter().all(|line| folded.contains(line)),
            "{folded:?}"
        );
    });
    draw(cx, "search-text-folded");
    command(cx, "editor.unfoldAll");

    // The extension of VS Code for this language knows where a line leads.
    place(cx, "needle = 1");
    key(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(one.as_path()));
    assert_eq!(at(cx), (Some(one.clone()), 1, 8));
    command(cx, editor::OPEN);
    key(cx, "escape");

    // Undo does not bring marks back, but the same search does.
    command(cx, editor::RERUN);
    wait_for!(|app: &Workbench, _: &App| *active(app).marks == marks);
    assert_eq!(text(cx), results);

    // A click in a shortened line leads to the right letter.
    place(cx, "1: ⟪");
    key(cx, "f4");
    let end = results.find("needle end").unwrap();
    let found = end..end + 6;
    assert_eq!(selected(cx), std::slice::from_ref(&found));
    wait_for!(|app: &Workbench, cx: &App| {
        let state = active(app).doc.editor.read(cx);
        let found = state.range_to_bounds(&found);
        found.is_some_and(|found| found.right() < state.input_bounds().right())
    });
    draw(cx, "search-text-long");
    let (x, y) = bounds(cx, "needle end");
    click(cx, x, y, 1);
    click(cx, x, y, 2);
    draw(cx, "");
    assert_eq!(at(cx), (Some(long.clone()), 0, LONG));

    // A new search replaces the text, and Undo brings the old one back.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.recent_search_editor().unwrap();
            app.activate(ix, w, cx);
        })
        .unwrap();
    search(cx, "other");
    wait_for!(|app: &Workbench, _: &App| active(app).marks.len() == 1);
    let other = "1 result - 1 file\n\ntop.md:\n  3  last\n  4: other\n  5  \n";
    assert_eq!(text(cx), other);
    place(cx, "4: other");
    key(cx, "cmd-z");
    assert_eq!(text(cx), results);
    key(cx, "cmd-shift-z");
    assert_eq!(text(cx), other);

    // What someone writes belongs to the file.
    place(cx, "top.md");
    key(cx, "x");
    let changed = other.replace("top.md", "xtop.md");
    assert_eq!(text(cx), changed);
    const ASK: &str = "Do you want to save the changes you made to Search: other?";
    cx.update(|cx| answers::expect(cx, ASK, "Cancel"));
    command(cx, "close");
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    assert_eq!(text(cx), changed);
    let file = base.join("kept.code-search");
    view.update(cx, |app, _| {
        assert_eq!(active(app).file_name, "other.code-search");
        app.saves.destinations.push_back(Some(file.clone()));
    });
    cx.update(|cx| answers::expect(cx, ASK, "Save"));
    command(cx, "close");
    wait_for!(|app: &Workbench, _: &App| {
        !app.tabs.iter().any(|tab| matches!(tab, Tab::Search(_)))
    });
    let saved = format!("# Query: other\n# ContextLines: 1\n\n{changed}");
    assert_eq!(fs::read_to_string(&file).unwrap(), saved);

    // Its text comes back as it was. A new search writes a new one.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&file, None, w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    draw(cx, "search-text-saved");
    assert_eq!(text(cx), changed);
    view.read_with(cx, |app, _| {
        let page = active(app);
        assert!(!page.dirty && page.title == "Search: kept");
    });
    key(cx, "cmd-shift-r");
    wait_for!(|app: &Workbench, _: &App| active(app).marks.len() == 1);
    assert_eq!(text(cx), other);
    view.read_with(cx, |app, _| assert!(active(app).dirty));
    place(cx, "4: other");
    key(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(top.as_path()));
    assert_eq!(at(cx).1, 3);
    println!(
        "Verified a Search Editor as a text: cursors, changes, Undo, Find, folding, definitions, shortened lines, extensions, and saving what someone wrote."
    );
}
