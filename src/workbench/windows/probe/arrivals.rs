//! Where new tabs, folders and files go: the button after the last tab, small
//! commands for folders and the recent list, and files from dialogs and from a
//! second start.
use super::*;
use crate::workbench::{new_tab, projects::commands as ways};
use files::choose;
use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
use options::set;

/// Click the button after the last tab of a group.
fn press(cx: &mut AsyncApp, item: &Item, group: usize) {
    draw(cx, item, "");
    let name = group.to_string();
    let place = (item.1).read_with(cx, |app, _| app.parts.links.button_at("new-tab", &name));
    let position = place.expect("a button after the tabs").center();
    let button = MouseButton::Left;
    let down = MouseDownEvent {
        button,
        position,
        click_count: 1,
        ..Default::default()
    };
    let up = MouseUpEvent {
        button,
        position,
        click_count: 1,
        ..Default::default()
    };
    item.0
        .update(cx, |_, w, cx| {
            w.dispatch_event(PlatformInput::MouseDown(down), cx);
            w.dispatch_event(PlatformInput::MouseUp(up), cx);
        })
        .unwrap();
    let menus = smoke::opened_menus();
    let [(about, _)] = &menus[..] else {
        panic!("a click opens one menu, not {menus:?}");
    };
    assert_eq!(about, "new-tab");
}

/// What the menu has. The first one was picked last.
fn offers(cx: &mut AsyncApp, item: &Item) -> Vec<&'static str> {
    let kinds = (item.1).read_with(cx, |app, _| app.new_tab_kinds());
    kinds.into_iter().map(|(_, title)| title).collect()
}

fn pick(cx: &mut AsyncApp, item: &Item, group: usize, id: &'static str) {
    press(cx, item, group);
    with(cx, item, |app, w, cx| {
        let action = new_tab::NewTabAction::new(app.groups.id(group), id);
        w.dispatch_action(Box::new(action), cx);
    });
    draw(cx, item, "");
}

fn names(cx: &mut AsyncApp, item: &Item, group: usize) -> Vec<String> {
    item.1.read_with(cx, |app, _| {
        let tabs = app.groups.indices(group).iter();
        tabs.map(|ix| app.tab_name(*ix)).collect()
    })
}

fn folders(app: &Workbench) -> Vec<PathBuf> {
    let folders = app.workspace.project.folders.iter();
    folders.map(|folder| folder.path.clone()).collect()
}

fn ask(cx: &mut AsyncApp, item: &Item, op: &str, paths: Vec<PathBuf>) {
    let request = host::WindowRequest {
        op: op.into(),
        paths,
        files: vec![],
        place: None,
        authority: None,
    };
    with(cx, item, |app, w, cx| app.window_request(request, w, cx));
}

/// Another process gets these arguments and has to end without a window.
async fn second_start(cx: &mut AsyncApp, args: &[&std::ffi::OsStr]) {
    let mut second = std::process::Command::new(std::env::current_exe().unwrap())
        .args(args)
        .env_remove("TERM_PROGRAM")
        .stdin(std::process::Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..200 {
        if let Some(status) = second.try_wait().unwrap() {
            return assert!(status.success());
        }
        let pause = Duration::from_millis(50);
        cx.background_executor().timer(pause).await;
    }
    second.kill().unwrap();
    panic!("The second start has a window of its own");
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let [api, web, docs] = ["api", "web", "docs"].map(|name| base.join(name));
    for folder in [&api, &web, &docs] {
        fs::create_dir_all(folder).unwrap();
        for name in ["a.txt", "b.txt"] {
            fs::write(folder.join(name), format!("one\ntwo\n{name}\n")).unwrap();
        }
    }
    let launch = Launch {
        project: workspace::Project::open(vec![api.clone()]).unwrap(),
        files: vec![api.join("a.txt").into(), api.join("b.txt").into()],
        ..plain()
    };
    cx.update(|cx| start(launch, Default::default(), false, None, cx));
    let first = count(cx, 1, "the first window").await.remove(0);
    settled(cx, "the session", |cx| first.1.read(cx).session.is_some()).await;

    // Nothing there until somebody asks for it.
    let shown = |app: &Workbench| app.parts.links.button_at("new-tab", "0").is_some();
    assert!(!first.1.read_with(cx, |app, _| shown(app)));
    let simple = json!({"files.simpleDialog.enable": true});
    let mut settings = simple.clone();
    settings["workbench.editor.newTabButton"] = json!(true);
    set(cx, settings);
    let kinds = offers(cx, &first);
    assert_eq!(
        kinds[..2],
        ["New Untitled Text File", "New Markdown Document"]
    );
    with(cx, &first, |app, w, cx| app.activate(0, w, cx));
    draw(cx, &first, "new-tab-button");
    pick(cx, &first, 0, new_tab::MARKDOWN);
    assert_eq!(offers(cx, &first)[0], "New Markdown Document");
    // It opens behind the last tab, not beside the active one.
    assert_eq!(names(cx, &first, 0), ["a.txt", "b.txt", "Untitled-1"]);
    let language = |app: &Workbench| app.tabs[app.active].doc().unwrap().language().to_owned();
    assert_eq!(first.1.read_with(cx, |app, _| language(app)), "markdown");
    // Each group has a button of its own.
    command(cx, &first, "split");
    with(cx, &first, |app, w, cx| app.focus_group_at(0, w, cx));
    pick(cx, &first, 1, new_tab::TEXT);
    assert_eq!(names(cx, &first, 1).last().unwrap(), "Untitled-2");
    assert_eq!(names(cx, &first, 0).len(), 3);
    assert_eq!(offers(cx, &first)[0], "New Untitled Text File");
    first.1.read_with(cx, |app, _| {
        assert_eq!(
            (app.groups.focused(), language(app).as_str()),
            (1, "plaintext")
        );
    });
    draw(cx, &first, "new-tab-groups");
    set(cx, simple.clone());

    // Folders of an extension or a menu: one goes, others take the place of all.
    with(cx, &first, |app, w, cx| {
        app.folder_changes.decisions.extend([true, true, true]);
        app.change_folders(None, vec![web.clone()], w, cx);
    });
    let has = |list: &[&PathBuf]| {
        let list: Vec<_> = list.iter().map(|path| (*path).clone()).collect();
        let view = first.1.clone();
        move |cx: &App| folders(view.read(cx)) == list
    };
    settled(cx, "two folders", has(&[&api, &web])).await;
    ask(cx, &first, "remove", vec![web.clone()]);
    settled(cx, "one folder", has(&[&api])).await;
    command(cx, &first, ways::SET);
    choose(cx, &first, &web).await;
    settled(cx, "the other folder", has(&[&web])).await;

    // The list of recent folders forgets one, and nothing else.
    let recent = |cx: &App| cx.global::<recent::List>().0.clone();
    let entries = [&api, &web].map(|path| recent::Entry::Folder(path.clone()));
    for entry in &entries {
        with(cx, &first, |app, _, cx| {
            app.record_recent(entry.clone(), cx)
        });
    }
    settled(cx, "the recent folders", |cx| {
        entries.iter().all(|entry| recent(cx).contains(entry))
    })
    .await;
    ask(cx, &first, "forget", vec![api.clone()]);
    settled(cx, "one folder less", |cx| {
        !recent(cx).contains(&entries[0]) && recent(cx).contains(&entries[1])
    })
    .await;

    // Dialogs ask for a new window only if the setting is on.
    let file = docs.join("a.txt");
    command(cx, &first, "open");
    choose(cx, &first, &file).await;
    settled(cx, "the file in this window", |cx| {
        first.1.read(cx).active_path() == Some(&file)
    })
    .await;
    count(cx, 1, "the same window").await;
    let mut apart = simple.clone();
    apart["window.openFilesInNewWindow"] = json!("on");
    set(cx, apart);
    command(cx, &first, "open");
    choose(cx, &first, &file).await;
    let list = count(cx, 2, "a window for the file").await;
    let second = list.into_iter().find(|item| item.0 != first.0).unwrap();
    settled(cx, "its file", |cx| {
        second.1.read(cx).active_path() == Some(&file)
    })
    .await;

    // A second start finds the window with the folder, and otherwise the last
    // one. It ends without a window of its own.
    set(cx, simple);
    let target = web.join("b.txt");
    let mut place = target.clone().into_os_string();
    place.push(":2:3");
    second_start(cx, &["--goto".as_ref(), &place]).await;
    settled(cx, "the file at its place", |cx| {
        let app = first.1.read(cx);
        app.active_path() == Some(&target)
            && app.tabs[app.active].editor().is_some_and(|editor| {
                let at = editor.read(cx).cursor_position();
                (at.line, at.character) == (1, 2)
            })
    })
    .await;
    draw(cx, &first, "second-start-file");
    // Nobody has this folder. The window of the file above was used last.
    let sides = ["a.txt", "b.txt"].map(|name| docs.join(name));
    second_start(
        cx,
        &["--diff".as_ref(), sides[0].as_ref(), sides[1].as_ref()],
    )
    .await;
    settled(cx, "the comparison", |cx| {
        items(cx).iter().any(|item| {
            let tabs = &item.1.read(cx).tabs;
            tabs.iter().any(|tab| matches!(tab, Tab::Diff(..)))
        })
    })
    .await;
    count(cx, 2, "both windows").await;

    // The list of recent files asks the setting as well.
    set(cx, json!({"window.openFilesInNewWindow": "on"}));
    with(cx, &first, |app, w, cx| {
        app.open_recent(recent::Entry::File(target.clone()), Place::Usual, w, cx);
    });
    count(cx, 3, "a window for the recent file").await;
    with(cx, &first, |app, w, cx| {
        app.open_recent(recent::Entry::File(target.clone()), Place::Same, w, cx);
    });
    count(cx, 3, "no more windows").await;

    drop((second, first));
    expect(cx, &[(EXIT, "Exit")]);
    let last = cx.update(|cx| items(cx).pop().unwrap());
    command(cx, &last, QUIT);
    drop(last);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    println!(
        "Verified the button for a new tab, folders that take the place of others, a recent folder that is forgotten, and files from dialogs, the recent list and a second start in the right window."
    );
}
