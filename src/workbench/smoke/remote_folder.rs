//! A folder of "another computer": a server that the resolver of an extension
//! starts here. Files with the same names on this side must stay as they are.
use super::*;
use crate::{remote, workbench::unopened::Why};
use gpui::AsyncApp;

/// The folder as the window knows it, and where it really is.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let real = workspace::canonicalize(Path::new(&there))
        .unwrap()
        .join("files");
    let path = real.to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), real)
}

pub(super) fn launch(root: &Path, cx: &mut App) -> Launch {
    // It comes with the first connection.
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Restricted Mode");
    let (folder, there) = folder();
    fs::create_dir_all(there.join("lib/deep")).unwrap();
    for (name, bytes) in [
        ("notes.txt", &b"over there\n"[..]),
        ("lib/deep/one.txt", b"one\n"),
        ("song.mp3", b"ID3\0"),
        ("raw.bin", b"\0\x01\x02"),
    ] {
        fs::write(there.join(name), bytes).unwrap();
    }
    fs::write(root.join("notes.txt"), "here\n").unwrap();
    let extension = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![extension],
        disable_extensions: false,
    }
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
    let here = &root.join("notes.txt");
    let before = fs::read_dir(root).unwrap().flatten().count();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = folder.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
    };
    let select = |cx: &mut AsyncApp, name: &str| {
        let path = folder.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.workspace.reveal(&path);
                app.explorer.selection.single(Some(path));
                w.focus(&app.explorer.focus, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let typed = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
        key(cx, "enter");
    };
    let text = |app: &Workbench| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc)?;
        Some((doc.title.clone(), doc.text.to_string(), doc.dirty()))
    };
    let shows = |name: &'static str, words: &'static str| {
        move |app: &Workbench, _: &App| text(app) == Some((name.into(), words.into(), false))
    };
    let edit = |cx: &mut AsyncApp, words: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap().clone();
                editor.update(cx, |state, cx| state.replace_all(words, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let row = |app: &Workbench, name: &str| app.workspace.position(&folder.join(name)).is_some();
    let said = |app: &Workbench, words: &str| {
        let mut all = app.notices.list.items().iter();
        all.any(|notice| notice.text.raw.contains(words))
    };
    let address = |name: &str| remote::uri(&folder.join(name)).unwrap();
    let heard = |app: &Workbench, line: String| app.output.iter().any(|it| it.contains(&line));
    let forget = |cx: &mut AsyncApp| {
        view.update(cx, |app, _| drop(app.notices.list.clear()));
    };

    // The rows of the other side, and nothing that shows how they are named
    // inside of the app.
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == distant::Reach::Here);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    wait_for!(|app: &Workbench, _: &App| row(app, "notes.txt") && row(app, "lib"));
    draw(cx, "remote-folder");
    open(cx, "notes.txt");
    wait_for!(shows("notes.txt", "over there\n"));
    draw(cx, "remote-folder-file");
    if screen_reader_probe::ask_for_tree(view, cx, &draw).await {
        let tree = view
            .downgrade()
            .update_in(cx, |_, w, _| w.debug_a11y_tree_json().unwrap());
        let tree = tree.unwrap();
        assert!(tree.contains("notes.txt"), "{tree}");
        for mark in ["\\u0000", "vscode-remote:"] {
            assert!(!tree.contains(mark), "{mark}: {tree}");
        }
    }
    let title = view
        .downgrade()
        .update_in(cx, |app, w, cx| app.window_title(app.active, w, cx))
        .unwrap();
    assert!(title.contains("notes.txt"), "{title}");
    assert!(!title.contains(['\0', '\u{fffd}']), "{title}");

    // A folder inside opens with the next answer.
    select(cx, "lib");
    key(cx, "right");
    wait_for!(|app: &Workbench, _: &App| row(app, "lib/deep"));

    // Saving writes over there.
    edit(cx, "changed\n");
    run(cx, "save");
    wait_for!(shows("notes.txt", "changed\n"));
    wait_for!(|app: &Workbench, _: &App| heard(app, format!("saved {}", address("notes.txt"))));
    assert_eq!(fs::read(there.join("notes.txt")).unwrap(), b"changed\n");
    assert_eq!(fs::read(here).unwrap(), b"here\n");

    // Somebody else changes the file. The comparison and the message can both
    // settle it.
    let newer = "Failed to save 'notes.txt': The content of the file is newer.";
    for (button, theirs, mine) in [
        ("Compare", "theirs, and longer\n", "mine\n"),
        ("Overwrite", "theirs again\n", "mine again\n"),
    ] {
        forget(cx);
        fs::write(there.join("notes.txt"), theirs).unwrap();
        edit(cx, mine);
        run(cx, "save");
        wait_for!(|app: &Workbench, _: &App| said(app, newer));
        let bytes = fs::read(there.join("notes.txt")).unwrap();
        assert_eq!(bytes, theirs.as_bytes());
        draw(cx, "remote-folder-conflict");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let mut all = app.notices.list.items().iter();
                let notice = all.find(|notice| notice.text.raw.starts_with(newer));
                let notice = notice.unwrap();
                let at = notice.buttons.iter().position(|it| it.label == button);
                app.press_notice(notice.id, at.unwrap(), w, cx);
            })
            .unwrap();
        if button == "Compare" {
            wait_for!(|app: &Workbench, _: &App| app.active_conflict().is_some());
            draw(cx, "remote-folder-comparison");
            run(cx, saving::conflict::ACCEPT);
        }
        wait_for!(shows("notes.txt", mine));
        assert_eq!(fs::read(there.join("notes.txt")).unwrap(), mine.as_bytes());
    }
    assert_eq!(fs::read(here).unwrap(), b"here\n");

    // New, renamed and deleted files.
    select(cx, "notes.txt");
    run(cx, "explorer.file");
    typed(cx, &["n", "e", "w"]);
    wait_for!(shows("new", ""));
    wait_for!(|app: &Workbench, _: &App| heard(app, format!("created {}", address("new"))));
    assert_eq!(fs::read(there.join("new")).unwrap(), b"");
    select(cx, "new");
    key(cx, "f2");
    key(cx, "cmd-a");
    typed(cx, &["o", "l", "d"]);
    wait_for!(|app: &Workbench, _: &App| row(app, "old") && !row(app, "new"));
    wait_for!(shows("old", ""));
    let renamed = &format!("renamed {} {}", address("new"), address("old"));
    wait_for!(|app: &Workbench, _: &App| heard(app, renamed.clone()));
    assert!(there.join("old").is_file() && !there.join("new").exists());
    select(cx, "old");
    let question = "Permanently delete “old”?";
    cx.update(|cx| answers::expect(cx, question, "Delete Permanently"));
    run(cx, "explorer.delete");
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !row(app, "old"));
    assert!(!there.join("old").exists());
    wait_for!(|app: &Workbench, _: &App| heard(app, format!("deleted {}", address("old"))));
    view.read_with(cx, |app, _| {
        assert!(app.index(&folder.join("old")).is_none())
    });

    // A file that is no text.
    open(cx, "raw.bin");
    wait_for!(
        |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
        Some(Tab::Unopened(page)) if page.why == Why::Binary)
    );
    open(cx, "song.mp3");
    wait_for!(
        |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
        Some(Tab::Unopened(page)) if matches!(&page.why, Why::Failed(why) if why.contains("Sound")))
    );
    draw(cx, "remote-folder-sound");
    open(cx, "none.txt");
    wait_for!(
        |app: &Workbench, _: &App| matches!(app.tabs.get(app.active),
        Some(Tab::Unopened(page)) if matches!(page.why, Why::Missing { .. }))
    );

    // What would use this computer says so.
    for (id, words) in [
        ("workbench.action.tasks.build", "A task"),
        (file_commands::CONSOLE, "A window with another terminal app"),
        ("workbench.action.findInFiles", "Search"),
        (file_commands::REVEAL_ACTIVE, file_commands::REVEAL_TITLE),
    ] {
        forget(cx);
        run(cx, id);
        view.read_with(cx, |app, _| {
            assert!(said(app, words), "{id}: {:?}", app.output);
            assert!(terminals::sessions::probe::count(app) == 0, "{id}");
        });
    }
    forget(cx);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_side(Sidebar::Search, w, cx);
            app.show_bottom(Bottom::Debug, w, cx);
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "remote-folder-refusals");
    view.read_with(cx, |app, _| {
        assert_eq!(terminals::sessions::probe::count(app), 0);
        // The extension host knows every file by its address.
        assert!(!heard(app, "unknown document".into()), "{:?}", app.output);
        assert!(!heard(app, "absolute paths".into()), "{:?}", app.output);
    });

    // A new file goes where the folder is.
    run(cx, "new");
    edit(cx, "draft\n");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| match &app.picker {
        Some(Picker::Path(dialog)) => dialog.busy.is_none() && !dialog.rows.is_empty(),
        _ => false,
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let query = app.query.clone();
            query.update(cx, |query, cx| query.replace("draft".to_owned(), w, cx));
        })
        .unwrap();
    draw(cx, "");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.picker.is_none() && text(app).is_some_and(|it| !it.2)
    });
    // With the line ending of that system.
    let is_draft =
        |path: PathBuf| fs::read_to_string(path).is_ok_and(|it| it.lines().eq(["draft"]));
    let mut files = fs::read_dir(there).unwrap().flatten();
    assert!(files.any(|file| is_draft(file.path())));

    // A dialog of this computer never gets a file without a question.
    let question = "Save this file on this computer?";
    cx.update(|cx| answers::expect(cx, question, "Cancel"));
    let answer = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let ask = file_dialogs::Ask::new(file_dialogs::Kind::Save, app.file_folder());
            app.ask_path(ask, w, cx)
        })
        .unwrap();
    assert_eq!(answer.await, None);
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    assert_eq!(fs::read_dir(root).unwrap().flatten().count(), before);
    println!(
        "Verified a folder of another computer: its files in Explorer, editors that read and write there, conflicts, new, renamed and deleted files, and a refusal from everything that would use this computer."
    );
}
