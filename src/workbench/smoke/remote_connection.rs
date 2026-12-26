//! The way to another computer closes and opens again. The extension of the
//! checks carries the connection itself, so it can cut it.
use super::*;
use crate::{
    remote,
    workbench::{distant::Reach, notices::model::Owner},
};
use gpui::AsyncApp;

fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let real = there.join("files");
    let path = real.to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+managed", &path).unwrap(), real)
}

pub(super) fn launch(cx: &mut App) -> Launch {
    // It comes with the first connection.
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Restricted Mode");
    let (folder, there) = folder();
    fs::create_dir_all(&there).unwrap();
    fs::write(there.join("notes.txt"), "over there\n").unwrap();
    let extension = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![extension],
        disable_extensions: false,
    }
}

/// The message about the connection.
fn told(app: &Workbench) -> Option<&str> {
    let list = &app.notices.list;
    let notice = list.get(list.owned(Owner::Connection)?)?;
    Some(&notice.text.raw)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let (folder, there) = &folder();
    let file = &folder.join("notes.txt");
    let press = |cx: &mut AsyncApp, label: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let id = app.notices.list.owned(Owner::Connection).unwrap();
                let buttons = &app.notices.list.get(id).unwrap().buttons;
                let ix = buttons.iter().position(|button| button.label == label);
                app.press_notice(id, ix.unwrap(), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let connected = |app: &Workbench, _: &App| app.distant.reach() == Reach::Here;
    let edit = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap().clone();
                editor.update(cx, |state, cx| state.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let save = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("save"), w, cx))
            .unwrap();
    };
    let holds = |text: &'static str, dirty: bool| {
        move |app: &Workbench, _: &App| {
            let doc = app.tabs.get(app.active).and_then(Tab::doc);
            doc.is_some_and(|doc| doc.text == text && doc.dirty() == dirty)
        }
    };
    wait_for!(connected);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    // With trust the extensions start again. Commands before that get lost.
    wait_for!(|app: &Workbench, _: &App| app.is_settled());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(file, None, w, cx))
        .unwrap();
    wait_for!(holds("over there\n", false));

    // A loss that lasts says when the next try comes. The text waits.
    edit(cx, "mine\n");
    view.read_with(cx, |app, _| app.execute("remote-test.cut"));
    let counts = |app: &Workbench, _: &App| {
        told(app).is_some_and(|text| text.starts_with("Attempting to reconnect in "))
    };
    wait_for!(counts);
    view.read_with(cx, |app, _| {
        assert_eq!(app.distant.reach(), Reach::Again);
        assert_eq!(app.connection_word(), "disconnected");
    });
    draw(cx, "remote-connection-lost");
    save(cx);
    view.read_with(cx, |app, _| app.execute("remote-test.mend"));
    wait_for!(counts);
    press(cx, "Reconnect Now");
    wait_for!(connected);
    wait_for!(holds("mine\n", false));
    assert_eq!(fs::read(there.join("notes.txt")).unwrap(), b"mine\n");
    view.read_with(cx, |app, _| assert_eq!(told(app), None));

    // Another server doesn't know this connection, so it ends for good. A new
    // one takes its place, and the editor keeps its text.
    edit(cx, "mine again\n");
    view.read_with(cx, |app, _| app.execute("remote-test.restart"));
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Lost);
    draw(cx, "remote-connection-ended");
    view.read_with(cx, |app, _| {
        let text = told(app).unwrap();
        assert!(
            text.starts_with("Cannot reconnect to Test: managed."),
            "{text}"
        );
    });
    press(cx, "Retry");
    wait_for!(connected);
    wait_for!(holds("mine again\n", true));
    save(cx);
    wait_for!(holds("mine again\n", false));
    assert_eq!(fs::read(there.join("notes.txt")).unwrap(), b"mine again\n");

    // The name of the computer opens the menu that extensions fill.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(distant::menu::SHOW), w, cx)
        })
        .unwrap();
    draw(cx, "remote-connection-menu");
    view.read_with(cx, |app, _| {
        let rows: Vec<_> = (app.choices.iter())
            .map(|row| (row.title.as_str(), row.group.as_deref().unwrap_or_default()))
            .collect();
        assert_eq!(
            rows,
            [
                ("Connect to Another Box", "Test"),
                ("First", "Elsewhere"),
                ("First", ""),
                ("Close Remote Connection", "Window"),
            ]
        );
    });
    key(cx, "escape");

    // Save As and Open File show the folders over there.
    fs::create_dir_all(there.join("deep")).unwrap();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = app.query.clone();
                query.update(cx, |query, cx| query.replace(text.to_owned(), w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let ready = |app: &Workbench, _: &App| match &app.picker {
        Some(Picker::Path(dialog)) => dialog.busy.is_none() && !dialog.rows.is_empty(),
        _ => false,
    };
    let start = remote::label(folder) + "/";
    let shown = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let Some(Picker::Path(dialog)) = &app.picker else {
                panic!("no dialog is open");
            };
            let text = app.query.read(cx).value().to_string();
            assert_eq!(text[..start.len()].to_lowercase(), start.to_lowercase());
            let names: Vec<_> = dialog.rows.iter().map(|row| row.name.clone()).collect();
            (text[start.len()..].to_owned(), names.join(" "))
        })
    };
    run(cx, "saveAs");
    wait_for!(ready);
    assert_eq!(
        shown(cx),
        ("notes.txt".into(), ".. deep notes.txt side.txt".into())
    );
    draw(cx, "remote-connection-save");
    write(cx, "copy");
    key(cx, "enter");
    let titled = |title: &'static str| {
        move |app: &Workbench, _: &App| {
            let doc = app.tabs.get(app.active).and_then(Tab::doc);
            app.picker.is_none() && doc.is_some_and(|doc| doc.title == title && !doc.dirty())
        }
    };
    wait_for!(titled("copy.txt"));
    assert_eq!(fs::read(there.join("copy.txt")).unwrap(), b"mine again\n");

    // An existing file needs a second answer, and nothing happens without it.
    run(cx, "saveAs");
    wait_for!(ready);
    write(cx, "notes");
    key(cx, "enter");
    let asks = |app: &Workbench, _: &App| matches!(&app.picker, Some(Picker::Path(dialog)) if dialog.question.is_some());
    wait_for!(asks);
    key(cx, "escape");
    key(cx, "escape");
    fs::write(there.join("deep/inner.txt"), "inner\n").unwrap();
    run(cx, "open");
    wait_for!(ready);
    // Enter counts as soon as the rows of the folder are here.
    write(cx, "deep/inn");
    key(cx, "enter");
    wait_for!(titled("inner.txt"));
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.tabs[app.active].path(),
            Some(&*folder.join("deep").join("inner.txt"))
        );
    });

    // The other button leads to the files of this computer.
    run(cx, "open");
    wait_for!(ready);
    draw(cx, "remote-connection-open");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_local(w, cx))
        .unwrap();
    draw(cx, "");
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));

    // So do keys. This dialog is one of the window here, too. It starts in the
    // home folder of this computer.
    view.update(cx, |app, cx| {
        app.write_preference(false, "files.simpleDialog.enable", json!(true), cx)
            .unwrap();
    });
    let own = there.with_file_name("own.txt");
    fs::write(&own, "mine and here\n").unwrap();
    let here = |app: &Workbench, cx: &App| {
        let dialog = &app.picker;
        ready(app, cx) && matches!(dialog, Some(Picker::Path(dialog)) if dialog.on.there.is_none())
    };
    let write_whole = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let (query, path) = (app.query.clone(), path.to_str().unwrap());
                query.update(cx, |query, cx| query.replace_all(path, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    run(cx, "open");
    wait_for!(ready);
    let (open, save) = match cfg!(target_os = "macos") {
        true => ("cmd-o", "cmd-shift-s"),
        false => ("ctrl-o", "ctrl-shift-s"),
    };
    key(cx, open);
    wait_for!(here);
    draw(cx, "remote-connection-local");
    view.read_with(cx, |app, cx| {
        let shown = app.query.read(cx).value().to_string();
        assert_eq!(Path::new(&shown), std::env::home_dir().unwrap().join(""));
    });
    write_whole(cx, &own);
    key(cx, "enter");
    wait_for!(titled("own.txt"));
    view.read_with(cx, |app, _| {
        let path = app.tabs[app.active].path().unwrap();
        assert!(!remote::is(path) && workspace::canonicalize(path).unwrap() == own);
    });

    // A file from over there can be saved here, also without its dialog. The
    // dialog starts beside the last file from there.
    run(cx, "open");
    wait_for!(ready);
    write(cx, "inn");
    key(cx, "enter");
    wait_for!(titled("inner.txt"));
    run(cx, "saveAs");
    wait_for!(ready);
    key(cx, save);
    wait_for!(here);
    key(cx, "escape");
    draw(cx, "");
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));
    run(cx, file_dialogs::local::SAVE);
    wait_for!(here);
    let copy = there.with_file_name("copy-here.txt");
    write_whole(cx, &copy);
    key(cx, "enter");
    wait_for!(titled("copy-here.txt"));
    assert_eq!(fs::read(copy).unwrap(), b"inner\n");
    println!(
        "Verified the messages about a lost connection, a try before its time, another one after it was lost for good, the text in the editor, the menu in the status bar, the dialogs for files over there, and those for files of this computer."
    );
}
