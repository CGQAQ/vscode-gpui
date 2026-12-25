//! Windows with folders that an extension provides. Its files are only in
//! memory, so each new extension host starts with the same ones.
use super::{computers::able, starting::call, *};
use crate::{installed, remote, workbench::smoke::signed_registry::archive};
use gpui::Keystroke;

/// The extension of the checks as a package.
fn package() -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/provided-fixture");
    let files = ["package.json", "extension.js"].map(|name| {
        let data = fs::read(dir.join(name)).unwrap();
        (format!("extension/{name}"), data)
    });
    archive(&files.each_ref().map(|(name, data)| (&**name, &**data)))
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

async fn shown(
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

fn at(app: &Workbench, uri: &str) -> PathBuf {
    app.workspace.schemes.own(Path::new(uri))
}

fn row(app: &Workbench, uri: &str) -> bool {
    app.workspace.position(&at(app, uri)).is_some()
}

fn open(cx: &mut AsyncApp, item: &Item, uri: &str) {
    with(cx, item, |app, w, cx| {
        app.open_file(&at(app, uri), None, w, cx)
    });
}

fn select(cx: &mut AsyncApp, item: &Item, uri: &str) {
    with(cx, item, |app, w, cx| {
        let path = at(app, uri);
        app.workspace.reveal(&path);
        app.explorer.selection.single(Some(path));
        w.focus(&app.explorer.focus, cx);
    });
    draw(cx, item, "");
}

fn keys(cx: &mut AsyncApp, item: &Item, keys: &[&'static str]) {
    for key in keys {
        let key = Keystroke::parse(key).unwrap();
        item.0
            .update(cx, |_, w, cx| w.dispatch_keystroke(key, cx))
            .unwrap();
        draw(cx, item, "");
    }
}

/// A command of the extension.
fn run(cx: &mut AsyncApp, item: &Item, name: &str, args: Value) {
    with(cx, item, |app, _, _| {
        app.send(json!({"type": "command", "id": format!("drawers.{name}"), "args": args}))
    });
}

fn said(app: &Workbench, words: &str) -> bool {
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
    write_text(cx, &item, "Water\n");
    command(cx, &item, "save");
    shown(cx, glass, "why it can't be saved", |app, _| {
        said(app, "Unable to modify read-only file") && app.tabs[app.active].dirty()
    })
    .await;
    draw(cx, &item, "virtual-folder-glass");
    cx.update(|cx| {
        let question = "Revert today.txt to the version on disk?";
        crate::workbench::smoke::answers::expect(cx, question, "Revert");
    });
    command(cx, &item, "revert");
    shown(
        cx,
        glass,
        "the file as it was",
        shows(file, "Milk\nBread\n"),
    )
    .await;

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

    // The way back to a folder on the disk.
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
