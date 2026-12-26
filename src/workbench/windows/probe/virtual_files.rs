//! Work with the files of an extension: copies, moves and drops, undo, Save
//! As, downloads, files that nobody can change, and settings of each folder.
use super::{
    computers::able,
    starting::call,
    virtual_folders::{at, keys, open, package, package_of, row, run, said, select, shown},
    *,
};
use crate::{installed, workbench::readonly::Reason};

/// The active editor has this file with this saved text.
fn shows(uri: &'static str, text: &'static str) -> impl Fn(&Workbench, &App) -> bool {
    move |app, _| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        app.active_path() == Some(&at(app, uri))
            && doc.is_some_and(|doc| doc.text == text && !doc.dirty())
    }
}

fn idle(app: &Workbench) -> bool {
    !app.explorer.busy()
}

/// The dialog has its rows.
fn ready(app: &Workbench, _: &App) -> bool {
    match &app.picker {
        Some(Picker::Path(dialog)) => dialog.busy.is_none() && !dialog.rows.is_empty(),
        _ => false,
    }
}

/// Type into the list that is open, in place of what is selected.
fn answer(cx: &mut AsyncApp, item: &Item, text: &str) {
    with(cx, item, |app, w, cx| {
        let query = app.query.clone();
        query.update(cx, |query, cx| query.replace(text.to_owned(), w, cx));
    });
    draw(cx, item, "");
    keys(cx, item, &["enter"]);
}

fn drop_on(cx: &mut AsyncApp, item: &Item, what: &str, folder: &str) {
    with(cx, item, |app, w, cx| {
        let (what, folder) = (at(app, what), at(app, folder));
        app.drop_into(&[what], &folder, w, cx);
    });
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let set = installed::without_folder().unwrap();
    fs::create_dir_all(&set).unwrap();
    fs::write(set.join("test.drawers.vsix"), package()).unwrap();
    let folder = "drawer:/";
    cx.update(|cx| start(able(), Default::default(), true, None, cx));
    drop(count(cx, 1, "the first window").await);
    let args = ["-r", "--folder-uri", folder].map(Into::into);
    drop(call(cx, "", args.into()).await);
    let item = shown(cx, folder, "the folder of the extension", |app, _| {
        row(app, "drawer:/notes") && row(app, "drawer:/read%20me.md")
    })
    .await;

    // An editor for some kinds of files comes to the folder too.
    let set = with(cx, &item, |app, _, _| {
        app.workspace.project.profile().unwrap()
    });
    let editors = package_of("examples/custom-editors");
    fs::write(set.join("code-gpui.custom-editors.vsix"), editors).unwrap();
    let restart = "Another window changed the extensions of ";
    shown(cx, folder, "the news about it", |app, _| said(app, restart)).await;
    with(cx, &item, |app, w, cx| {
        let news = app.notices.list.items().iter();
        let mut news = news.filter(|notice| notice.text.raw.starts_with(restart));
        let id = news.next_back().unwrap().id;
        app.press_notice(id, 0, w, cx);
    });
    shown(cx, folder, "another extension", |app, _| {
        app.is_loaded("code-gpui.custom-editors") && row(app, "drawer:/notes")
    })
    .await;

    // A copy gets a free name, and opens.
    let today = "drawer:/notes/today.txt";
    select(cx, &item, today);
    shown(cx, folder, "the folder below", |app, _| row(app, today)).await;
    command(cx, &item, "explorer.copy");
    command(cx, &item, "explorer.paste");
    let copy = "drawer:/notes/today%20copy.txt";
    shown(cx, folder, "a copy", |app, cx| {
        idle(app) && row(app, copy) && shows(copy, "Milk\nBread\n")(app, cx)
    })
    .await;
    // Undo takes it away, and Redo brings it back with its text.
    expect(
        cx,
        &[("Would you like to undo “Copy today copy.txt”?", "Yes")],
    );
    with(cx, &item, |app, w, cx| app.undo_files(false, w, cx));
    shown(cx, folder, "no copy", |app, _| idle(app) && !row(app, copy)).await;
    with(cx, &item, |app, w, cx| app.undo_files(true, w, cx));
    shown(cx, folder, "the copy again", |app, _| {
        idle(app) && row(app, copy)
    })
    .await;

    // An open editor goes along with its file.
    open(cx, &item, copy);
    shown(cx, folder, "its text", shows(copy, "Milk\nBread\n")).await;
    select(cx, &item, copy);
    command(cx, &item, "explorer.cut");
    select(cx, &item, folder);
    draw(cx, &item, "virtual-files-cut");
    command(cx, &item, "explorer.paste");
    let moved = "drawer:/today%20copy.txt";
    shown(cx, folder, "the moved file", |app, cx| {
        idle(app) && row(app, moved) && !row(app, copy) && shows(moved, "Milk\nBread\n")(app, cx)
    })
    .await;
    with(cx, &item, |app, w, cx| app.undo_files(false, w, cx));
    shown(cx, folder, "the file where it was", |app, cx| {
        idle(app) && !row(app, moved) && shows(copy, "Milk\nBread\n")(app, cx)
    })
    .await;

    // A drag asks, once more before something is replaced.
    run(cx, &item, "change", json!(["drawer:/today.txt", "Old\n"]));
    shown(cx, folder, "a file with the same name", |app, _| {
        row(app, "drawer:/today.txt")
    })
    .await;
    let taken = "A file or folder with the name “today.txt” already exists in the destination folder. Do you want to replace it?";
    expect(
        cx,
        &[("Move “today.txt” into “/”?", "Move"), (taken, "Cancel")],
    );
    drop_on(cx, &item, today, folder);
    shown(cx, folder, "no change without an answer", |app, cx| {
        idle(app) && asked(cx) && row(app, today)
    })
    .await;
    expect(
        cx,
        &[
            ("Move “today.txt” into “/”?", "Move and Don’t Ask Again"),
            (taken, "Replace"),
        ],
    );
    drop_on(cx, &item, today, folder);
    shown(cx, folder, "the replaced file", |app, cx| {
        idle(app) && asked(cx) && !row(app, today)
    })
    .await;
    open(cx, &item, "drawer:/today.txt");
    let text = "Milk\nBread\n";
    shown(cx, folder, "its new text", shows("drawer:/today.txt", text)).await;
    drop_on(cx, &item, "drawer:/today.txt", "drawer:/notes");
    shown(cx, folder, "a move without a question", shows(today, text)).await;

    // Files of this computer.
    let own = workspace::canonicalize(tmp).unwrap().join("box");
    fs::create_dir_all(own.join("deep")).unwrap();
    fs::write(own.join("deep/note.txt"), "From here\n").unwrap();
    expect(cx, &[("Copy “box” here?", "Copy Folder")]);
    with(cx, &item, |app, w, cx| {
        let folder = at(app, folder);
        app.drop_outside(std::slice::from_ref(&own), &folder, w, cx);
    });
    shown(cx, folder, "the dropped folder", |app, cx| {
        idle(app) && asked(cx) && row(app, "drawer:/box")
    })
    .await;
    let note = "drawer:/box/deep/note.txt";
    open(cx, &item, note);
    shown(cx, folder, "a dropped file", shows(note, "From here\n")).await;
    draw(cx, &item, "virtual-files-dropped");

    // A deleted file comes back, and a new one has its place in the dialog.
    select(cx, &item, "drawer:/read%20me.md");
    let question = "Permanently delete “read me.md”?";
    expect(cx, &[(question, "Delete Permanently")]);
    command(cx, &item, "explorer.delete");
    shown(cx, folder, "no file", |app, cx| {
        idle(app) && asked(cx) && !row(app, "drawer:/read%20me.md")
    })
    .await;
    with(cx, &item, |app, w, cx| app.undo_files(false, w, cx));
    shown(cx, folder, "the deleted file", |app, _| {
        idle(app) && row(app, "drawer:/read%20me.md")
    })
    .await;
    open(cx, &item, note);
    write_text(cx, &item, "Mine\n");
    command(cx, &item, "saveAs");
    shown(cx, folder, "the dialog", ready).await;
    draw(cx, &item, "virtual-files-save");
    answer(cx, &item, "mine");
    let mine = "drawer:/box/deep/mine.txt";
    shown(cx, folder, "a new file", shows(mine, "Mine\n")).await;
    command(cx, &item, "open");
    shown(cx, folder, "the dialog for a file", ready).await;
    answer(cx, &item, "note.txt");
    shown(cx, folder, "the old file", shows(note, "From here\n")).await;

    // Editors of other extensions show these files too.
    let page = |uri: &'static str| {
        move |app: &Workbench, _: &App| {
            matches!(app.tabs.get(app.active), Some(Tab::Custom(page))
                if page.path == at(app, uri) && page.pane.access.enable_scripts)
        }
    };
    let choose = async |cx: &mut AsyncApp, title: &'static str| {
        command(cx, &item, "openWith");
        shown(cx, folder, "the editors", |app, _| {
            app.picker.is_some() && app.choices.iter().any(|row| row.title == title)
        })
        .await;
        with(cx, &item, |app, w, cx| {
            let row = app.choices.iter().position(|row| row.title == title);
            app.choose(row.unwrap(), w, cx);
        });
    };
    let list = "drawer:/read%20me.md";
    open(cx, &item, list);
    shown(cx, folder, "a text", shows(list, "# Drawers\n")).await;
    choose(cx, "Checklist").await;
    shown(cx, folder, "a page for it", page(list)).await;
    let bytes = "drawer:/box/data.bytegrid";
    run(cx, &item, "change", json!([bytes, "PQ"]));
    shown(cx, folder, "a file with bytes", |app, _| row(app, bytes)).await;
    open(cx, &item, bytes);
    shown(cx, folder, "a page for bytes", page(bytes)).await;
    draw(cx, &item, "virtual-files-page");
    let unsaved = |unsaved: bool| {
        move |app: &Workbench, _: &App| {
            let page = app.tabs.get(app.active).and_then(Tab::binary);
            page.is_some_and(|page| (page.dirty, page.backed_up) == (unsaved, unsaved))
        }
    };
    with(cx, &item, |app, _, _| app.execute("sample.editFirst"));
    shown(cx, folder, "a kept change", unsaved(true)).await;
    command(cx, &item, "save");
    shown(cx, folder, "saved bytes", unsaved(false)).await;
    choose(cx, "Text Editor").await;
    shown(cx, folder, "the bytes as text", shows(bytes, "QQ")).await;
    select(cx, &item, bytes);
    expect(
        cx,
        &[("Permanently delete “data.bytegrid”?", "Delete Permanently")],
    );
    command(cx, &item, "explorer.delete");
    shown(cx, folder, "no such file", |app, cx| {
        idle(app) && asked(cx) && !row(app, bytes)
    })
    .await;
    select(cx, &item, note);
    command(cx, &item, "selectForCompare");
    select(cx, &item, mine);
    command(cx, &item, "compareFiles");
    shown(cx, folder, "a comparison", |app, _| {
        matches!(app.front_tab(), Some(Tab::Diff(diff, _))
            if !diff.is_waiting() && diff.both_texts() == ("From here\n", "Mine\n"))
    })
    .await;
    draw(cx, &item, "virtual-files-compared");
    open(cx, &item, note);
    shown(cx, folder, "the first text", shows(note, "From here\n")).await;

    // A search that was saved there opens as one, and changes are saved.
    let search = "drawer:/cats.code-search";
    run(
        cx,
        &item,
        "change",
        json!([search, "# Query: cat\n\nnothing\n"]),
    );
    shown(cx, folder, "a file with a search", |app, _| {
        row(app, search)
    })
    .await;
    let found = |dirty: bool, text: &'static str| {
        move |app: &Workbench, _: &App| {
            matches!(app.tabs.get(app.active), Some(Tab::Search(page))
                if page.path() == Some(&at(app, search))
                    && (page.dirty, page.doc.text.as_ref()) == (dirty, text))
        }
    };
    let write = |cx: &mut AsyncApp, text: &'static str| {
        with(cx, &item, |app, w, cx| {
            let Some(Tab::Search(page)) = app.tabs.get(app.active) else {
                unreachable!()
            };
            let state = page.doc.editor.clone();
            state.update(cx, |state, cx| {
                state.set_selected_range(0..0, cx);
                state.insert(text, w, cx);
            });
        });
    };
    open(cx, &item, search);
    shown(cx, folder, "the search", found(false, "nothing\n")).await;
    write(cx, "one, ");
    shown(cx, folder, "a change", found(true, "one, nothing\n")).await;
    command(cx, &item, "save");
    shown(cx, folder, "a saved one", found(false, "one, nothing\n")).await;
    let auto = |cx: &mut AsyncApp, value: &'static str| {
        with(cx, &item, |app, _, cx| {
            app.write_preference(false, "files.autoSave", json!(value), cx)
                .unwrap();
            app.apply_settings(cx);
        });
    };
    auto(cx, "afterDelay");
    write(cx, "two, ");
    let saved = "two, one, nothing\n";
    shown(cx, folder, "one that saves itself", found(false, saved)).await;
    auto(cx, "off");
    command(cx, &item, "close");
    open(cx, &item, search);
    shown(cx, folder, "the search again", found(false, saved)).await;
    command(cx, &item, "close");
    open(cx, &item, note);
    shown(
        cx,
        folder,
        "the first text again",
        shows(note, "From here\n"),
    )
    .await;

    // The way back to this computer.
    let kept = own.with_file_name("kept");
    fs::create_dir_all(&kept).unwrap();
    with(cx, &item, |app, _, cx| {
        (app.write_setting(false, &["files.simpleDialog.enable"], json!(true), cx)).unwrap();
        let folder = kept.clone();
        app.change_stored(|state| state.downloads = Some(folder.clone()), cx);
    });
    select(cx, &item, "drawer:/box");
    command(cx, &item, "explorer.download");
    shown(cx, folder, "the dialog for a download", ready).await;
    draw(cx, &item, "virtual-files-download");
    keys(cx, &item, &["enter"]);
    shown(cx, folder, "the download", |app, _| {
        idle(app) && kept.join("box/deep/mine.txt").is_file()
    })
    .await;
    assert_eq!(fs::read(kept.join("box/deep/mine.txt")).unwrap(), b"Mine\n");
    assert_eq!(kept.read_dir().unwrap().count(), 1);

    // Another folder has settings of its own, and files for this one.
    let chest = "chest:/";
    run(cx, &item, "add", json!([chest, "Chest"]));
    let tab = |app: &Workbench, uri: &str| {
        let size = app.settings.tab_size(Some(&at(app, uri)), "plaintext");
        size.tab_size
    };
    shown(cx, chest, "a second folder", |app, _| {
        app.workspace.project.folders.len() == 2 && tab(app, today) == 3 && tab(app, chest) == 3
    })
    .await;
    let settings = "chest:/.vscode/settings.json";
    let more = r#"{"editor.tabSize": 6}"#;
    run(cx, &item, "change", json!([settings, more]));
    shown(cx, chest, "settings of the second folder", |app, _| {
        tab(app, today) == 3 && tab(app, chest) == 6
    })
    .await;
    drop_on(cx, &item, "drawer:/box", chest);
    let there = "chest:/box/deep/note.txt";
    shown(cx, chest, "a folder from the other place", |app, _| {
        idle(app) && row(app, "chest:/box") && !row(app, "drawer:/box")
    })
    .await;
    shown(cx, chest, "its editor", shows(there, "From here\n")).await;
    draw(cx, &item, "virtual-files-two");

    // Nobody can change these, and the extension says why.
    let glass = "glass:/";
    expect(cx, &[(windows::untitled::QUESTION, "Don't Save")]);
    run(cx, &item, "open", json!([glass]));
    drop(item);
    let item = shown(cx, glass, "a folder of glass", |app, _| {
        row(app, "glass:/notes")
    })
    .await;
    let file = "glass:/notes/today.txt";
    open(cx, &item, file);
    shown(cx, glass, "a file of glass", |app, cx| {
        shows(file, text)(app, cx) && app.active_readonly() == Some(Reason::Provider)
    })
    .await;
    with(cx, &item, |app, w, cx| app.focus_editor(w, cx));
    keys(cx, &item, &["x"]);
    let why = "Look, but don't touch.";
    shown(cx, glass, "why nobody can type", |app, cx| {
        said(app, why) && shows(file, text)(app, cx)
    })
    .await;
    draw(cx, &item, "virtual-files-glass");
    for id in [
        "explorer.cut",
        "explorer.delete",
        "explorer.rename",
        "explorer.file",
    ] {
        select(cx, &item, file);
        with(cx, &item, |app, _, _| drop(app.notices.list.clear()));
        command(cx, &item, id);
        with(cx, &item, |app, _, _| {
            assert!(said(app, why), "{id}");
            assert!(app.explorer.edit.is_none() && app.explorer.clipboard.is_none());
        });
    }
    // Copies can still go somewhere else.
    select(cx, &item, file);
    command(cx, &item, "explorer.copy");
    with(cx, &item, |app, _, _| {
        drop(app.notices.list.clear());
        assert!(app.explorer.clipboard.is_some());
    });
    command(cx, &item, "explorer.paste");
    with(cx, &item, |app, _, _| assert!(said(app, why)));
    println!(
        "Verified work in folders of an extension: copies, moves, drops and downloads, undo, dialogs to save and open files, editors of other extensions, settings of each folder, and files that nobody can change."
    );
}
