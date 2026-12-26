//! Windows with folders that an extension provides. Its files are only in
//! memory, so each new extension host starts with the same ones.
use super::{computers::able, starting::call, *};
use crate::{installed, remote, workbench::smoke::signed_registry::archive};
use gpui::Keystroke;

/// The extension of the checks as a package.
pub(super) fn package() -> Vec<u8> {
    package_of("host/test/provided-fixture")
}

/// The files in a folder of this project as a package.
pub(super) fn package_of(dir: &str) -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
    let files = dir.read_dir().unwrap().map(|file| {
        let path = file.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        (format!("extension/{name}"), fs::read(path).unwrap())
    });
    let files: Vec<_> = files.collect();
    let files = files.iter().map(|(name, data)| (&**name, &**data));
    archive(&files.collect::<Vec<_>>())
}

/// The window with this folder, whichever workbench it has by now.
fn window(cx: &App, folder: &str) -> Option<Item> {
    let has = |item: &Item| {
        let app = item.1.read(cx);
        let mut folders = app.workspace.project.folders.iter();
        folders.any(|it| remote::uri(&it.path).as_deref() == Some(folder))
    };
    items(cx).into_iter().find(has)
}

pub(super) async fn shown(
    cx: &mut AsyncApp,
    folder: &str,
    what: &str,
    ready: impl Fn(&Workbench, &App) -> bool,
) -> Item {
    settled(cx, what, |cx| {
        window(cx, folder).is_some_and(|item| ready(item.1.read(cx), cx))
    })
    .await;
    let item = cx.update(|cx| window(cx, folder)).unwrap();
    draw(cx, &item, "");
    item
}

pub(super) fn at(app: &Workbench, uri: &str) -> PathBuf {
    app.workspace.schemes.own(Path::new(uri))
}

pub(super) fn row(app: &Workbench, uri: &str) -> bool {
    app.workspace.position(&at(app, uri)).is_some()
}

pub(super) fn open(cx: &mut AsyncApp, item: &Item, uri: &str) {
    with(cx, item, |app, w, cx| {
        app.open_file(&at(app, uri), None, w, cx)
    });
}

pub(super) fn select(cx: &mut AsyncApp, item: &Item, uri: &str) {
    with(cx, item, |app, w, cx| {
        let path = at(app, uri);
        app.workspace.reveal(&path);
        app.explorer.selection.single(Some(path));
        w.focus(&app.explorer.focus, cx);
    });
    draw(cx, item, "");
}

pub(super) fn keys(cx: &mut AsyncApp, item: &Item, keys: &[&'static str]) {
    for key in keys {
        let key = Keystroke::parse(key).unwrap();
        item.0
            .update(cx, |_, w, cx| w.dispatch_keystroke(key, cx))
            .unwrap();
        draw(cx, item, "");
    }
}

/// A command of the extension.
pub(super) fn run(cx: &mut AsyncApp, item: &Item, name: &str, args: Value) {
    with(cx, item, |app, _, _| {
        app.send(json!({"type": "command", "id": format!("drawers.{name}"), "args": args}))
    });
}

/// A second without a sound.
fn silence() -> Vec<u8> {
    let mut bytes = b"RIFF\x64\x1f\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    bytes.extend(b"\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0data\x40\x1f\0\0");
    bytes.resize(8044, 128);
    bytes
}

/// The menu behind the sign at the left end of the status bar.
fn places(cx: &mut AsyncApp, item: &Item, name: &str) -> Vec<String> {
    command(cx, item, distant::menu::SHOW);
    draw(cx, item, name);
    with(cx, item, |app, w, cx| {
        let rows = app.choices.iter().map(|row| row.title.clone()).collect();
        app.dismiss(w, cx);
        rows
    })
}

pub(super) fn said(app: &Workbench, words: &str) -> bool {
    let mut all = app.notices.list.items().iter();
    all.any(|notice| notice.text.raw.contains(words))
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let data = settings::profile().unwrap();
    let listed = || fs::read_to_string(data.join("recent.json")).unwrap_or_default();
    let set = installed::without_folder().unwrap();
    fs::create_dir_all(&set).unwrap();
    fs::write(set.join("test.drawers.vsix"), package()).unwrap();

    // The folder opens by its address, without a question. The extension comes
    // along with it.
    let folder = "drawer:/";
    let today = "drawer:/notes/today.txt";
    cx.update(|cx| start(able(), Default::default(), true, None, cx));
    drop(count(cx, 1, "the first window").await);
    let args = ["-r", "--folder-uri", folder].map(Into::into);
    let (out, err) = call(cx, "", args.into()).await;
    assert_eq!((&*out, &*err), ("", ""));
    let item = shown(cx, folder, "the folder of the extension", |app, _| {
        row(app, "drawer:/notes") && row(app, "drawer:/read%20me.md")
    })
    .await;
    with(cx, &item, |app, w, cx| {
        assert!(app.is_trusted() && !app.trust.trusted && app.authority().is_none());
        assert_eq!(app.window_name(), "/");
        let title = app.window_title(app.active, w, cx);
        assert!(!title.contains(['\0', '~']), "{title}");
    });
    // Conditions know the name of its addresses. What belongs to them comes
    // first in the menu.
    let rows = places(cx, &item, "virtual-folder-menu");
    let expected = [
        "Look at the Workspace",
        "Open a Drawer",
        "Add a Drawer",
        "Close Remote Workspace",
    ];
    assert_eq!(rows, expected);
    let tab = |app: &Workbench| {
        let size = app.settings.tab_size(Some(&at(app, today)), "plaintext");
        size.tab_size
    };
    shown(cx, folder, "the settings of the folder", |app, _| {
        tab(app) == 3
    })
    .await;

    // Files open, and saving gives them to the extension.
    open(cx, &item, today);
    let shows = |uri: &'static str, text: &'static str| {
        move |app: &Workbench, _: &App| {
            let doc = app.tabs.get(app.active).and_then(Tab::doc);
            app.active_path() == Some(&at(app, uri))
                && doc.is_some_and(|doc| doc.text == text && !doc.dirty())
        }
    };
    shown(cx, folder, "the file", shows(today, "Milk\nBread\n")).await;
    draw(cx, &item, "virtual-folder");
    write_text(cx, &item, "Milk\n");
    command(cx, &item, "save");
    shown(cx, folder, "the saved file", shows(today, "Milk\n")).await;

    // The extension changes it, and the settings.
    run(cx, &item, "change", json!([]));
    shown(
        cx,
        folder,
        "the changed file",
        shows(today, "Milk\nBread\nJam\n"),
    )
    .await;
    let settings = "drawer:/.vscode/settings.json";
    run(
        cx,
        &item,
        "change",
        json!([settings, r#"{"editor.tabSize": 5}"#]),
    );
    shown(cx, folder, "the changed settings", |app, _| tab(app) == 5).await;
    with(cx, &item, |app, _, cx| {
        (app.write_setting(true, &["editor.tabSize"], json!(7), cx)).unwrap();
        assert_eq!(tab(app), 7);
    });
    open(cx, &item, settings);
    let text = "{\"editor.tabSize\": 7}";
    shown(cx, folder, "the written settings", shows(settings, text)).await;

    // It recommends an extension that nobody has.
    let list = "drawer:/.vscode/extensions.json";
    let wanted = r#"{"recommendations": ["some.one"]}"#;
    run(cx, &item, "change", json!([list, wanted]));
    shown(cx, folder, "the recommendation", |app, _| {
        app.recommended_extensions("") == ["some.one"]
    })
    .await;
    with(cx, &item, |app, w, cx| {
        let id = "workbench.extensions.action.removeExtensionFromWorkspaceRecommendations";
        assert!(app.native_command(id, &json!("some.one"), w, cx));
    });
    shown(cx, folder, "no recommendation", |app, _| {
        app.recommended_extensions("").is_empty()
    })
    .await;

    // New, renamed and deleted files.
    select(cx, &item, "drawer:/notes/later.txt");
    command(cx, &item, "explorer.file");
    keys(cx, &item, &["n", "e", "w", "enter"]);
    shown(cx, folder, "the new file", shows("drawer:/notes/new", "")).await;
    select(cx, &item, "drawer:/notes/new");
    keys(cx, &item, &["f2"]);
    let all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    keys(cx, &item, &[all, "o", "l", "d", "enter"]);
    let old = "drawer:/notes/old";
    shown(cx, folder, "the renamed file", |app, cx| {
        row(app, old) && !row(app, "drawer:/notes/new") && shows(old, "")(app, cx)
    })
    .await;
    select(cx, &item, old);
    expect(cx, &[("Permanently delete “old”?", "Delete Permanently")]);
    command(cx, &item, "explorer.delete");
    shown(cx, folder, "no file", |app, cx| asked(cx) && !row(app, old)).await;

    // A sound plays from there.
    let song = "drawer:/notes/song.wav";
    let source = tmp.join("song.wav");
    fs::write(&source, silence()).unwrap();
    let target = with(cx, &item, |app, _, _| at(app, song));
    let copied = cx.background_spawn(async move {
        let how = crate::disk::there::How::default();
        workspace::carry::carry(&source, &target, how, &Default::default())
    });
    copied.await.unwrap();
    open(cx, &item, song);
    shown(cx, folder, "a player", |app, cx| {
        let player = (app.tabs.get(app.active)).and_then(|tab| tab.player(cx));
        player.is_some_and(|player| player.read(cx).panel().is_some())
    })
    .await;
    let mut length = String::new();
    for _ in 0..100 {
        let (tell, told) = async_channel::bounded(1);
        with(cx, &item, |app, _, cx| {
            assert_eq!(app.played_bytes(cx), Some(8044));
            let player = app.tabs[app.active].player(cx).unwrap().read(cx);
            let js = "document.querySelector('audio')?.duration ?? null";
            let tell = move |found| {
                let _ = tell.try_send(found);
            };
            player.panel().unwrap().probe(js, tell).unwrap();
        });
        length = told.recv().await.unwrap_or_default();
        if length == "1" {
            break;
        }
        let wait = cx.background_executor().timer(Duration::from_millis(50));
        wait.await;
        draw(cx, &item, "");
    }
    assert_eq!(length, "1");

    // What would use this computer says so.
    for (id, words) in [
        ("workbench.action.tasks.build", "A task"),
        ("workbench.action.findInFiles", "Search"),
        (file_commands::SHELL, "A terminal"),
        (file_commands::REVEAL_ACTIVE, file_commands::REVEAL_TITLE),
    ] {
        with(cx, &item, |app, _, _| drop(app.notices.list.clear()));
        command(cx, &item, id);
        with(cx, &item, |app, _, _| {
            let words = format!("{words} can't be used in a virtual folder yet.");
            assert!(said(app, &words), "{id}: {:?}", app.output);
            assert_eq!(
                crate::workbench::terminals::sessions::probe::count(app),
                0,
                "{id}"
            );
        });
    }
    draw(cx, &item, "virtual-folder-refusals");
    with(cx, &item, |app, _, _| drop(app.notices.list.clear()));

    // Only a shell of this computer can be there. It says where it is.
    use crate::workbench::terminals::{profiles::local, sessions::probe};
    command(cx, &item, local::NEW);
    shown(cx, folder, "a shell of this computer", |app, cx| {
        let id = app.current_terminal_id();
        let text = app.active_terminal().map(|term| term.read(cx).contents());
        id.is_some_and(|id| app.is_local_shell(id))
            && !app.tab_waits_there(Bottom::Terminal)
            && text.is_some_and(|text| text.contains("NOT to the virtual folder"))
    })
    .await;
    draw(cx, &item, "virtual-folder-shell");
    command(cx, &item, "workbench.action.terminal.split");
    shown(cx, folder, "two shells", |app, _| probe::count(app) == 2).await;
    for id in ["terminalNew", "workbench.action.terminal.newWithCwd"] {
        command(cx, &item, id);
    }
    for left in [1, 0] {
        command(cx, &item, "workbench.action.terminal.kill");
        shown(cx, folder, "fewer shells", |app, _| {
            probe::count(app) == left
        })
        .await;
    }
    with(cx, &item, |app, _, _| {
        assert!(app.tab_waits_there(Bottom::Terminal));
        app.notices.list.clear();
    });

    // Without the extension nobody can read a folder. Its rows come as soon as
    // the extension is back.
    run(cx, &item, "leave", json!([]));
    let later = "drawer:/notes/later.txt";
    let lost = |app: &Workbench, _: &App| app.reach_of(&at(app, folder)) == distant::Reach::Lost;
    shown(cx, folder, "no provider", lost).await;
    open(cx, &item, later);
    shown(cx, folder, "a file that can't be read", |app, _| {
        matches!(app.tabs.get(app.active), Some(Tab::Unopened(page))
            if page.path == at(app, later))
    })
    .await;
    draw(cx, &item, "virtual-folder-lost");
    run(cx, &item, "return", json!([]));
    shown(cx, folder, "the file again", shows(later, "Paint\n")).await;

    // The extension adds a folder with another place.
    let second = "drawer://second/notes";
    run(cx, &item, "add", json!([]));
    shown(cx, second, "a second folder", |app, _| {
        app.workspace.project.folders.len() == 2 && row(app, "drawer:/notes")
    })
    .await;
    with(cx, &item, |app, _, _| {
        app.workspace
            .reveal(&at(app, "drawer://second/notes/today.txt"))
    });
    let theirs = "drawer://second/notes/today.txt";
    shown(cx, second, "its files", |app, _| row(app, theirs)).await;
    open(cx, &item, theirs);
    shown(cx, second, "its file", shows(theirs, "Milk\nBread\n")).await;
    draw(cx, &item, "virtual-folder-two");

    // Another window with the same scheme has files of its own.
    let third = "drawer://third/";
    run(cx, &item, "open", json!([third, {"forceNewWindow": true}]));
    let other = shown(cx, third, "another window", |app, _| {
        row(app, "drawer://third/notes")
    })
    .await;
    let theirs = "drawer://third/notes/today.txt";
    open(cx, &other, theirs);
    shown(cx, third, "its own file", shows(theirs, "Milk\nBread\n")).await;
    write_text(cx, &other, "Nothing\n");
    command(cx, &other, "save");
    shown(
        cx,
        third,
        "the other saved file",
        shows(theirs, "Nothing\n"),
    )
    .await;
    with(cx, &other, |app, w, cx| {
        assert_eq!(app.window_name(), "today.txt - third");
        let title = app.window_title(app.active, w, cx);
        assert!(!title.contains(['\0', '~']), "{title}");
        let output = app.output.iter().any(|line| line.contains(['\0', '~']));
        assert!(!output, "{:?}", app.output);
        // The extension has a rule for the paths there.
        let label = workspace::full_label(&at(app, theirs));
        assert_eq!(label, "third drawer/notes/today.txt");
    });
    draw(cx, &other, "virtual-folder-other");
    settled(cx, "the recent list", |_| listed().contains(third)).await;
    assert!(!listed().contains(['~']) && !listed().contains("\\u0000"));

    // Both come back with the next start, with text that nobody has saved.
    write_text(cx, &other, "Draft\n");
    drop((item, other));
    cx.update(super::super::quit);
    restart(cx, true, able()).await;
    shown(cx, second, "the folders after a restart", |app, _| {
        row(app, "drawer:/notes") && app.active_path().is_some()
    })
    .await;
    let other = shown(cx, third, "the text after a restart", |app, _| {
        app.active_path() == Some(&at(app, theirs))
            && app.tabs[app.active].dirty()
            && app.tabs[app.active].doc().unwrap().text == "Draft\n"
    })
    .await;
    draw(cx, &other, "virtual-folder-restored");
    command(cx, &other, "save");
    shown(cx, third, "the saved draft", shows(theirs, "Draft\n")).await;

    // Files that are only there to read stay as they are.
    let glass = "glass:/";
    run(cx, &other, "open", json!([glass]));
    drop(other);
    let item = shown(cx, glass, "a folder of glass", |app, _| {
        row(app, "glass:/notes")
    })
    .await;
    let file = "glass:/notes/today.txt";
    open(cx, &item, file);
    shown(cx, glass, "a file of glass", shows(file, "Milk\nBread\n")).await;
    with(cx, &item, |app, _, _| {
        assert!(app.active_readonly().is_some());
    });
    // The extension has a name for the place. The status bar and the window
    // show it, and its tooltip leads to what doesn't work here.
    with(cx, &item, |app, _, _| {
        assert_eq!(app.window_name(), "today.txt - / [Glass Shelf]");
        assert_eq!(
            workspace::full_label(&at(app, file)),
            "Glass/notes/today.txt"
        );
    });
    command(cx, &item, "copyFilePath");
    settled(cx, "the copied path", |cx| {
        let copied = crate::workbench::clipboard::get(cx).and_then(|item| item.text());
        copied.as_deref() == Some("Glass/notes/today.txt")
    })
    .await;
    let sign = item.1.read_with(cx, |app, _| {
        let places = app.parts.status.places.borrow();
        places["quick-access"].center()
    });
    let moved = gpui::MouseMoveEvent {
        position: sign,
        ..Default::default()
    };
    item.0
        .update(cx, |_, w, cx| {
            w.dispatch_event(gpui::PlatformInput::MouseMove(moved), cx)
        })
        .unwrap();
    draw(cx, &item, "");
    shown(cx, glass, "the tooltip of the place", |app, _| {
        let tip = app.last_tip();
        tip.starts_with("Editing&nbsp;on&nbsp;Glass&nbsp;Shelf")
            && tip.contains("[features are not available]")
    })
    .await;
    draw(cx, &item, "virtual-folder-glass");
    let rows = places(cx, &item, "");
    let expected = ["Add a Drawer", "Open a Drawer", "Close Remote Workspace"];
    assert_eq!(rows, expected);

    // Nobody provides this one.
    let nobody = "nobody:/x%20y";
    run(cx, &item, "open", json!([nobody]));
    drop(item);
    let item = shown(cx, nobody, "why the folder is empty", |app, _| {
        remote::known::fault(&app.workspace.root).is_some()
    })
    .await;
    with(cx, &item, |app, _, _| {
        let fault = remote::known::fault(&app.workspace.root).unwrap();
        let why = "ENOPRO: No file system provider found for resource 'nobody:/x%20y'";
        assert_eq!(fault, why);
    });
    draw(cx, &item, "virtual-folder-nobody");

    // The way back to this computer.
    command(cx, &item, CLOSE_REMOTE);
    drop(item);
    settled(cx, "a window without a folder", |cx| {
        let list = items(cx);
        list.iter().any(|item| {
            let app = item.1.read(cx);
            app.workspace.project.is_empty() && !app.is_off_disk()
        })
    })
    .await;
    let list = cx.update(|cx| items(cx));
    let mut list = list.into_iter();
    let empty = |item: &Item| {
        item.1
            .read_with(cx, |app, _| app.workspace.project.is_empty())
    };
    let item = list.find(empty).unwrap();
    drop(list);
    let disk = workspace::canonicalize(tmp).unwrap().join("disk");
    fs::create_dir_all(&disk).unwrap();
    with(cx, &item, |app, w, cx| {
        app.open_project(workspace::Project::open(vec![disk]), Place::Same, w, cx)
    });
    drop(item);
    settled(cx, "a folder on the disk", |cx| {
        let list = items(cx);
        list.iter().any(|item| !item.1.read(cx).is_off_disk())
    })
    .await;
    println!(
        "Verified folders of an extension: from the command line and the extension, files that open, change, get new names and go, settings, two folders and two windows, a restart, and folders that nobody can change or read."
    );
}
