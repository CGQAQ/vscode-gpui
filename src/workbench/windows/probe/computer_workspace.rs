//! A workspace file that is on another computer, beside its folders. The
//! server stays all the time.
use super::{
    computer_folders::{agree, names, shown},
    computers::{PLACE, TRUST, able, package},
    files::{choose, press, told},
    starting::call,
    *,
};
use crate::{installed, remote};
use std::ffi::OsString;

const GONE: &str = "Workspace does not exist";

async fn dialog(cx: &mut AsyncApp, item: &Item, id: &'static str, path: &Path) {
    command(cx, item, id);
    listed(cx, item).await;
    choose(cx, item, path).await;
}

async fn listed(cx: &mut AsyncApp, item: &Item) {
    settled(cx, "the files over there", |cx| {
        matches!(&item.1.read(cx).picker, Some(Picker::Path(dialog)) if dialog.busy.is_none() && !dialog.rows.is_empty())
    })
    .await;
}

/// The dialog begins over there. A button brings the files of this computer.
pub(super) async fn save_here(cx: &mut AsyncApp, item: &Item, path: &Path) {
    command(cx, item, "saveWorkspaceAs");
    listed(cx, item).await;
    draw(cx, item, "");
    with(cx, item, |app, w, cx| app.show_local(w, cx));
    settled(cx, "the files here", |cx| {
        matches!(&item.1.read(cx).picker, Some(Picker::Path(dialog)) if dialog.on.there.is_none() && dialog.busy.is_none())
    })
    .await;
    choose(cx, item, path).await;
}

/// The window goes on with this file.
async fn moved(cx: &mut AsyncApp, file: &Path, folders: &[&str]) -> Item {
    settled(cx, "the window with the file", |cx| {
        let has = |item: &Item| item.1.read(cx).workspace.project.file.as_deref() == Some(file);
        items(cx).iter().any(has)
    })
    .await;
    shown(cx, folders).await
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there))
        .unwrap()
        .join("files");
    for (name, size) in [("api", 3), ("web", 5)] {
        let dir = there.join(name);
        fs::create_dir_all(dir.join(".vscode")).unwrap();
        fs::write(dir.join("main.txt"), format!("needle of {name}\n")).unwrap();
        let settings = json!({"editor.tabSize": size});
        fs::write(dir.join(".vscode/settings.json"), settings.to_string()).unwrap();
    }
    let own = there.join("Team.code-workspace");
    let first = "{\n  // Ours\n  \"folders\": [{\"path\": \"api\"}],\n  \"settings\": {\"editor.tabSize\": 7}\n}\n";
    fs::write(&own, first).unwrap();
    // The server can be in the middle of writing it.
    let read = |path: &Path| {
        let look = || crate::jsonc::jsonc(&fs::read_to_string(path).ok()?).ok();
        let mut looks = (0..100).map(|_| {
            std::thread::sleep(Duration::from_millis(20));
            look()
        });
        look().or_else(|| looks.find_map(|found| found)).unwrap()
    };
    let text = there.to_str().unwrap().replace('\\', "/");
    let text = format!("/{}", text.trim_start_matches('/'));
    let folder = remote::path(PLACE, &text).unwrap();
    let [api, web, team] = &["api", "web", "Team.code-workspace"].map(|name| folder.join(name));
    let open = |path: &Path, kind: &str| {
        let words = ["-r", kind, &remote::uri(path).unwrap()].map(OsString::from);
        words.to_vec()
    };
    let set = installed::without_folder().unwrap();
    fs::create_dir_all(&set).unwrap();
    fs::write(set.join("local.remote.vsix"), package()).unwrap();
    configure(cx, json!({"files.simpleDialog.enable": true}));

    // The window knows its folders as soon as it is connected.
    cx.update(|cx| start(able(), Default::default(), true, None, cx));
    drop(count(cx, 1, "the first window").await);
    expect(cx, &[(TRUST, "Trust Workspace")]);
    call(cx, "", open(team, "--file-uri")).await;
    let item = shown(cx, &["api"]).await;
    let sizes = |app: &Workbench| {
        [api, web, &folder].map(|folder| {
            let path = folder.join("a.txt");
            let size = app.settings.at(Some(&path), "editor.tabSize", "");
            size.as_i64().unwrap_or_default()
        })
    };
    settled(cx, "the settings", |cx| sizes(item.1.read(cx)) == [3, 7, 7]).await;
    with(cx, &item, |app, w, cx| {
        assert_eq!(app.workspace.project.file.as_ref(), Some(team));
        let title = app.window_title(app.active, w, cx);
        assert!(title.contains("Team (Workspace) [Test: box]"), "{title}");
        app.workspace.reveal(&api.join("main.txt"));
        app.open_file(&api.join("main.txt"), None, w, cx);
    });
    settled(cx, "a file", |cx| {
        texts(item.1.read(cx)) == ["needle of api\n"]
    })
    .await;
    draw(cx, &item, "remote-workspace");

    // What changes here goes into the file over there.
    agree(cx, &item);
    dialog(
        cx,
        &item,
        "addFolder",
        Path::new(&remote::there(web).unwrap()),
    )
    .await;
    drop(item);
    let item = shown(cx, &["api", "web"]).await;
    let both = json!([{"path": "api"}, {"path": "web"}]);
    settled(cx, "both folders in the file", |_| {
        read(&own)["folders"] == both
    })
    .await;
    settled(cx, "the settings of both", |cx| {
        sizes(item.1.read(cx)) == [3, 5, 7]
    })
    .await;
    with(cx, &item, |app, _, cx| {
        app.write_preference(true, "editor.tabSize", json!(6), cx)
            .unwrap();
    });
    settled(cx, "the setting in the file", |_| {
        read(&own)["settings"]["editor.tabSize"] == 6
    })
    .await;
    let text = fs::read_to_string(&own).unwrap();
    assert!(text.starts_with("{\n  // Ours\n"), "{text}");
    assert!(!text.contains("remoteAuthority"), "{text}");
    settled(cx, "the new setting", |cx| {
        sizes(item.1.read(cx)) == [3, 5, 6]
    })
    .await;

    // Somebody else changes the file. The user decides about new folders once.
    let write = |folders: Value, size: usize| {
        let value = json!({"folders": folders, "settings": {"editor.tabSize": size}});
        fs::write(&own, value.to_string()).unwrap();
    };
    with(cx, &item, |app, _, _| {
        app.folder_changes.decisions.push_back(false)
    });
    write(json!([{"path": "web"}]), 8);
    settled(cx, "the setting from there", |cx| {
        sizes(item.1.read(cx)) == [3, 5, 8]
    })
    .await;
    settled(cx, "the first answer", |cx| {
        item.1.read(cx).folder_changes.decisions.is_empty()
    })
    .await;
    write(json!([{"path": "web"}]), 9);
    settled(cx, "the next setting", |cx| {
        sizes(item.1.read(cx)) == [3, 5, 9]
    })
    .await;
    item.1
        .read_with(cx, |app, _| assert_eq!(names(app), ["api", "web"]));
    agree(cx, &item);
    write(
        json!([{"path": "web"}, {"path": "api", "name": "Service"}]),
        9,
    );
    drop(item);
    let item = shown(cx, &["web", "Service"]).await;
    draw(cx, &item, "remote-workspace-changed");

    // The next start brings the window back. These folders are new to the
    // trust of the user.
    expect(cx, &[(TRUST, "Trust Workspace")]);
    command(cx, &item, QUIT);
    drop(item);
    restart(cx, true, able()).await;
    let item = shown(cx, &["web", "Service"]).await;
    settled(cx, "the file after the restart", |cx| {
        texts(item.1.read(cx)) == ["needle of api\n"]
    })
    .await;
    settled(cx, "the settings after the restart", |cx| {
        sizes(item.1.read(cx)) == [3, 5, 9]
    })
    .await;
    draw(cx, &item, "remote-workspace-restart");

    // A copy beside the folders needs no name of the computer, one here does.
    let copy = there.join("web").join("Copy.code-workspace");
    let wanted = web.join("Copy.code-workspace");
    dialog(
        cx,
        &item,
        "saveWorkspaceAs",
        Path::new(&remote::there(&wanted).unwrap()),
    )
    .await;
    drop(item);
    settled(cx, "the copy over there", |_| copy.is_file()).await;
    let item = moved(cx, &wanted, &["web", "Service"]).await;
    let folders = json!([{"path": "."}, {"path": "../api", "name": "Service"}]);
    assert_eq!(
        read(&copy),
        json!({"folders": folders, "settings": {"editor.tabSize": 9}})
    );
    let near = workspace::canonicalize(tmp)
        .unwrap()
        .join("Near.code-workspace");
    save_here(cx, &item, &near).await;
    drop(item);
    settled(cx, "the copy here", |_| near.is_file()).await;
    let item = moved(cx, &near, &["web", "Service"]).await;
    let uri = |path: &Path| remote::uri(path).unwrap();
    let folders = json!([{"uri": uri(web)}, {"name": "Service", "uri": uri(api)}]);
    assert_eq!(
        (&read(&near)["folders"], &read(&near)["remoteAuthority"]),
        (&folders, &json!(PLACE))
    );
    drop(item);

    // The folder around a workspace file offers it.
    expect(cx, &[(TRUST, "Trust Workspace")]);
    call(cx, "", open(&folder, "--folder-uri")).await;
    let item = shown(cx, &["files"]).await;
    told(
        cx,
        &item,
        "This folder contains a workspace file 'Team.code-workspace'",
    )
    .await;
    draw(cx, &item, "remote-workspace-found");
    press(cx, &item, "Open Workspace");
    drop(item);
    drop(moved(cx, team, &["web", "Service"]).await);

    // Nobody finds this one.
    expect(cx, &[(GONE, "Cancel")]);
    call(
        cx,
        "",
        open(&folder.join("gone.code-workspace"), "--file-uri"),
    )
    .await;
    settled(cx, "the question about the missing file", |cx| {
        asked(cx)
            && items(cx)
                .iter()
                .any(|item| item.1.read(cx).distant.reach() == distant::Reach::Here)
    })
    .await;
    let item = count(cx, 1, "the window without folders").await.remove(0);
    assert!(item.1.read_with(cx, |app, _| names(app).is_empty()));
    draw(cx, &item, "remote-workspace-gone");
    println!(
        "Verified a workspace file on another computer: its folders and settings, changes from here and there, a restart, copies on both computers, a folder that offers it, and a file that is gone."
    );
}
