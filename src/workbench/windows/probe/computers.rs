//! Windows for another computer, from the command line, the recent list and
//! the start before. Their extension is installed for windows without a folder.
use super::{starting::call, *};
use crate::{installed, remote, workbench::smoke::signed_registry::archive};
use std::ffi::OsString;

pub(super) const PLACE: &str = "test+box";
pub(super) const TRUST: &str = "Do you trust the authors of this workspace?";

/// Without extensions, nobody finds the other computer.
pub(super) fn able() -> Launch {
    Launch::empty(false)
}

/// The extension of the checks as a package.
pub(super) fn package() -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    let names = ["package.json", "extension.cjs", "server.cjs", "leash.mjs"];
    let files = names.map(|name| {
        (
            format!("extension/{name}"),
            fs::read(dir.join(name)).unwrap(),
        )
    });
    archive(&files.each_ref().map(|(name, data)| (&**name, &**data)))
}

pub(super) async fn exercise(cx: &mut AsyncApp) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there))
        .unwrap()
        .join("files");
    fs::write(there.join("notes.txt"), "over there\n").unwrap();
    let text = there.to_str().unwrap().replace('\\', "/");
    let text = format!("/{}", text.trim_start_matches('/'));
    let folder = &remote::path(PLACE, &text).unwrap();
    let address = remote::uri(folder).unwrap();
    let data = settings::profile().unwrap();
    let listed = || fs::read_to_string(data.join("recent.json")).unwrap_or_default();

    let set = installed::without_folder().unwrap();
    fs::create_dir_all(&set).unwrap();
    fs::write(set.join("local.remote.vsix"), package()).unwrap();
    let connected = |app: &Workbench| app.distant.reach() == distant::Reach::Here;
    let shows = |app: &Workbench| {
        connected(app) && app.workspace.position(&folder.join("notes.txt")).is_some()
    };

    // A window for the folder. It takes the extension that finds the computer
    // and asks about trust once it is there.
    cx.update(|cx| start(able(), Default::default(), true, None, cx));
    let first = count(cx, 1, "the first window").await.remove(0);
    expect(cx, &[(TRUST, "Trust Workspace")]);
    let args = vec!["-r".into(), "--folder-uri".into(), address.clone().into()];
    let (out, err) = call(cx, "", args).await;
    assert_eq!((&*out, &*err), ("", ""));
    drop(first);
    settled(cx, "the folder over there", |cx| {
        let ready = |app: &Workbench| shows(app) && app.is_trusted();
        asked(cx) && items(cx).iter().any(|item| ready(item.1.read(cx)))
    })
    .await;
    let mut item = count(cx, 1, "the same window").await.remove(0);
    with(cx, &item, |app, w, cx| {
        assert_eq!(&app.workspace.root, folder);
        assert!(app.is_trusted() && !app.trust.trusted);
        assert_eq!(app.window_name(), "files [Test: box]");
        assert_eq!(
            (app.remote_name(), app.connection_word()),
            ("test", "connected")
        );
        let title = app.window_title(app.active, w, cx);
        assert!(title.contains("files [Test: box]"), "{title}");
    });
    draw(cx, &item, "remote-windows-folder");
    settled(cx, "the recent list", |_| listed().contains(&address)).await;
    assert!(!listed().contains("\\u0000"));

    // One more start with a file on that computer comes to this window.
    let mut file = format!("{text}/notes.txt");
    file.push_str(":1:3");
    let args = ["-r", "--remote", PLACE, "--goto", &file].map(OsString::from);
    call(cx, "", args.into()).await;
    settled(cx, "the file", |cx| {
        texts(item.1.read(cx)) == ["over there\n"]
    })
    .await;
    draw(cx, &item, "remote-windows-file");

    // So does a link of another program, once the user agrees.
    let link = |rest: &str| {
        let url = format!("code-gpui://vscode-remote/{PLACE}{text}{rest}");
        ["--open-url", "--", &url].map(OsString::from).into()
    };
    fs::write(there.join("linked.txt"), "one\ntwo\nthree\n").unwrap();
    let question = |rest: &str, what: &str| {
        format!(
            "An external application wants to open 'vscode-remote://{PLACE}{text}{rest}' in Code GPUI. Do you want to open this {what}?"
        )
    };
    let file = question("/linked.txt:2:3", "file or folder");
    let folder_there = question("/deep", "folder");
    for (answer, opens) in [("No", 1), ("Yes", 2)] {
        cx.update(|cx| answers::expect(cx, &file, answer));
        call(cx, "", link("/linked.txt:2:3")).await;
        settled(cx, "the question about a link", asked).await;
        settled(cx, "the linked file", |cx| {
            item.1.read(cx).tabs.len() == opens
        })
        .await;
    }
    settled(cx, "the text of the link", |cx| {
        texts(item.1.read(cx)).contains(&"one\ntwo\nthree\n".to_owned())
    })
    .await;
    with(cx, &item, |app, _, cx| {
        let editor = app.tabs[app.active].editor().unwrap().read(cx);
        assert_eq!(editor.cursor_position().line, 1);
    });
    command(cx, &item, "close");
    // A folder can have a window of its own.
    fs::create_dir_all(there.join("deep")).unwrap();
    cx.update(|cx| answers::expect(cx, &folder_there, "Yes, and Don't Ask Again"));
    call(cx, "", link("/deep?windowId=_blank")).await;
    let deep = folder.join("deep");
    settled(cx, "the folder of a link", |cx| {
        let ready = |app: &Workbench| app.workspace.root == deep && connected(app);
        asked(cx) && items(cx).iter().any(|item| ready(item.1.read(cx)))
    })
    .await;
    let mut both = count(cx, 2, "the window of the link").await;
    let kept = cx.update(|cx| preferences(cx));
    assert_eq!(kept[app_links::THERE], false);
    assert_eq!(kept[app_links::SETTING], Value::Null);
    both.retain(|other| other.0 != item.0);
    draw(cx, &both[0], "remote-windows-link");
    command(cx, &both[0], CLOSE);
    drop(both);
    count(cx, 1, "the first window again").await;

    // The next start brings it back, without another question.
    command(cx, &item, QUIT);
    drop(item);
    restart(cx, true, able()).await;
    settled(cx, "the folder after a restart", |cx| {
        items(cx).iter().any(|item| shows(item.1.read(cx)))
    })
    .await;
    item = count(cx, 1, "the restored window").await.remove(0);
    with(cx, &item, |app, _, _| assert!(app.is_trusted()));

    // Without its folder, the window stays on the other computer.
    command(cx, &item, CLOSE_FOLDER);
    drop(item);
    settled(cx, "a window without a folder", |cx| {
        let list = items(cx);
        list.iter().any(|item| {
            let app = item.1.read(cx);
            app.workspace.project.is_empty() && connected(app)
        })
    })
    .await;
    item = count(cx, 1, "the window without its folder")
        .await
        .remove(0);
    with(cx, &item, |app, _, _| {
        assert_eq!(app.authority(), Some(PLACE))
    });
    draw(cx, &item, "remote-windows-empty");

    // The recent list knows the way back.
    with(cx, &item, |app, w, cx| app.command(&Cmd("recent"), w, cx));
    draw(cx, &item, "remote-windows-recent");
    with(cx, &item, |app, w, cx| {
        app.dismiss(w, cx);
        app.open_recent(recent::Entry::Folder(folder.clone()), Place::Same, w, cx);
    });
    drop(item);
    settled(cx, "the folder from the recent list", |cx| {
        items(cx).iter().any(|item| shows(item.1.read(cx)))
    })
    .await;
    item = count(cx, 1, "the window with the folder").await.remove(0);

    // Nothing of the other computer stays when the connection closes.
    command(cx, &item, CLOSE_REMOTE);
    drop(item);
    settled(cx, "a window of this computer", |cx| {
        let list = items(cx);
        list.iter()
            .any(|item| item.1.read(cx).authority().is_none())
    })
    .await;
    item = count(cx, 1, "the window of this computer").await.remove(0);
    with(cx, &item, |app, _, _| {
        assert!(app.workspace.project.is_empty() && app.trust.trusted);
        assert_eq!((app.remote_name(), app.connection_word()), ("", ""));
    });
    draw(cx, &item, "remote-windows-closed");
    println!(
        "Verified windows for another computer from the command line and the recent list, their extension, name and trust, a restart, and the way back to this computer."
    );
}
