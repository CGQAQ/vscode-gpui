//! A window with several folders of another computer. Each brings its
//! settings, tasks and repository along, and a file on this computer keeps
//! them together. The server stays all the time.
use super::{
    computers::{PLACE, TRUST, able, package},
    files::{choose, told},
    starting::call,
    *,
};
use crate::{
    installed, remote,
    workbench::{
        source_control::git_fixture,
        terminals::{profiles, sessions::probe as shells},
    },
};
use std::ffi::OsString;

const HERE: &str = "Save this file on this computer?";

fn names(app: &Workbench) -> Vec<String> {
    let folders = app.workspace.project.folders.iter();
    folders.map(|folder| folder.name.clone()).collect()
}

/// The connection is there, with all that needs the trust of the user.
fn ready(app: &Workbench) -> bool {
    let connected = app.distant.reach() == distant::Reach::Here;
    connected && app.is_trusted() && app.shells_there().is_ok()
}

/// The only window, whichever workbench it has by now.
async fn shown(cx: &mut AsyncApp, folders: &[&str]) -> Item {
    settled(cx, &folders.concat(), |cx| {
        let mut all = items(cx).into_iter();
        asked(cx)
            && all.any(|item| {
                let app = item.1.read(cx);
                ready(app) && names(app) == folders
            })
    })
    .await;
    let item = count(cx, 1, "the window with the folders").await.remove(0);
    draw(cx, &item, "");
    item
}

/// Let the next change of the folders pass, as a user would.
fn agree(cx: &mut AsyncApp, item: &Item) {
    with(cx, item, |app, _, _| {
        app.folder_changes.decisions.push_back(true);
    });
}

fn found(app: &Workbench) -> Vec<String> {
    let folder = |path: &Path| app.workspace.project.folder(path);
    let name = |path: &Path| {
        let folder = folder(path).unwrap();
        let rest = path.strip_prefix(&folder.path).unwrap();
        Path::new(&folder.name).join(rest).display().to_string()
    };
    let matches = app.search.matches.iter();
    matches.map(|found| name(&found.path)).collect()
}

async fn search(cx: &mut AsyncApp, item: &Item, include: &str, expected: &[&str]) {
    let include = include.to_owned();
    with(cx, item, |app, w, cx| {
        for (input, text) in [
            (app.search.include.clone(), include),
            (app.search.query.clone(), "needle".into()),
        ] {
            input.update(cx, |input, cx| input.set_value(text, w, cx));
        }
        app.run_search(cx);
    });
    draw(cx, item, "");
    settled(cx, "the results", |cx| {
        let app = item.1.read(cx);
        !app.search.searching && app.search.matches.len() == expected.len()
    })
    .await;
    let mut all = item.1.read_with(cx, |app, _| found(app));
    all.sort();
    assert_eq!(all, expected);
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there))
        .unwrap()
        .join("files");
    for (name, size) in [("api", 3), ("web", 5)] {
        let dir = there.join(name);
        fs::create_dir_all(dir.join(".vscode")).unwrap();
        fs::create_dir_all(dir.join("out")).unwrap();
        fs::write(dir.join("main.txt"), format!("needle of {name}\n")).unwrap();
        fs::write(dir.join("out").join("main.txt"), "needle\n").unwrap();
        let settings = json!({"editor.tabSize": size, "search.exclude": {"out": name == "api"}});
        fs::write(dir.join(".vscode/settings.json"), settings.to_string()).unwrap();
        let task = json!({"label": format!("Build {name}"), "type": "shell", "command": "echo"});
        let tasks = json!({"version": "2.0.0", "tasks": [task]});
        fs::write(dir.join(".vscode/tasks.json"), tasks.to_string()).unwrap();
        git_fixture::run(&dir, &["init", "--template=", "-b", name]);
    }
    let text = there.to_str().unwrap().replace('\\', "/");
    let text = format!("/{}", text.trim_start_matches('/'));
    let folder = remote::path(PLACE, &text).unwrap();
    let [api, web] = &["api", "web"].map(|name| folder.join(name));
    let address = |path: &Path| remote::uri(path).unwrap();
    let set = installed::without_folder().unwrap();
    fs::create_dir_all(&set).unwrap();
    fs::write(set.join("local.remote.vsix"), package()).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    let node = std::env::var("CODE_GPUI_NODE").expect("a program that both sides have");
    let shell = json!({"path": node, "args": [fixture.join("shell.mjs"), "usual"]});
    configure(
        cx,
        json!({
            (profiles::key("defaultProfile")): "Usual",
            (profiles::key("profiles")): { "Usual": shell },
            "files.simpleDialog.enable": true,
        }),
    );

    // The window begins with one folder and gets another one from a dialog.
    cx.update(|cx| start(able(), Default::default(), true, None, cx));
    drop(count(cx, 1, "the first window").await);
    expect(cx, &[(TRUST, "Trust Workspace")]);
    let one = ["-r", "--folder-uri", &address(api)].map(OsString::from);
    call(cx, "", one.into()).await;
    let item = shown(cx, &["api"]).await;
    // A folder of this computer can't come along.
    let here = workspace::canonicalize(tmp).unwrap();
    with(cx, &item, |app, w, cx| {
        app.change_folders(None, vec![here.clone()], w, cx);
    });
    told(cx, &item, "must be on the same computer").await;
    agree(cx, &item);
    command(cx, &item, "addFolder");
    let wanted = PathBuf::from(remote::there(web).unwrap());
    settled(cx, "the folders over there", |cx| {
        matches!(&item.1.read(cx).picker, Some(Picker::Path(dialog)) if dialog.busy.is_none() && !dialog.rows.is_empty())
    })
    .await;
    draw(cx, &item, "remote-folders-dialog");
    choose(cx, &item, &wanted).await;
    draw(cx, &item, "remote-folders-dialog-after");
    drop(item);
    let item = shown(cx, &["api", "web"]).await;
    with(cx, &item, |app, w, cx| {
        let title = app.window_title(app.active, w, cx);
        assert!(title.contains("Untitled (Workspace)"), "{title}");
        assert_eq!(app.remote_name(), "test");
        for path in [api, web] {
            app.workspace.reveal(&path.join("main.txt"));
        }
    });

    // Each has its own settings, and the repositories of both are known.
    let sizes = |app: &Workbench| {
        [api, web].map(|folder| {
            let size = app
                .settings
                .at(Some(&folder.join("a.txt")), "editor.tabSize", "");
            size.as_i64()
        })
    };
    settled(cx, "the settings of both", |cx| {
        sizes(item.1.read(cx)) == [Some(3), Some(5)]
    })
    .await;
    settled(cx, "both repositories", |cx| {
        let mut roots = item.1.read(cx).known_roots();
        roots.sort();
        roots == [api.clone(), web.clone()]
    })
    .await;
    with(cx, &item, |app, w, cx| {
        app.open_file(&web.join("main.txt"), None, w, cx);
        app.bottom_height = 260.;
    });
    settled(cx, "the file", |cx| {
        texts(item.1.read(cx)) == ["needle of web\n"]
    })
    .await;
    draw(cx, &item, "remote-folders");

    // A search looks into both with the rules of each.
    let all = ["api/main.txt", "web/main.txt", "web/out/main.txt"];
    let all = all.map(|name| name.replace('/', std::path::MAIN_SEPARATOR_STR));
    let all = all.each_ref().map(|name| name.as_str());
    command(cx, &item, find_view::FIND);
    search(cx, &item, "", &all).await;
    draw(cx, &item, "remote-folders-search");
    search(cx, &item, "./web/main.txt", &all[1..2]).await;

    // Tasks say where they are from.
    command(cx, &item, "runTask");
    settled(cx, "the tasks of both", |cx| {
        let app = item.1.read(cx);
        let has = |name: &str| app.choices.iter().any(|row| row.title == name);
        has("Build api") && has("Build web")
    })
    .await;
    draw(cx, &item, "remote-folders-tasks");
    with(cx, &item, |app, w, cx| app.dismiss(w, cx));

    // A new terminal asks for the folder. The one of the active file is first.
    command(cx, &item, "terminalNew");
    draw(cx, &item, "remote-folders-terminal");
    with(cx, &item, |app, w, cx| {
        assert!(matches!(app.picker, Some(Picker::TerminalFolder(_))));
        let titles: Vec<_> = app.choices.iter().map(|row| row.title.clone()).collect();
        assert_eq!(titles, ["web", "api"]);
        let mut details = app.choices.iter().map(|row| row.detail.as_ref());
        assert!(
            details.all(|detail: &str| detail.contains("there/files")),
            "{:?}",
            app.choices[0].detail
        );
        app.choose(1, w, cx);
    });
    settled(cx, "the terminal", |cx| shells::count(item.1.read(cx)) == 1).await;
    let says = |app: &Workbench, cx: &App, text: &str| {
        let term = app.active_terminal();
        term.is_some_and(|term| term.read(cx).all_text().contains(text))
    };
    settled(cx, "the shell", |cx| says(item.1.read(cx), cx, "there ")).await;
    with(cx, &item, |app, _, cx| {
        let term = app.active_terminal().unwrap().clone();
        term.update(cx, |term, cx| term.run_text("folder", true, false, cx));
    });
    settled(cx, "its folder", |cx| {
        let term = item.1.read(cx).active_terminal().unwrap();
        let text = term.read(cx).all_text().replace(['\r', '\n'], "");
        // A program names its drive in upper case, and the window in lower case.
        let wanted = format!("in {}", there.join("api").display());
        text.to_lowercase().contains(&wanted.to_lowercase())
    })
    .await;
    draw(cx, &item, "");

    // Another order, and a file that keeps it on this computer.
    agree(cx, &item);
    with(cx, &item, |app, w, cx| app.move_folder(web, true, w, cx));
    drop(item);
    let item = shown(cx, &["web", "api"]).await;
    let file = here.join("Far.code-workspace");
    // The trust so far was only for the session.
    let questions = [(HERE, "Save on This Computer"), (TRUST, "Trust Workspace")];
    expect(cx, &questions);
    command(cx, &item, "saveWorkspaceAs");
    choose(cx, &item, &file).await;
    drop(item);
    settled(cx, "the file", |_| file.is_file()).await;
    let read = || -> Value { serde_json::from_slice(&fs::read(&file).unwrap()).unwrap() };
    let folders = [web, api].map(|path| json!({"uri": address(path)}));
    assert_eq!(
        read(),
        json!({"folders": folders, "remoteAuthority": PLACE})
    );
    let item = shown(cx, &["web", "api"]).await;
    with(cx, &item, |app, _, _| {
        assert_eq!(app.workspace.project.file.as_ref(), Some(&file));
        assert_eq!(app.authority(), Some(PLACE));
    });
    // The program in the terminal goes on.
    settled(cx, "its terminal", |cx| {
        let app = item.1.read(cx);
        shells::count(app) == 1 && says(app, cx, "there ")
    })
    .await;
    with(cx, &item, |app, _, cx| {
        let term = app.active_terminal().unwrap().clone();
        term.update(cx, |term, cx| {
            term.run_text("print goes on", true, false, cx);
        });
    });
    settled(cx, "the same program", |cx| {
        says(item.1.read(cx), cx, "\ngoes on")
    })
    .await;
    draw(cx, &item, "remote-folders-file");

    // The next start brings the window back with everything in it.
    command(cx, &item, QUIT);
    drop(item);
    restart(cx, true, able()).await;
    let item = shown(cx, &["web", "api"]).await;
    settled(cx, "the file after the restart", |cx| {
        texts(item.1.read(cx)) == ["needle of web\n"]
    })
    .await;
    settled(cx, "the settings after the restart", |cx| {
        sizes(item.1.read(cx)) == [Some(3), Some(5)]
    })
    .await;
    settled(cx, "the terminal after the restart", |cx| {
        shells::count(item.1.read(cx)) == 1
    })
    .await;
    draw(cx, &item, "remote-folders-restart");

    // A folder goes, also from the file.
    agree(cx, &item);
    with(cx, &item, |app, w, cx| {
        app.change_folders(Some(web), vec![], w, cx);
    });
    drop(item);
    let item = shown(cx, &["api"]).await;
    assert_eq!(read()["folders"], json!([{"uri": address(api)}]));
    assert_eq!(read()["remoteAuthority"], PLACE);
    drop(item);

    // A start can name several folders at once.
    expect(cx, &[(TRUST, "Trust Workspace")]);
    let both = [
        "-r",
        "--folder-uri",
        &address(api),
        "--folder-uri",
        &address(web),
    ];
    call(cx, "", both.map(OsString::from).into()).await;
    let item = shown(cx, &["api", "web"]).await;
    with(cx, &item, |app, _, _| {
        assert_eq!(app.workspace.project.file, None);
    });
    println!(
        "Verified several folders of another computer in one window: a folder from a dialog, settings, repositories, searches, tasks and terminals of each, their order, a file that keeps them, a restart, and the command line."
    );
}
