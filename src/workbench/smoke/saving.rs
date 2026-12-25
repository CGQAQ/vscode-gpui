//! Save steps, conflicts, Auto Save conditions, read-only files and the
//! commands that save or compare files.
use super::*;
use gpui::AsyncApp;

const SETTINGS: &str = r#"
    "files.trimTrailingWhitespace": true,
    "files.insertFinalNewline": true,
    "files.trimFinalNewlines": true,
    "editor.formatOnSave": true,
    "editor.formatOnSaveMode": "modifications""#;

fn configure(root: &Path, more: &str) {
    let text = format!("{{{SETTINGS}{more}\n}}");
    fs::write(root.join(".vscode/settings.json"), text).unwrap();
}

fn set_readonly(path: &Path, readonly: bool) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(readonly);
    fs::set_permissions(path, permissions).unwrap();
}

pub(super) fn prepare(root: &Path, launch: &mut Launch) {
    launch.extensions =
        vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/saving-fixture")];
    fs::create_dir_all(root.join(".vscode")).unwrap();
    configure(root, "");
    fs::write(root.join("a.txt"), "a=1\nb=2\nc=3\n").unwrap();
    fs::write(root.join("b.txt"), "one\n").unwrap();
    fs::write(root.join("locked.txt"), "kept\n").unwrap();
    fs::create_dir(root.join("generated")).unwrap();
    fs::write(root.join("generated/code.txt"), "made\n").unwrap();
    fs::write(root.join("generated/notes.txt"), "mine\n").unwrap();
    for args in [
        &["init", "--template=", "-b", "main"][..],
        &["add", "--", "a.txt"],
        &["commit", "-m", "Start"],
    ] {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["-c", "core.hooksPath=", "-c", "commit.gpgSign=false"])
            .args(["-c", "core.autocrlf=false", "-c", "user.name=Smoke"])
            .args(["-c", "user.email=smoke@example.invalid"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
}

/// The answers to the questions, in the order in which they are asked.
pub(super) fn answer(n: usize, text: &str) -> usize {
    let (question, answer) = [("Revert 2 files to the versions on disk?", 1)][n];
    assert_eq!(text, question);
    answer
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let [a, b, locked] = ["a.txt", "b.txt", "locked.txt"].map(|name| root.join(name));
    let open = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(path, Some(Pos::default()), w, cx));
                let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                w.focus(&editor.focus_handle(cx), cx);
                editor
            })
            .unwrap()
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let edit = |cx: &mut AsyncApp, editor: &Entity<EditorState>, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                editor.update(cx, |state, cx| state.replace_all(text, w, cx))
            })
            .unwrap();
    };
    let active = |app: &Workbench| {
        let doc = app.tabs[app.model_index(app.active).unwrap()].doc();
        let doc = doc.unwrap();
        (doc.text.to_string(), doc.dirty())
    };
    macro_rules! saved {
        ($path:expr, $text:expr) => {{
            let (path, text) = ($path, $text);
            wait_until!(view, cx, |app: &Workbench, _: &App| {
                let doc = app.tabs.iter().filter_map(Tab::doc);
                // New files have the line endings of the platform.
                fs::read_to_string(path).is_ok_and(|disk| disk.replace("\r\n", "\n") == text)
                    && doc
                        .filter(|doc| doc.path.as_deref() == Some(path))
                        .all(|doc| !doc.dirty() && doc.text == text)
            });
        }};
    }
    macro_rules! prompts {
        ($count:expr) => {
            wait_until!(view, cx, |_: &Workbench, cx: &App| modal::prompt_count(cx)
                == $count);
        };
    }
    // Wait for the message about a save and press one of its buttons.
    macro_rules! press {
        ($text:expr, $label:expr) => {{
            wait_until!(view, cx, |app: &Workbench, _: &App| {
                let notice = app.notices.list.items().first();
                notice.is_some_and(|notice| notice.text.raw.starts_with($text))
            });
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    let notice = &app.notices.list.items()[0];
                    let button = notice.buttons.iter().position(|b| b.label == $label);
                    app.press_notice(notice.id, button.unwrap(), w, cx);
                })
                .unwrap();
        }};
    }
    let newer = "Failed to save 'a.txt': The content of the file is newer.";

    // Only the changed line is formatted. The caret does not move with the
    // whitespace that disappears after it.
    let editor = open(cx, &a);
    edit(cx, &editor, "broken\n");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app
        .problems
        .is_empty());
    edit(cx, &editor, "a=9  \nb=2\nc=3\n\n\n");
    editor.update(cx, |state, cx| {
        state.set_selections(vec![(3..3, false)], cx)
    });
    key(cx, "cmd-s");
    saved!(&a, "a = 9\nb=2\nc=3\n");
    // Save without Formatting leaves everything as it is.
    edit(cx, &editor, "a = 9\nb=5  ");
    if cfg!(windows) {
        key(cx, "cmd-k");
        key(cx, "cmd-shift-s");
    } else {
        key(cx, "cmd-k");
        key(cx, "s");
    }
    saved!(&a, "a = 9\nb=5  ");
    command(cx, "formatChanges");
    wait_until!(view, cx, |app: &Workbench, _: &App| active(app).0
        == "a = 9\nb = 5  ");
    key(cx, "cmd-s");
    saved!(&a, "a = 9\nb = 5\n");

    // Another program changes the file. Compare, wait, then overwrite.
    edit(cx, &editor, "mine\n");
    fs::write(&a, "early\n").unwrap();
    key(cx, "cmd-s");
    press!(newer, "Compare");
    wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
        app.front_tab(), Some(Tab::Diff(diff, _)) if diff.title.ends_with("Resolve save conflict")
    ));
    draw(cx, "saving-conflict");
    key(cx, "cmd-s");
    view.read_with(cx, |app, _| {
        let text = &app.notices.list.items()[0].text.raw;
        assert_eq!(text, saving::conflict::HELP);
    });
    // The version in the file wins, and the comparison closes.
    command(cx, saving::conflict::DISCARD);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let diffs = app.tabs.iter().filter(|tab| matches!(tab, Tab::Diff(..)));
        diffs.count() == 0 && active(app) == ("early\n".into(), false)
    });
    edit(cx, &editor, "mine\n");
    fs::write(&a, "theirs\n").unwrap();
    key(cx, "cmd-s");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let notice = app.notices.list.items().first();
        notice.is_some_and(|notice| notice.text.raw.starts_with(newer))
    });
    assert_eq!(fs::read_to_string(&a).unwrap(), "theirs\n");
    key(cx, "cmd-s");
    press!(newer, "Overwrite");
    saved!(&a, "mine\n");
    // This time the version of the editor wins.
    edit(cx, &editor, "mine too\n");
    fs::write(&a, "newer\n").unwrap();
    key(cx, "cmd-s");
    press!(newer, "Compare");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .active_conflict()
        .is_some());
    command(cx, saving::conflict::ACCEPT);
    saved!(&a, "mine too\n");
    view.read_with(cx, |app, _| assert_eq!(app.active_path(), Some(&*a)));
    // Local History has the version that was replaced.
    let versions = view.read_with(cx, |app, _| {
        app.history_texts(&a).unwrap_or_else(|err| panic!("{err}"))
    });
    assert!(
        versions.iter().any(|text| text == "theirs\n"),
        "{versions:?}"
    );
    configure(
        root,
        r#", "files.saveConflictResolution": "overwriteFileOnDisk""#,
    );
    wait_until!(view, cx, |app: &Workbench, _: &App| app.settings.at(
        Some(&a),
        "files.saveConflictResolution",
        "plaintext"
    ) == "overwriteFileOnDisk");
    edit(cx, &editor, "mine again\n");
    fs::write(&a, "theirs again\n").unwrap();
    key(cx, "cmd-s");
    saved!(&a, "mine again\n");

    // A file with changes follows a new setting without another key.
    edit(cx, &editor, "waited\n");
    configure(
        root,
        r#", "files.autoSave": "afterDelay", "files.autoSaveDelay": 100"#,
    );
    saved!(&a, "waited\n");

    // Auto Save waits for the last error to go.
    configure(
        root,
        r#", "files.autoSave": "afterDelay", "files.autoSaveDelay": 100, "files.autoSaveWhenNoErrors": true"#,
    );
    wait_until!(view, cx, |app: &Workbench, _: &App| app.settings.at(
        Some(&a),
        "files.autoSaveWhenNoErrors",
        "plaintext"
    ) == true);
    let editor = open(cx, &b);
    edit(cx, &editor, "one broken\n");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .problems
        .iter()
        .any(|problem| problem.path == b));
    for _ in 0..3 {
        edit(cx, &editor, "one broken\ntwo\n");
        cx.background_executor()
            .timer(Duration::from_millis(250))
            .await;
        assert_eq!(fs::read_to_string(&b).unwrap(), "one\n");
        edit(cx, &editor, "one broken\n");
    }
    edit(cx, &editor, "one fixed\n");
    saved!(&b, "one fixed\n");

    // Settings make generated files read-only.
    configure(
        root,
        r#", "files.readonlyInclude": {"generated/**": true},
    "files.readonlyExclude": {"generated/notes.txt": true}"#,
    );
    let code = root.join("generated/code.txt");
    open(cx, &root.join("generated/notes.txt"));
    open(cx, &code);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.active_readonly()
        == Some(ReadonlyReason::Settings));
    draw(cx, "saving-readonly");
    key(cx, "x");
    key(cx, "backspace");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .toast
        .as_ref()
        .is_some_and(
            |(_, text)| text.contains("Your settings make this file read-only")
        ));
    view.read_with(cx, |app, _| {
        assert_eq!(active(app), ("made\n".into(), false));
        let readonly = |name: &str| {
            let path = root.join("generated").join(name);
            let doc = app.tabs[app.index(&path).unwrap()].doc().unwrap();
            doc.readonly.is_some()
        };
        assert!(readonly("code.txt") && !readonly("notes.txt"));
    });
    // A rename that reaches this file changes nothing at all.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let changes = ["generated/notes.txt", "generated/code.txt"].map(|name| {
                let path = root.join(name);
                let doc = app.tabs[app.index(&path).unwrap()].doc().unwrap();
                host::Change {
                    version: Some(doc.version),
                    path,
                    tab_id: None,
                    original: None,
                    encoding: Default::default(),
                    text: "renamed\n".into(),
                    crlf: None,
                    tabstops: vec![],
                    selection: None,
                    spans: vec![],
                    format: None,
                }
            });
            assert!(!app.workspace_edit(changes.into(), w, cx));
            let text = &app.toast.as_ref().unwrap().1;
            assert_eq!(text, "Edits were not applied. code.txt is read-only");
            assert!(app.tabs.iter().filter_map(Tab::doc).all(|doc| !doc.dirty()));
        })
        .unwrap();
    command(cx, readonly::TOGGLE);
    draw(cx, "saving-writeable");
    key(cx, "x");
    key(cx, "cmd-s");
    saved!(&code, "xmade\n");
    command(cx, readonly::RESET);
    view.read_with(cx, |app, _| assert!(app.active_readonly().is_some()));

    // A write-protected file can be unlocked while saving, or be read-only
    // from the start.
    set_readonly(&locked, true);
    let editor = open(cx, &locked);
    edit(cx, &editor, "changed\n");
    key(cx, "cmd-s");
    press!(
        "Failed to save 'locked.txt': File is read-only.",
        "Overwrite"
    );
    saved!(&locked, "changed\n");
    assert!(!fs::metadata(&locked).unwrap().permissions().readonly());
    set_readonly(&locked, true);
    configure(root, r#", "files.readonlyFromPermissions": true"#);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.active_readonly()
        == Some(ReadonlyReason::Permissions));
    set_readonly(&locked, false);
    view.update(cx, |app, cx| app.refresh_file_permissions(cx));
    view.read_with(cx, |app, _| assert!(app.active_readonly().is_none()));

    // Compare with the clipboard and close without keeping the changes.
    edit(cx, &editor, "working\n");
    view.update(cx, |_, cx| {
        let copied = gpui::ClipboardItem::new_string("copied\r\n".into());
        clipboard::put(copied, cx);
    });
    key(cx, "cmd-k");
    key(cx, "c");
    wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
        app.front_tab(), Some(Tab::Diff(diff, _)) if diff.title.contains("Clipboard ↔ Working")
    ));
    draw(cx, "saving-clipboard");
    command(cx, "close");
    open(cx, &locked);
    command(cx, reload::REVERT_CLOSE);
    view.read_with(cx, |app, _| assert!(app.index(&locked).is_none()));
    assert_eq!(fs::read_to_string(&locked).unwrap(), "changed\n");

    // Save All Files leaves untitled documents alone. Save All asks for each.
    let names = ["first.txt", "second.txt"].map(|name| root.join(name));
    for text in ["1", "2"] {
        command(cx, "new");
        let editor = view.read_with(cx, |app, _| {
            app.tabs[app.active].doc().unwrap().editor.clone()
        });
        edit(cx, &editor, text);
    }
    let editor = open(cx, &b);
    edit(cx, &editor, "all\n");
    command(cx, saving::commands::FILES);
    saved!(&b, "all\n");
    let untitled = |app: &Workbench| {
        let docs = app.tabs.iter().filter_map(Tab::doc);
        docs.filter(|doc| doc.path.is_none() && doc.dirty()).count()
    };
    view.update(cx, |app, _| {
        assert_eq!(untitled(app), 2);
        app.saves
            .destinations
            .extend(names.iter().cloned().map(Some));
    });
    edit(cx, &editor, "group\n");
    command(cx, "saveAll");
    saved!(&b, "group\n");
    saved!(&names[0], "1\n");
    saved!(&names[1], "2\n");
    view.read_with(cx, |app, _| assert_eq!(untitled(app), 0));
    edit(cx, &editor, "last  ");
    command(cx, saving::commands::GROUP);
    saved!(&b, "last\n");

    // Open Editors saves and reverts the chosen files, and leaves the others.
    command(cx, open_editors::FOCUS);
    let files = [&a, &b, &locked];
    let editors = files.map(|path| open(cx, path));
    for (editor, text) in editors.iter().zip(["x\n", "y\n", "z\n"]) {
        edit(cx, editor, text);
    }
    command(cx, open_editors::FOCUS);
    draw(cx, "");
    let choose = |cx: &mut AsyncApp, paths: [&Path; 2]| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_editors.chosen.clear();
                app.open_editors.selected = None;
                for path in paths {
                    let ix = app.index(path).unwrap();
                    let group = app.groups.group_of(ix).unwrap();
                    let row = app.row_key(open_editors::Row::Editor { group, ix });
                    app.choose_editor_row(&row, false, w, cx);
                }
            })
            .unwrap();
    };
    choose(cx, [&a, &b]);
    draw(cx, "saving-chosen");
    key(cx, "cmd-s");
    saved!(&a, "x\n");
    saved!(&b, "y\n");
    view.read_with(cx, |app, _| {
        assert!(app.tabs[app.index(&locked).unwrap()].dirty());
    });
    edit(cx, &editors[1], "lost\n");
    choose(cx, [&b, &locked]);
    command(cx, "revert");
    prompts!(1);
    saved!(&b, "y\n");
    saved!(&locked, "changed\n");

    // The marks of source control can be hidden.
    for (settings, picture) in [
        (
            r#", "explorer.decorations.badges": false"#,
            "saving-no-badges",
        ),
        (
            r#", "explorer.decorations.colors": false"#,
            "saving-no-colors",
        ),
    ] {
        configure(root, settings);
        let key = settings.split('"').nth(1).unwrap().to_owned();
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .settings
            .get(&key, "")
            == false);
        draw(cx, picture);
    }
    println!(
        "Verified save steps, modified lines, conflicts, write-protected and read-only files, Auto Save conditions, chosen editors, and the save and compare commands."
    );
}
