//! Saves that fail and the messages about them, and files, folders and
//! workspaces that open in windows of their own.
use super::*;
use crate::workbench::projects::{commands as ways, untitled as unnamed};
use crate::workbench::saving::conflict;
use untitled::QUESTION;

/// The newest message, with its buttons and what its gear has.
pub(super) fn newest(app: &Workbench) -> Option<(String, Vec<String>, Vec<String>)> {
    let notice = app.notices.list.items().first()?;
    let labels = |list: &[notices::model::Button]| list.iter().map(|b| b.label.clone()).collect();
    Some((
        notice.text.raw.clone(),
        labels(&notice.buttons),
        labels(&notice.more),
    ))
}

pub(super) async fn told(cx: &mut AsyncApp, item: &Item, part: &str) {
    settled(cx, part, |cx| {
        newest(item.1.read(cx)).is_some_and(|(text, ..)| text.contains(part))
    })
    .await;
    draw(cx, item, "");
}

pub(super) async fn quiet(cx: &mut AsyncApp, item: &Item) {
    for _ in 0..80 {
        draw(cx, item, "");
        if item.1.read_with(cx, |app, _| newest(app).is_none()) {
            return;
        }
        let pause = Duration::from_millis(50);
        cx.background_executor().timer(pause).await;
    }
    panic!("{:?}", item.1.read_with(cx, |app, _| newest(app)));
}

/// Press a button of the newest message.
pub(super) fn press(cx: &mut AsyncApp, item: &Item, label: &str) {
    with(cx, item, |app, w, cx| {
        let notice = &app.notices.list.items()[0];
        let labels: Vec<_> = notice.buttons.iter().map(|b| b.label.as_str()).collect();
        let button = labels.iter().position(|name| *name == label);
        let button = button.unwrap_or_else(|| panic!("{labels:?} has no {label}"));
        app.press_notice(notice.id, button, w, cx);
    });
    draw(cx, item, "");
}

fn show(cx: &mut AsyncApp, item: &Item, path: &Path, text: &'static str) {
    with(cx, item, |app, w, cx| {
        assert!(app.open_file(path, None, w, cx));
    });
    write_text(cx, item, text);
    command(cx, item, "save");
}

async fn holds(cx: &mut AsyncApp, item: &Item, path: &Path, text: &str) {
    settled(cx, text, |cx| {
        let app = item.1.read(cx);
        let ix = app.index(path).unwrap();
        fs::read_to_string(path).is_ok_and(|disk| disk == text) && !app.tabs[ix].dirty()
    })
    .await;
}

fn set_readonly(path: &Path) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions).unwrap();
}

/// Nobody can make files in this folder, but the ones in it can change.
fn guard(folder: &Path, guarded: bool) {
    #[cfg(windows)]
    {
        let user = std::env::var("USERNAME").unwrap();
        let mut command = std::process::Command::new("icacls");
        command.arg(folder);
        if guarded {
            command.args(["/deny", &format!("{user}:(WD)")]);
        } else {
            command.args(["/remove:d", &user]);
        }
        let done = command.output().unwrap();
        assert!(done.status.success(), "{done:?}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = if guarded { 0o555 } else { 0o755 };
        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
    }
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let folder = base.join("project");
    for name in [".vscode", "guarded", "other"] {
        fs::create_dir_all(folder.join(name)).unwrap();
    }
    fs::create_dir(base.join("second")).unwrap();
    let settings = json!({"editor.tabSize": 3}).to_string();
    fs::write(folder.join(".vscode/settings.json"), settings).unwrap();
    let names = ["a.txt", "locked.txt", "guarded/hosts.txt", "odd.txt"];
    let [a, locked, hosts, odd] = names.map(|name| folder.join(name));
    for path in [&a, &locked, &hosts, &odd] {
        fs::write(path, "old\n").unwrap();
    }
    let launch = Launch {
        project: workspace::Project::open(vec![folder.clone()]).unwrap(),
        ..plain()
    };
    cx.update(|cx| start(launch, Default::default(), false, None, cx));
    let first = count(cx, 1, "the first window").await.remove(0);
    settled(cx, "the session", |cx| first.1.read(cx).session.is_some()).await;

    // Another program was faster. The message stays until it is settled.
    with(cx, &first, |app, w, cx| {
        assert!(app.open_file(&a, None, w, cx));
    });
    write_text(cx, &first, "mine\n");
    fs::write(&a, "theirs\n").unwrap();
    command(cx, &first, "save");
    told(cx, &first, "The content of the file is newer").await;
    let (_, buttons, more) = first.1.read_with(cx, |app, _| newest(app).unwrap());
    assert_eq!(buttons, ["Compare", "Overwrite"]);
    assert_eq!(more, ["Configure"]);
    draw(cx, &first, "files-conflict");
    press(cx, &first, "Overwrite");
    holds(cx, &first, &a, "mine\n").await;
    quiet(cx, &first).await;

    // The comparison explains itself until the user knows it.
    write_text(cx, &first, "mine too\n");
    fs::write(&a, "newer\n").unwrap();
    command(cx, &first, "save");
    told(cx, &first, "The content of the file is newer").await;
    press(cx, &first, "Compare");
    settled(cx, "the comparison", |cx| {
        first.1.read(cx).active_conflict().is_some()
    })
    .await;
    told(cx, &first, conflict::HELP).await;
    draw(cx, &first, "files-compare");
    with(cx, &first, |app, w, cx| {
        let id = app.notices.list.items()[0].id;
        let (label, action) = app.more_entries(id).remove(0);
        assert_eq!(label, "Don't Show Again");
        app.notice_action(&action, w, cx);
    });
    quiet(cx, &first).await;
    command(cx, &first, "save");
    quiet(cx, &first).await;
    command(cx, &first, conflict::DISCARD);
    holds(cx, &first, &a, "newer\n").await;
    // Reverting settles it as well, and takes along what was said before.
    write_text(cx, &first, "mine again\n");
    fs::write(&a, "last\n").unwrap();
    told(cx, &first, "a.txt changed on disk").await;
    command(cx, &first, "save");
    told(cx, &first, "The content of the file is newer").await;
    let messages = first
        .1
        .read_with(cx, |app, _| app.notices.list.items().len());
    assert_eq!(messages, 1);
    with(cx, &first, |app, w, cx| {
        app.revert_now(vec![app.active], w, cx)
    });
    holds(cx, &first, &a, "last\n").await;
    quiet(cx, &first).await;

    // A write-protected file.
    set_readonly(&locked);
    show(cx, &first, &locked, "unlocked\n");
    told(cx, &first, "File is read-only").await;
    draw(cx, &first, "files-locked");
    press(cx, &first, "Overwrite");
    holds(cx, &first, &locked, "unlocked\n").await;
    quiet(cx, &first).await;

    // A folder of the administrator. The check has no question of the system,
    // but it does start the program that writes the file.
    guard(&hosts.with_file_name(""), true);
    show(cx, &first, &hosts, "127.0.0.1 here\n");
    told(cx, &first, "Insufficient permissions").await;
    draw(cx, &first, "files-denied");
    let who = if cfg!(windows) { "Admin" } else { "Sudo" };
    press(cx, &first, &format!("Retry as {who}..."));
    holds(cx, &first, &hosts, "127.0.0.1 here\n").await;
    quiet(cx, &first).await;
    guard(&hosts.with_file_name(""), false);

    // Something is in the way of a file. Try again once it is gone.
    with(cx, &first, |app, w, cx| {
        assert!(app.open_file(&odd, None, w, cx));
    });
    write_text(cx, &first, "even\n");
    fs::remove_file(&odd).unwrap();
    fs::create_dir(&odd).unwrap();
    command(cx, &first, "save");
    told(cx, &first, "Failed to save 'odd.txt'").await;
    let (_, buttons, _) = first.1.read_with(cx, |app, _| newest(app).unwrap());
    assert_eq!(buttons, ["Retry", "Save As...", "Revert"]);
    fs::remove_dir(&odd).unwrap();
    press(cx, &first, "Retry");
    holds(cx, &first, &odd, "even\n").await;
    quiet(cx, &first).await;

    opens_elsewhere(cx, &first, &folder).await;
    duplicates(cx, &first, &base).await;
    command(cx, &first, QUIT);
    drop(first);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    expect(cx, &[]);
    println!(
        "Verified messages about conflicts, write-protected and guarded files and other failed saves, a file and a folder in new windows, the workspace file, and a duplicate that is saved or discarded."
    );
}

/// Answer the dialog in the window with a path.
pub(super) async fn choose(cx: &mut AsyncApp, item: &Item, path: &Path) {
    settled(cx, "the dialog", |cx| {
        matches!(item.1.read(cx).picker, Some(Picker::Path(_)))
    })
    .await;
    submit(cx, item, &path.to_string_lossy());
}

pub(super) fn submit(cx: &mut AsyncApp, item: &Item, text: &str) {
    with(cx, item, |app, w, cx| {
        let text = text.to_owned();
        app.query
            .update(cx, |query, cx| query.set_value(text, w, cx));
        if matches!(app.picker, Some(Picker::RemoveFolder)) {
            app.query_changed(w, cx);
        }
    });
    draw(cx, item, "");
    let enter = gpui::Keystroke::parse("enter").unwrap();
    item.0
        .update(cx, |_, w, cx| w.dispatch_keystroke(enter, cx))
        .unwrap();
}

fn other(cx: &mut AsyncApp, first: &Item) -> Item {
    let mut list = cx.update(|cx| items(cx));
    list.retain(|item| item.0 != first.0);
    list.pop().unwrap()
}

async fn opens_elsewhere(cx: &mut AsyncApp, first: &Item, folder: &Path) {
    with(cx, first, |app, _, cx| {
        app.write_preference(false, "files.simpleDialog.enable", json!(true), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    let file = folder.join("a.txt");
    command(cx, first, ways::FILE_NEW);
    choose(cx, first, &file).await;
    count(cx, 2, "the window for a file").await;
    let second = other(cx, first);
    settled(cx, "the file", |cx| texts(second.1.read(cx)) == ["last\n"]).await;
    second
        .1
        .read_with(cx, |app, _| assert!(app.workspace.project.is_empty()));
    draw(cx, &second, "files-new-window");
    command(cx, &second, CLOSE);
    drop(second);
    count(cx, 1, "the first window").await;

    let inside = folder.join("other");
    command(cx, first, ways::FOLDER_NEW);
    choose(cx, first, &inside).await;
    count(cx, 2, "the window for a folder").await;
    let second = other(cx, first);
    second
        .1
        .read_with(cx, |app, _| assert_eq!(app.workspace.root, inside));
    command(cx, &second, CLOSE);
    drop(second);
    count(cx, 1, "the first window again").await;
}

async fn duplicate(cx: &mut AsyncApp, first: &Item) -> Item {
    command(cx, first, ways::DUPLICATE);
    count(cx, 2, "the copy").await;
    let copy = other(cx, first);
    settled(cx, "its session", |cx| copy.1.read(cx).session.is_some()).await;
    copy
}

fn is_recent(cx: &App, project: &workspace::Project) -> bool {
    let entry = recent::Entry::project(project).unwrap();
    cx.global::<recent::List>().0.contains(&entry)
}

async fn duplicates(cx: &mut AsyncApp, first: &Item, base: &Path) {
    let home = cx.update(|cx| recent::profile(cx).unwrap());
    let count_files = || fs::read_dir(home.join("Workspaces")).map_or(0, |list| list.count());
    let copy = duplicate(cx, first).await;
    let (project, folders) = copy.1.read_with(cx, |app, cx| {
        assert_eq!(app.window_name(), "Untitled (Workspace)");
        assert_eq!(app.settings.at(None, "editor.tabSize", ""), 3);
        // Nobody can come back to it, so it is not in the list of the past.
        assert!(!is_recent(cx, &app.workspace.project));
        let project = app.workspace.project.clone();
        (project.clone(), project.folders)
    });
    assert!(unnamed::is_untitled(&project));
    assert_eq!(count_files(), 1);
    first.1.read_with(cx, |app, _| {
        assert_eq!(app.workspace.project.folders, folders)
    });
    command(cx, &copy, ways::CONFIG);
    copy.1.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), project.file.as_deref());
    });
    draw(cx, &copy, "files-duplicate");
    // One more folder, and out it goes again.
    let folders = |cx: &App| copy.1.read(cx).workspace.project.folders.len();
    with(cx, &copy, |app, w, cx| {
        app.folder_changes.decisions.extend([true, true]);
        app.change_folders(None, vec![base.join("second")], w, cx);
    });
    settled(cx, "two folders", |cx| folders(cx) == 2).await;
    command(cx, &copy, ways::REMOVE);
    draw(cx, &copy, "files-remove-folder");
    submit(cx, &copy, "second");
    settled(cx, "one folder", |cx| folders(cx) == 1).await;
    copy.1.read_with(cx, |app, _| {
        assert_eq!(app.workspace.project, project);
    });

    // Closing it asks, and the answer decides about its file.
    expect(cx, &[(QUESTION, "Cancel")]);
    command(cx, &copy, CLOSE);
    settled(cx, "the question", asked).await;
    count(cx, 2, "both windows").await;
    assert_eq!(count_files(), 1);
    expect(cx, &[(QUESTION, "Don't Save")]);
    command(cx, &copy, CLOSE);
    drop(copy);
    count(cx, 1, "the first window at last").await;
    assert_eq!(count_files(), 0);

    // With a name it stays, and so does unsaved text.
    let copy = duplicate(cx, first).await;
    with(cx, &copy, |app, w, cx| {
        let file = app.workspace.project.folders[0].path.join("a.txt");
        assert!(app.open_file(&file, None, w, cx));
    });
    write_text(cx, &copy, "in the copy\n");
    expect(cx, &[(QUESTION, "Save"), (KEEP, "Keep and Close")]);
    command(cx, &copy, CLOSE);
    let file = base.join("Copy.code-workspace");
    choose(cx, &copy, &file).await;
    drop(copy);
    count(cx, 1, "the first window with the copy closed").await;
    assert_eq!(count_files(), 0);
    let saved = workspace::Project::open(vec![file]).unwrap();
    assert!(cx.update(|cx| is_recent(cx, &saved)));
    with(cx, first, |app, w, cx| {
        app.open_project(Ok(saved), Place::New, w, cx)
    });
    count(cx, 2, "the copy with its name").await;
    let copy = other(cx, first);
    settled(cx, "its text", |cx| {
        texts(copy.1.read(cx)) == ["in the copy\n"]
    })
    .await;
    expect(cx, &[(KEEP, "Discard Changes")]);
    command(cx, &copy, CLOSE);
    drop(copy);
    count(cx, 1, "only the first window").await;
}
