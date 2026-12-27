//! Search in folders of an extension: one that knows how to search there, and
//! one where only open files can be searched.
use super::{
    computers::able,
    starting::call,
    virtual_folders::{at, keys, open, package, row, run, select, shown},
    *,
};
use crate::{installed, remote};

const TODAY: &str = "drawer:/notes/today.txt";
const LATER: &str = "drawer:/notes/later.txt";

fn fill(cx: &mut AsyncApp, item: &Item, include: &str, query: &str) {
    with(cx, item, |app, w, cx| {
        for (input, text) in [
            (app.search.include.clone(), include.to_owned()),
            (app.search.query.clone(), query.to_owned()),
        ] {
            input.update(cx, |input, cx| input.set_value(text, w, cx));
        }
        app.run_search(cx);
    });
    draw(cx, item, "");
}

/// The files with matches, in the order of the view.
fn found(app: &Workbench) -> Vec<String> {
    let hits = app.search.matches.iter();
    let mut files: Vec<_> = hits.map(|hit| remote::uri(&hit.path).unwrap()).collect();
    files.dedup();
    files
}

fn finds(files: &'static [&'static str]) -> impl Fn(&Workbench, &App) -> bool {
    move |app, _| !app.search.searching && found(app) == files
}

/// Type into the list that is open.
pub(super) fn type_in(cx: &mut AsyncApp, item: &Item, text: &str) {
    with(cx, item, |app, w, cx| {
        let query = app.query.clone();
        query.update(cx, |query, cx| query.replace_all(text.to_owned(), w, cx));
    });
    draw(cx, item, "");
}

fn lists(row: &'static str) -> impl Fn(&Workbench, &App) -> bool {
    move |app, _| app.picker.is_some() && app.choices.iter().any(|choice| choice.title == row)
}

pub(super) fn shows(uri: &'static str, text: &'static str) -> impl Fn(&Workbench, &App) -> bool {
    move |app, _| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        app.active_path() == Some(&at(app, uri)) && doc.is_some_and(|doc| doc.text == text)
    }
}

/// Searches for a name above the tree, which hides everything else.
fn names(cx: &mut AsyncApp, item: &Item, text: &'static str) {
    with(cx, item, |app, w, cx| {
        app.show_side(Sidebar::Explorer, w, cx);
        w.focus(&app.explorer.focus, cx);
        app.find_in_files_tree(tree_find::FIND, w, cx);
        if !app.filters_files() {
            app.find_in_files_tree(tree_find::MODE, w, cx);
        }
        let input = app.explorer.find.input.clone();
        input.update(cx, |input, cx| {
            input.set_value("", w, cx);
            input.insert(text, w, cx);
        });
    });
    draw(cx, item, "");
}

fn rows(app: &Workbench) -> Vec<String> {
    if app.explorer.find.searching() || app.explorer.find.query.is_empty() {
        return vec![];
    }
    let rows = app.workspace.rows().iter();
    rows.filter_map(|row| remote::uri(&row.path)).collect()
}

pub(super) async fn exercise(cx: &mut AsyncApp) {
    let set = installed::without_folder().unwrap();
    fs::create_dir_all(&set).unwrap();
    fs::write(set.join("test.drawers.vsix"), package()).unwrap();
    let folder = "drawer:/";
    cx.update(|cx| start(able(), Default::default(), true, None, cx));
    drop(count(cx, 1, "the first window").await);
    let args = ["-r", "--folder-uri", folder].map(Into::into);
    drop(call(cx, "", args.into()).await);
    let item = shown(cx, folder, "the folder of the extension", |app, _| {
        row(app, "drawer:/notes")
    })
    .await;

    // The extension finds texts in files that nobody has opened. The text of
    // an open one is what the editor shows.
    command(cx, &item, find_view::FIND);
    fill(cx, &item, "", "i");
    shown(cx, folder, "the matches of the extension", |app, _| {
        let all = ["drawer:/.vscode/settings.json", LATER, TODAY];
        !app.search.searching && found(app) == all && app.search.note.is_none()
    })
    .await;
    draw(cx, &item, "virtual-search");
    open(cx, &item, TODAY);
    shown(cx, folder, "the file", shows(TODAY, "Milk\nBread\n")).await;
    write_text(cx, &item, "Bread\n");
    fill(cx, &item, "*.txt", "i");
    shown(cx, folder, "one file less", finds(&[LATER])).await;
    write_text(cx, &item, "Paint, more paint\n");
    fill(cx, &item, "", "paint");
    shown(cx, folder, "both files", finds(&[LATER, TODAY])).await;

    // A replacement changes the closed file through the extension.
    expect(
        cx,
        &[(
            "Replace 3 occurrences across 2 files with 'glue'?",
            "Replace",
        )],
    );
    command(cx, &item, "search.replace");
    with(cx, &item, |app, w, cx| {
        app.write_preference(false, "search.useReplacePreview", json!(false), cx)
            .unwrap();
        app.apply_settings(cx);
        let input = app.search.replacement.clone();
        input.update(cx, |input, cx| input.set_value("glue", w, cx));
    });
    fill(cx, &item, "", "paint");
    shown(cx, folder, "what would change", |app, _| {
        let mut hits = app.search.matches.iter();
        let glue = Some("glue");
        !app.search.searching && hits.all(|hit| hit.replacement.as_deref() == glue)
    })
    .await;
    with(cx, &item, |app, w, cx| app.review_replacements(w, cx));
    shown(cx, folder, "no match any more", |app, cx| {
        asked(cx) && finds(&[])(app, cx)
    })
    .await;
    open(cx, &item, LATER);
    shown(cx, folder, "the replaced text", shows(LATER, "glue\n")).await;
    open(cx, &item, TODAY);
    shown(
        cx,
        folder,
        "the text of the editor",
        shows(TODAY, "glue, more glue\n"),
    )
    .await;

    // Only a folder, and the results as a text.
    select(cx, &item, "drawer:/notes");
    command(cx, &item, file_commands::FIND);
    with(cx, &item, |app, _, cx| {
        assert_eq!(app.search.include.read(cx).value().as_ref(), "./notes");
    });
    fill(cx, &item, "./notes", "glue");
    shown(cx, folder, "matches in it", finds(&[LATER, TODAY])).await;
    command(cx, &item, "search.action.openInEditor");
    shown(cx, folder, "a Search Editor", |app, _| {
        let page = match app.tabs.get(app.active) {
            Some(Tab::Search(page)) => &page.doc.text,
            _ => return false,
        };
        page.contains("3 results - 2 files\n\nnotes/later.txt:\n  1: glue\n")
    })
    .await;
    draw(cx, &item, "virtual-search-editor");

    // Files by name and texts in lists.
    command(cx, &item, "workbench.action.closeAllEditors");
    with(cx, &item, |app, w, cx| app.quick_open("", w, cx));
    type_in(cx, &item, "read");
    shown(cx, folder, "a file by name", lists("read me.md")).await;
    draw(cx, &item, "virtual-search-names");
    keys(cx, &item, &["enter"]);
    let readme = "drawer:/read%20me.md";
    shown(cx, folder, "that file", shows(readme, "# Drawers\n")).await;
    with(cx, &item, |app, w, cx| app.quick_open("%", w, cx));
    type_in(cx, &item, "%GLUE");
    shown(cx, folder, "a text", lists("glue, more glue")).await;
    keys(cx, &item, &["escape"]);
    command(cx, &item, file_commands::COMPARE_WITH);
    type_in(cx, &item, "later");
    shown(cx, folder, "a file to compare with", lists("later.txt")).await;
    keys(cx, &item, &["enter"]);
    shown(cx, folder, "a comparison", |app, _| {
        matches!(app.front_tab(), Some(Tab::Diff(diff, _))
            if diff.new_text() == "glue\n" || diff.new_text() == "# Drawers\n")
    })
    .await;
    draw(cx, &item, "virtual-search-compared");

    // Names in the tree, also in folders that nobody has opened.
    names(cx, &item, "LATER");
    shown(cx, folder, "a name in a closed folder", |app, _| {
        rows(app) == ["drawer:/notes", LATER] && app.explorer.find.note().is_none()
    })
    .await;
    draw(cx, &item, "virtual-search-tree");
    names(cx, &item, "note");
    shown(cx, folder, "a folder by name", |app, _| {
        rows(app) == ["drawer:/notes"]
    })
    .await;
    command(cx, &item, tree_find::CLOSE);
    shown(cx, folder, "all files again", |app, _| {
        row(app, readme) && row(app, "drawer:/notes")
    })
    .await;

    // What goes wrong in the extension is a message below the fields.
    command(cx, &item, find_view::FIND);
    fill(cx, &item, "", "stuck");
    shown(cx, folder, "what went wrong", |app, _| {
        app.search.note.as_deref() == Some("This drawer is stuck.")
    })
    .await;

    // Nobody can search here. Open files still count.
    let glass = "glass:/";
    run(cx, &item, "open", json!([glass]));
    drop(item);
    let item = shown(cx, glass, "a folder of glass", |app, _| {
        row(app, "glass:/notes")
    })
    .await;
    command(cx, &item, find_view::FIND);
    fill(cx, &item, "", "paint");
    let note = "No extension can search in “/”, so only its open files were searched.";
    shown(cx, glass, "no matches and why", |app, _| {
        app.search.note.as_deref() == Some(note) && app.search.matches.is_empty()
    })
    .await;
    draw(cx, &item, "virtual-search-nobody");
    let paint = "glass:/notes/later.txt";
    open(cx, &item, paint);
    shown(cx, glass, "its text", shows(paint, "Paint\n")).await;
    fill(cx, &item, "", "paint");
    shown(cx, glass, "a match in an open file", |app, _| {
        app.search.note.as_deref() == Some(note) && found(app) == [paint]
    })
    .await;
    draw(cx, &item, "virtual-search-open");
    with(cx, &item, |app, w, cx| app.quick_open("", w, cx));
    type_in(cx, &item, "today");
    let missing = "No extension can find files in “/” by name. Explorer shows them.";
    shown(cx, glass, "why no file is found", lists(missing)).await;
    draw(cx, &item, "virtual-search-nameless");
    keys(cx, &item, &["escape"]);
    names(cx, &item, "read");
    let note =
        "No extension can find files in “/” by name, so only folders that were open before count.";
    shown(cx, glass, "a name that the tree has", |app, _| {
        rows(app) == ["glass:/read%20me.md"] && app.explorer.find.note() == Some(note)
    })
    .await;
    draw(cx, &item, "virtual-search-tree-nobody");
    println!(
        "Verified searches in folders of an extension: closed and open files, replacements, one folder, a Search Editor, files and texts in lists, names in Explorer, a comparison, an error, and a folder where only open files can be searched."
    );
}
