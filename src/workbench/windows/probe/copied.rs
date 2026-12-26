//! Files that are copied in an Explorer and pasted into texts, cells and
//! other windows.
use super::files::told;
use super::*;
use crate::{remote, workbench::clipboard};

const EXTENSION: &str = "examples/notebook-extension";

fn keys(cx: &mut AsyncApp, item: &Item, keys: &[&'static str]) {
    for key in keys {
        item.0
            .update(cx, |_, w, cx| {
                w.dispatch_keystroke(smoke::keystroke(key, cx), cx)
            })
            .unwrap();
        draw(cx, item, "");
    }
}

/// Put the cursor of the Explorer on the file, and take others along.
fn select(cx: &mut AsyncApp, item: &Item, paths: &[&Path]) {
    with(cx, item, |app, w, cx| {
        for path in paths {
            app.workspace.reveal(path);
        }
        app.explorer.selection.single(Some(paths[0].to_owned()));
        for path in &paths[1..] {
            app.explorer
                .selection
                .pick(&app.workspace, path, true, false);
        }
        w.focus(&app.explorer.focus, cx);
    });
    draw(cx, item, "");
}

/// A place in the first line.
fn at(character: usize) -> Pos {
    Pos { line: 0, character }
}

fn text(app: &Workbench, cx: &App) -> Option<String> {
    let editor = app.tabs.get(app.active)?.text_editor()?;
    Some(editor.read(cx).value().to_string())
}

async fn reads(cx: &mut AsyncApp, item: &Item, expected: &str) {
    settled(cx, expected, |cx| {
        text(item.1.read(cx), cx).as_deref() == Some(expected)
    })
    .await;
    draw(cx, item, "");
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let (one, two) = (base.join("one"), base.join("two"));
    fs::create_dir_all(one.join("deep")).unwrap();
    fs::create_dir_all(&two).unwrap();
    let (first, second) = (one.join("a.txt"), one.join("deep").join("b.txt"));
    for path in [&first, &second] {
        fs::write(path, "copied\n").unwrap();
    }
    for name in ["list.txt", "cells.gpnb"] {
        let cells = json!({"cells":[{"language":"plaintext","text":"file: "}]}).to_string();
        let text = if name == "list.txt" {
            "files: \n"
        } else {
            &cells
        };
        fs::write(one.join(name), text).unwrap();
    }
    fs::write(two.join("other.txt"), "\n").unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let launch = |folder: &Path| Launch {
        project: workspace::Project::open(vec![folder.to_owned()]).unwrap(),
        files: vec![],
        extensions: vec![here.join(EXTENSION)],
        disable_extensions: false,
    };
    let start_at = launch(&one);
    cx.update(|cx| start(start_at, Default::default(), false, None, cx));
    let window = count(cx, 1, "the first window").await.remove(0);
    let runs = |app: &Workbench| app.host.is_some() && app.is_loaded("code-gpui.text-notebook");
    settled(cx, "the host", |cx| runs(window.1.read(cx))).await;

    // The relative paths go to the cursor, and other programs get the full ones.
    select(cx, &window, &[&first, &second]);
    keys(cx, &window, &["cmd-c"]);
    let full = format!("{} {}", second.display(), first.display());
    let copied = cx.update(|cx| clipboard::get(cx).unwrap().text());
    assert_eq!(copied.as_deref(), Some(full.as_str()));
    let list = one.join("list.txt");
    with(cx, &window, |app, w, cx| {
        app.open_file(&list, None, w, cx);
        app.set_selection(app.active, at(7), at(7), cx);
    });
    draw(cx, &window, "");
    keys(cx, &window, &["cmd-v"]);
    reads(cx, &window, "files: deep/b.txt a.txt\n").await;
    // The button below the text has another way.
    settled(cx, "the button", |cx| {
        window.1.read(cx).extension_paste.choices.is_some()
    })
    .await;
    draw(cx, &window, "copied-files-text");
    keys(cx, &window, &["cmd-."]);
    settled(cx, "the ways to paste", |cx| {
        let app = window.1.read(cx);
        let mut rows = app.choices.iter();
        app.picker.is_some() && rows.any(|row| row.title == "Insert Paths")
    })
    .await;
    draw(cx, &window, "copied-files-ways");
    with(cx, &window, |app, w, cx| {
        let mut rows = app.choices.iter();
        let row = rows.position(|row| row.title == "Insert Paths").unwrap();
        app.choose(row, w, cx);
    });
    reads(cx, &window, &format!("files: {full}\n")).await;
    keys(cx, &window, &["cmd-z"]);
    reads(cx, &window, "files: \n").await;

    // Escape in the Explorer forgets what was cut.
    select(cx, &window, &[&first]);
    keys(cx, &window, &["cmd-x"]);
    assert_eq!(
        cx.update(|cx| clipboard::files::files(cx)),
        std::slice::from_ref(&first)
    );
    keys(cx, &window, &["escape"]);
    assert!(cx.update(|cx| clipboard::files::files(cx)).is_empty());

    // A cell of a notebook takes them as well.
    let cells = one.join("cells.gpnb");
    with(cx, &window, |app, w, cx| {
        app.open_notebook(&cells, w, cx);
    });
    settled(cx, "the notebook", |cx| {
        let app = window.1.read(cx);
        app.notebook_index(&cells) == Some(app.active)
    })
    .await;
    draw(cx, &window, "");
    select(cx, &window, &[&second]);
    keys(cx, &window, &["cmd-c"]);
    with(cx, &window, |app, w, cx| {
        let editor = app.tabs[app.active].book().unwrap().texts().next();
        let editor = editor.unwrap().editor.clone();
        let editor = app.go_into_cell(&editor, w, cx).unwrap();
        editor.update(cx, |state, cx| {
            state.set_selections(vec![(6..6, false)], cx);
        });
    });
    draw(cx, &window, "");
    keys(cx, &window, &["cmd-v"]);
    reads(cx, &window, "file: deep/b.txt").await;
    draw(cx, &window, "copied-files-cell");

    // Another window copies them into its folder without a question.
    let next = workspace::Project::open(vec![two.clone()]);
    with(cx, &window, |app, w, cx| {
        app.open_project(next, Place::New, w, cx);
    });
    let windows = count(cx, 2, "the second window").await;
    let mut windows = windows.into_iter();
    let other = windows.find(|item| item.0 != window.0).unwrap();
    settled(cx, "its session", |cx| other.1.read(cx).session.is_some()).await;
    let text = two.join("other.txt");
    select(cx, &other, &[&text]);
    keys(cx, &other, &["cmd-v"]);
    let copy = two.join("b.txt");
    settled(cx, "the copy", |cx| {
        copy.is_file() && !other.1.read(cx).explorer.busy()
    })
    .await;
    assert!(second.is_file());
    draw(cx, &other, "copied-files-window");
    // The files aren't in the folder of this window.
    with(cx, &other, |app, w, cx| {
        app.open_file(&text, None, w, cx);
        app.set_selection(app.active, at(0), at(0), cx);
    });
    draw(cx, &other, "");
    keys(cx, &other, &["cmd-v"]);
    reads(cx, &other, &format!("{}\n", second.display())).await;

    // What one window cuts is a copy for the others. Afterwards it is moved.
    select(cx, &window, &[&second]);
    keys(cx, &window, &["cmd-x"]);
    let again = two.join("b copy.txt");
    select(cx, &other, &[&text]);
    keys(cx, &other, &["cmd-v"]);
    settled(cx, "another copy", |cx| {
        again.is_file() && !other.1.read(cx).explorer.busy()
    })
    .await;
    assert!(second.is_file());
    select(cx, &window, &[&first]);
    keys(cx, &window, &["cmd-v"]);
    let moved = one.join("b.txt");
    settled(cx, "the moved file", |cx| {
        moved.is_file() && !second.exists() && !window.1.read(cx).explorer.busy()
    })
    .await;
    assert!(cx.update(|cx| clipboard::files::files(cx)).is_empty());
    let nothing = window
        .1
        .read_with(cx, |app, cx| app.outside_files(cx).is_none());
    assert!(nothing);

    // Files of another computer stay there.
    let far = remote::path("test+box", "/work/c.txt").unwrap();
    cx.update(|cx| clipboard::files::put_files(&[far], cx));
    keys(cx, &window, &["cmd-v"]);
    told(cx, &window, "These files are on another computer.").await;
    println!(
        "Verified files that are copied in Explorer and pasted into texts, cells, folders and other windows, as short and full paths, and what is cut."
    );
}
