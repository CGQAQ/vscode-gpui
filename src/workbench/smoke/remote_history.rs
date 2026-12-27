//! Local history of files on "another computer": saves, comparisons, a version
//! that comes back, a new name, a deleted file and one that somebody else has
//! changed.
use super::*;
use crate::{remote, workbench::distant::Reach};
use gpui::AsyncApp;
use timeline::Row;

const FIRST: &str = "one\n";
const RESTORE: &str = "Do you want to restore the contents of 'notes.txt'?";

/// The folder as the window knows it, and as this computer has it.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (
        remote::path("test+box", &path).unwrap(),
        there.join("files"),
    )
}

pub(super) fn launch(cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, files) = folder();
    fs::create_dir_all(files.join("parts")).unwrap();
    fs::write(files.join("notes.txt"), FIRST).unwrap();
    fs::write(files.join("parts/deep.txt"), FIRST).unwrap();
    let finder = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![finder],
        disable_extensions: false,
    }
}

fn labels(app: &Workbench) -> Vec<String> {
    let rows = app.timeline.rows.iter().filter_map(|row| match row {
        Row::Local(entry) => Some(entry.label().to_owned()),
        _ => None,
    });
    rows.collect()
}

fn titles(app: &Workbench) -> Vec<String> {
    let rows = app.choices.iter().map(|row| row.title.to_string());
    rows.collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    let (folder, files) = &folder();
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
        };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    macro_rules! open {
        ($path:expr) => {
            update(cx, &|app, w, cx| {
                app.open_file($path, None, w, cx);
            });
            wait_for!(|app: &Workbench, _: &App| app.active_path() == Some($path));
            update(cx, &|app, w, cx| app.focus_editor(w, cx));
        };
    }
    let write = |cx: &mut AsyncApp, text: &'static str| {
        update(cx, &|app, w, cx| {
            let ix = app.active;
            let editor = app.tabs[ix].editor().unwrap().clone();
            editor.update(cx, |editor, cx| editor.replace_all(text, w, cx));
            app.changed(ix, w, cx);
        });
    };
    // Type a new text and save it over there.
    macro_rules! save {
        ($text:expr) => {
            write(cx, $text);
            key(cx, "cmd-s");
            wait_for!(|app: &Workbench, _: &App| {
                let doc = app.tabs.get(app.active).and_then(Tab::doc);
                doc.is_some_and(|doc| !doc.dirty() && doc.text.as_ref() == $text)
            });
        };
    }
    macro_rules! rows {
        ($($label:expr),* $(,)?) => {{
            let expected: &[&str] = &[$($label),*];
            wait_for!(|app: &Workbench, _: &App| labels(app) == expected);
        }};
    }
    let choose = |cx: &mut AsyncApp, index: usize, id: &'static str| {
        update(cx, &|app, w, cx| {
            let entries = app.timeline.rows.iter().filter_map(|row| match row {
                Row::Local(entry) => Some(entry.clone()),
                _ => None,
            });
            let entry = entries.collect::<Vec<_>>().remove(index);
            w.focus(&app.timeline.focus, cx);
            let action = local_history::HistoryCommand::probe(id, entry);
            w.dispatch_action(Box::new(action), cx);
        });
    };
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let texts = |app: &Workbench, path: &Path| app.history_texts(path).unwrap();
    let read = |name: &str| fs::read_to_string(files.join(name)).unwrap_or_default();
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    while !cx.update(|cx| answers::done(cx)) {
        draw(cx, "");
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    wait_for!(|app: &Workbench, _: &App| app.is_settled() && !app.trust.prompting);

    // Saves over there are entries here.
    let notes = &folder.join("notes.txt");
    open!(notes);
    run(cx, "timeline.focus");
    save!("two\n");
    rows!["File Saved", "Before Save"];
    assert_eq!(read("notes.txt"), "two\n");
    let place = view.read_with(cx, |app, _| {
        let Row::Local(entry) = &app.timeline.rows[0] else {
            panic!("not an entry");
        };
        local_history::uri(entry).unwrap()
    });
    assert!(
        place.starts_with("code-gpui-history://%21test%2Bbox/"),
        "{place}"
    );

    // The version beside the file, and the question before it comes back.
    choose(cx, 1, "compareWithFile");
    wait_for!(|app: &Workbench, _: &App| {
        let Some(Tab::Diff(diff, _)) = app.front_tab() else {
            return false;
        };
        diff.title.starts_with("notes.txt (Before Save • ")
            && diff.title.ends_with(") ↔ notes.txt")
            && diff.both_texts() == (FIRST, "two\n")
    });
    draw(cx, "remote-history");
    expect(cx, RESTORE, "Restore");
    run(cx, local_history::RESTORE_SHOWN);
    wait_for!(|app: &Workbench, _: &App| {
        app.active_path() == Some(&**notes)
            && app.tabs[app.active].doc().unwrap().text.as_ref() == FIRST
    });
    assert_eq!(read("notes.txt"), FIRST);
    rows!["File Restored", "File Saved", "Before Save"];

    // An entry with a name, for the text that the other computer has.
    run(cx, local_history::CREATE);
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    update(cx, &|app, w, cx| {
        app.query
            .update(cx, |query, cx| query.replace("Milestone", w, cx));
    });
    key(cx, "enter");
    rows!["Milestone", "File Restored", "File Saved", "Before Save"];
    draw(cx, "remote-history-rows");

    // Somebody else changes the file, and the user replaces that text.
    update(cx, &|app, _, cx| {
        let key = "files.saveConflictResolution";
        let value = json!("overwriteFileOnDisk");
        app.write_preference(false, key, value, cx).unwrap();
        app.apply_settings(cx);
    });
    write(cx, "mine\n");
    fs::write(files.join("notes.txt"), "of somebody else\n").unwrap();
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    assert_eq!(read("notes.txt"), "mine\n");
    wait_for!(|app: &Workbench, _: &App| {
        texts(app, notes)[..2] == ["mine\n", "of somebody else\n"]
    });

    // The entries follow a file and a folder to their new names.
    update(cx, &|app, w, cx| {
        app.exercise_rename(notes.clone(), "later.txt", w, cx);
    });
    let later = &folder.join("later.txt");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(&**later));
    rows![
        "File Renamed",
        "File Saved",
        "Before Save",
        "Milestone",
        "File Restored",
        "File Saved",
        "Before Save",
    ];
    let deep = &folder.join("parts/deep.txt".replace('/', std::path::MAIN_SEPARATOR_STR));
    open!(deep);
    save!("deep\n");
    rows!["File Saved", "Before Save"];
    update(cx, &|app, w, cx| {
        app.exercise_rename(folder.join("parts"), "pieces", w, cx);
    });
    let deep = &folder.join("pieces").join("deep.txt");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(&**deep));
    rows!["File Moved", "File Saved", "Before Save"];

    // A deleted file is in the list of files and comes back.
    let question = "Permanently delete “deep.txt”?";
    expect(cx, question, "Delete Permanently");
    update(cx, &|app, w, cx| {
        app.explorer.selection.single(Some(deep.clone()));
        w.focus(&app.explorer.focus, cx);
        app.command(&Cmd("explorer.delete"), w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.index(deep).is_none() && !app.explorer.busy());
    assert!(!files.join("pieces/deep.txt").exists());
    run(cx, local_history::FIND);
    wait_for!(|app: &Workbench, _: &App| titles(app) == ["later.txt", "deep.txt"]);
    draw(cx, "remote-history-files");
    key(cx, "down");
    key(cx, "enter");
    // Its last entry has the text that was deleted already.
    let last = ["File Moved", "File Saved", "Before Save"];
    wait_for!(|app: &Workbench, _: &App| titles(app) == last);
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.shown_history().is_some());
    key(cx, "escape");
    expect(
        cx,
        "Do you want to restore the contents of 'deep.txt'?",
        "Restore",
    );
    run(cx, local_history::RESTORE_SHOWN);
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(&**deep));
    assert_eq!(read("pieces/deep.txt"), "deep\n");
    draw(cx, "remote-history-restored");
    println!(
        "Verified local history of files on another computer: entries of saves, a comparison, a version that comes back, an entry with a name, a text of somebody else that a save replaces, a renamed file and folder, and a deleted file that comes back."
    );
}
