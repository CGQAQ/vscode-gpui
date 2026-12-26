//! Files of another computer that change while a window shows them, its
//! settings, a picture, a file without text, and what comes back after a
//! restart.
use super::{
    computers::{PLACE, TRUST, able, package},
    starting::call,
    *,
};
use crate::{installed, remote, workbench::unopened::Why};

const GONE: &str = "Workspace does not exist";

fn window(cx: &App) -> Option<Item> {
    items(cx).pop()
}

/// The window shows something, whichever workbench it has by now.
async fn shown(cx: &mut AsyncApp, what: &str, ready: impl Fn(&Workbench, &App) -> bool) -> Item {
    settled(cx, what, |cx| {
        window(cx).is_some_and(|item| ready(item.1.read(cx), cx))
    })
    .await;
    let item = cx.update(|cx| window(cx)).unwrap();
    draw(cx, &item, "");
    item
}

pub(super) async fn exercise(cx: &mut AsyncApp) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there))
        .unwrap()
        .join("files");
    let at = |name: &str| there.join(name);
    fs::create_dir_all(at("old")).unwrap();
    fs::create_dir_all(at(".vscode")).unwrap();
    fs::write(at("notes.txt"), "one\n").unwrap();
    fs::write(at("old/deep.txt"), "deep\n").unwrap();
    let settings = "{\n  // Ours\n  \"editor.tabSize\": 3\n}\n";
    fs::write(at(".vscode/settings.json"), settings).unwrap();
    let picture = |width, height| {
        let picture = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 60, 40, 255]));
        picture.save(at("photo.png")).unwrap();
    };
    picture(120, 80);
    fs::write(at("raw.bin"), b"\0\x01\x02").unwrap();
    fs::write(at("old.code-search"), "# Query: cat\n\nnothing\n").unwrap();
    let cell = json!({"cell_type": "code", "id": "a", "execution_count": null, "metadata": {},
        "source": ["fly()"], "outputs": []});
    let book = json!({"cells": [cell], "metadata": {}, "nbformat": 4, "nbformat_minor": 5});
    fs::write(at("birds.ipynb"), book.to_string()).unwrap();
    let text = there.to_str().unwrap().replace('\\', "/");
    let text = format!("/{}", text.trim_start_matches('/'));
    let folder = &remote::path(PLACE, &text).unwrap();
    let address = remote::uri(folder).unwrap();
    let notes = &folder.join("notes.txt");

    let set = installed::without_folder().unwrap();
    fs::create_dir_all(&set).unwrap();
    fs::write(set.join("local.remote.vsix"), package()).unwrap();
    let row = |app: &Workbench, name: &str| app.workspace.position(&folder.join(name)).is_some();
    let tab = |app: &Workbench| app.settings.tab_size(Some(notes), "plaintext").tab_size;
    let open = |cx: &mut AsyncApp, item: &Item, path: &Path| {
        with(cx, item, |app, w, cx| app.open_file(path, None, w, cx));
    };

    // The settings of the folder count as soon as the user trusts it.
    cx.update(|cx| start(able(), Default::default(), true, None, cx));
    drop(count(cx, 1, "the first window").await);
    expect(cx, &[(TRUST, "Trust Workspace")]);
    let args = ["-r", "--folder-uri", &address].map(Into::into);
    call(cx, "", args.into()).await;
    let item = shown(cx, "the settings of the folder", |app, cx| {
        asked(cx) && row(app, "notes.txt") && tab(app) == 3
    })
    .await;

    // Another program changes files.
    open(cx, &item, notes);
    shown(cx, "the file", |app, _| texts(app) == ["one\n"]).await;
    with(cx, &item, |app, _, _| {
        app.workspace.reveal(&folder.join("old/deep.txt"))
    });
    shown(cx, "the folder inside", |app, _| row(app, "old/deep.txt")).await;
    // Watching begins a moment after the window is there.
    for round in 0.. {
        fs::write(at("notes.txt"), format!("two {round}\n")).unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(500))
            .await;
        let follows = |app: &Workbench| texts(app)[0].starts_with("two");
        if item.1.read_with(cx, |app, _| follows(app)) {
            break;
        }
        assert!(round < 20, "nobody heard of the change");
    }
    fs::write(at("fresh.txt"), "fresh\n").unwrap();
    fs::remove_dir_all(at("old")).unwrap();
    shown(cx, "the rows of the Explorer", |app, _| {
        row(app, "fresh.txt") && !row(app, "old")
    })
    .await;
    fs::write(at(".vscode/settings.json"), settings.replace('3', "5")).unwrap();
    shown(cx, "the changed settings", |app, _| tab(app) == 5).await;

    // Settings that change here are written over there, with their comments.
    with(cx, &item, |app, _, cx| {
        app.write_setting(true, &["editor.tabSize"], json!(7), cx)
            .unwrap();
        assert_eq!(tab(app), 7);
    });
    let wanted = settings.replace('3', "7");
    let written = || fs::read_to_string(at(".vscode/settings.json")).unwrap();
    settled(cx, "the written settings", |_| written() == wanted).await;
    command(cx, &item, "settings.workspace");
    let own = folder.join(".vscode").join("settings.json");
    shown(cx, "the file with the settings", |app, _| {
        app.active_path() == Some(&own) && texts(app).contains(&wanted)
    })
    .await;
    draw(cx, &item, "remote-changes-settings");

    // A picture follows its file, too.
    open(cx, &item, &folder.join("photo.png"));
    let size = |app: &Workbench, cx: &App| app.active_viewer(cx).and_then(|it| it.read(cx).size());
    shown(cx, "the picture", |app, cx| {
        size(app, cx) == Some((120, 80))
    })
    .await;
    draw(cx, &item, "remote-changes-picture");
    picture(60, 90);
    shown(cx, "the other picture", |app, cx| {
        size(app, cx) == Some((60, 90))
    })
    .await;

    // Text that isn't saved comes back with the next start, and so does the
    // page about a file without text, in a window of its own.
    let raw = &folder.join("raw.bin");
    let about = |app: &Workbench| {
        let mut tabs = app.tabs.iter();
        tabs.any(|tab| matches!(tab, Tab::Unopened(page) if page.path == *raw && page.why == Why::Binary))
    };
    open(cx, &item, raw);
    shown(cx, "the page about a file", |app, _| about(app)).await;
    command(cx, &item, crate::workbench::auxiliary::MOVE);
    let apart = |app: &Workbench| {
        let own = app
            .tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Unopened(_)));
        let group = own.and_then(|ix| app.groups.group_of(ix));
        app.auxiliary_windows().len() == 1
            && group.is_some_and(|group| app.groups.window_of(group) != 0)
    };
    shown(cx, "the other window", |app, _| apart(app)).await;
    with(cx, &item, |app, w, cx| app.turn_home(w, cx));
    let search = &folder.join("old.code-search");
    let kept = |app: &Workbench| {
        app.tabs.iter().find_map(|tab| match tab {
            Tab::Search(page) if page.path() == Some(search) => {
                Some((page.dirty, page.doc.text.to_string()))
            }
            _ => None,
        })
    };
    open(cx, &item, search);
    shown(cx, "the search", |app, _| {
        kept(app) == Some((false, "nothing\n".to_owned()))
    })
    .await;
    with(cx, &item, |app, w, cx| {
        let Some(Tab::Search(page)) = app.tabs.get(app.active) else {
            unreachable!()
        };
        let state = page.doc.editor.clone();
        state.update(cx, |state, cx| {
            state.set_selected_range(0..0, cx);
            state.insert("mine, ", w, cx);
        });
    });
    shown(cx, "the changed search", |app, _| {
        kept(app).is_some_and(|(dirty, _)| dirty)
    })
    .await;
    // The cells of a notebook come back as well.
    let birds = &folder.join("birds.ipynb");
    let cells = |app: &Workbench| {
        app.tabs.iter().find_map(|tab| match tab {
            Tab::Notebook(book) if book.path.as_deref() == Some(birds) => {
                let text = book.texts().next()?.text.to_string();
                Some((book.dirty && tab.is_drafted(), text))
            }
            _ => None,
        })
    };
    open(cx, &item, birds);
    shown(cx, "the notebook", |app, _| {
        cells(app) == Some((false, "fly()".to_owned()))
    })
    .await;
    with(cx, &item, |app, w, cx| {
        let book = app.tabs[app.active].book().unwrap();
        let editor = book.texts().next().unwrap().editor.clone();
        editor.update(cx, |editor, cx| editor.replace_all("land()", w, cx));
    });
    shown(cx, "the changed notebook", |app, _| {
        cells(app) == Some((true, "land()".to_owned()))
    })
    .await;
    open(cx, &item, notes);
    shown(cx, "the file in front", |app, _| {
        app.active_path() == Some(notes)
    })
    .await;
    write_text(cx, &item, "not saved\n");
    command(cx, &item, QUIT);
    // The next window needs the file with the text.
    drop(item);
    restart(cx, true, able()).await;
    let item = shown(cx, "the text after a restart", |app, _| {
        app.active_path() == Some(notes)
            && app.tabs[app.active].dirty()
            && app.tabs[app.active].doc().unwrap().text == "not saved\n"
            && app.tabs.len() == 6
            && cells(app) == Some((true, "land()".to_owned()))
            && kept(app) == Some((true, "mine, nothing\n".to_owned()))
            && about(app)
            && apart(app)
    })
    .await;
    assert!(
        fs::read_to_string(at("notes.txt"))
            .unwrap()
            .starts_with("two")
    );
    shown(cx, "the settings after a restart", |app, _| tab(app) == 7).await;
    draw(cx, &item, "remote-changes-restored");
    command(cx, &item, "saveAll");
    settled(cx, "the saved search", |_| {
        fs::read(at("old.code-search")).unwrap() == b"# Query: cat\n\nmine, nothing\n"
    })
    .await;
    settled(cx, "the saved text", |_| {
        fs::read(at("notes.txt")).unwrap() == b"not saved\n"
    })
    .await;
    settled(cx, "the saved notebook", |_| {
        let text = fs::read_to_string(at("birds.ipynb")).unwrap();
        serde_json::from_str::<serde_json::Value>(&text)
            .is_ok_and(|book| book["cells"][0]["source"] == json!(["land()"]))
    })
    .await;
    shown(cx, "no changes", |app, _| !app.tabs.iter().any(Tab::dirty)).await;
    drop(item);

    // A folder that isn't there.
    expect(cx, &[(GONE, "Cancel")]);
    let missing = remote::uri(&folder.join("nowhere")).unwrap();
    let args = ["-r", "--folder-uri", &missing].map(Into::into);
    call(cx, "", args.into()).await;
    shown(cx, "the question about the folder", |_, cx| asked(cx)).await;
    println!(
        "Verified changes to files of another computer, the settings of its folder, a picture, unsaved text after a restart, and a folder that is gone."
    );
}
