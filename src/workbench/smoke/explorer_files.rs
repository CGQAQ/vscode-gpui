//! Explorer rows, names, deletion, files of other programs and the commands
//! of its menu, with a real extension watching. Nothing goes to the system
//! Trash, and no window of another program opens.
use super::*;
use gpui::{AsyncApp, ClipboardEntry, ClipboardItem, ExternalPaths, Modifiers};

pub(super) fn launch(root: &Path) -> Launch {
    fs::remove_dir_all(root.join("src")).unwrap();
    fs::remove_file(root.join("Cargo.toml")).unwrap();
    fs::create_dir_all(root.join("java/com/acme")).unwrap();
    for (name, text) in [
        ("java/com/acme/App.java", "class App {}\n"),
        ("java/com/acme/Util.java", "class Util {}\n"),
        ("app.ts", "ts"),
        ("app.js", "js"),
        ("app.js.map", "{}"),
        ("zeta.txt", "zeta"),
    ] {
        fs::write(root.join(name), text).unwrap();
    }
    fs::create_dir(root.join(".vscode")).unwrap();
    fs::write(
        root.join(".vscode/settings.json"),
        r#"{"explorer.fileNesting.enabled":true,"explorer.fileNesting.expand":false}"#,
    )
    .unwrap();
    let other = root.with_file_name("Other program");
    fs::create_dir_all(other.join("pictures")).unwrap();
    fs::write(other.join("outside.txt"), "outside").unwrap();
    fs::write(other.join("pictures/one.txt"), "1").unwrap();
    let extension = root.with_file_name("files-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"files","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"]
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { commands, workspace, window, Uri } = require('vscode');
exports.activate = context => {
  const report = text => window.showInformationMessage(text);
  const names = files => files.map(uri => uri.path.split('/').pop()).join(',');
  context.subscriptions.push(
    workspace.onDidCreateFiles(e => report('created ' + names(e.files))),
    workspace.onDidDeleteFiles(e => report('deleted ' + names(e.files))),
    workspace.onDidRenameFiles(e => report('renamed ' + names(e.files.map(file => file.newUri)))),
    commands.registerCommand('files.paths', async () => {
      const file = Uri.joinPath(workspace.workspaceFolders[0].uri, 'java', 'com', 'acme', 'Util.java');
      await commands.executeCommand('copyRelativeFilePath', file);
      await commands.executeCommand('revealFileInOS', file);
      report('paths done');
    }),
  );
  report('files ready');
};
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

fn rows(app: &Workbench) -> Vec<String> {
    app.workspace
        .rows()
        .iter()
        .map(|row| {
            let parts: Vec<_> = row.parts().map(|part| name(part)).collect();
            parts.join("/")
        })
        .collect()
}

fn cursor(app: &Workbench) -> Option<String> {
    app.explorer.selection.cursor.as_deref().map(name)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    cx.update(answers::install);
    let said = |text: &'static str| {
        move |app: &Workbench, _: &App| app.output.iter().any(|line| line == text)
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let select = |cx: &mut AsyncApp, path: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                w.focus(&app.explorer.focus, cx);
                app.show_in_tree(&root.join(path), true);
                cx.notify();
            })
            .unwrap();
        draw(cx, "");
    };
    let copied = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| app.clipboard_text(cx).unwrap_or_default())
    };
    wait_until!(view, cx, said("files ready"));
    key(cx, "cmd-shift-e");
    draw(cx, "");

    // Folders that hold only one other join when they open. Nests are closed.
    select(cx, "java");
    key(cx, "right");
    view.read_with(cx, |app, _| {
        let expected = [
            ".vscode",
            "java/com/acme",
            "App.java",
            "Util.java",
            "app.ts",
            "notes.txt",
            "zeta.txt",
        ];
        assert_eq!(rows(app), expected);
    });
    select(cx, "java/com/acme");
    key(cx, "left");
    view.read_with(cx, |app, _| assert_eq!(cursor(app).unwrap(), "com"));
    command(cx, "firstCompressedFolder");
    view.read_with(cx, |app, _| assert_eq!(cursor(app).unwrap(), "java"));
    command(cx, "nextCompressedFolder");
    command(cx, file_commands::COPY_RELATIVE);
    let native = |path: &str| path.replace('/', std::path::MAIN_SEPARATOR_STR);
    assert_eq!(copied(cx), native("java/com"));
    draw(cx, "explorer-files-rows");

    // A new file with a folder on the way splits the joined row.
    command(cx, "explorer.file");
    for ch in ["p", "k", "g", "/", "a", ".", "t", "x", "t", "enter"] {
        key(cx, ch);
    }
    wait_until!(view, cx, said("created a.txt"));
    assert!(root.join("java/com/pkg/a.txt").is_file());
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(&*root.join("java/com/pkg/a.txt")));
        let rows = rows(app);
        let expected = ["java/com", "acme", "App.java", "Util.java", "pkg", "a.txt"];
        assert_eq!(rows[1..7], expected);
    });

    // Letters go to a row, and more letters narrow it down.
    key(cx, "cmd-shift-e");
    key(cx, "z");
    view.read_with(cx, |app, _| assert_eq!(cursor(app).unwrap(), "zeta.txt"));
    cx.background_executor()
        .timer(Duration::from_millis(900))
        .await;
    for (letter, row) in [
        ("a", "acme"),
        ("p", "App.java"),
        ("p", "App.java"),
        (".", "App.java"),
        ("t", "app.ts"),
    ] {
        key(cx, letter);
        view.read_with(cx, |app, _| assert_eq!(cursor(app).unwrap(), row));
    }

    // Another program adds and removes a file.
    let late = root.join("late.txt");
    fs::write(&late, "late").unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        rows(app).contains(&"late.txt".to_owned())
    });
    fs::remove_file(&late).unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        !rows(app).contains(&"late.txt".to_owned())
    });

    // A taken name is refused. A good one counts even without Enter.
    select(cx, "zeta.txt");
    key(cx, "f2");
    let marked = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            app.explorer.input.read(cx).selected_range().clone()
        })
    };
    assert_eq!(marked(cx), 0..4);
    key(cx, "f2");
    assert_eq!(marked(cx), 0..8);
    key(cx, "f2");
    assert_eq!(marked(cx), 5..8);
    key(cx, "f2");
    for ch in ["n", "o", "t", "e", "s"] {
        key(cx, ch);
    }
    draw(cx, "explorer-files-name");
    key(cx, "enter");
    assert!(root.join("zeta.txt").is_file());
    view.read_with(cx, |app, _| assert!(app.explorer.edit.is_some()));
    for ch in ["cmd-a", "o", "m", "e", "g", "a"] {
        key(cx, ch);
    }
    // Into the text of the editor.
    click(cx, 700., 300., 1, Modifiers::none());
    // This window is never in front, so it reports no blur on its own.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let focus = app.explorer.input.focus_handle(cx);
            assert!(!focus.is_focused(w));
            app.leave_entry(w, cx);
        })
        .unwrap();
    wait_until!(view, cx, said("renamed omega"));
    assert!(root.join("omega").is_file());
    view.downgrade()
        .update_in(cx, |app, w, _| {
            assert!(!app.explorer.focus.is_focused(w));
        })
        .unwrap();

    // Permanent deletion asks first. A closed nest goes as a whole.
    let ask = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button))
    };
    let asked = |_: &Workbench, cx: &App| answers::done(cx);
    let erase = if cfg!(target_os = "macos") {
        "cmd-alt-backspace"
    } else {
        "shift-delete"
    };
    select(cx, "app.ts");
    ask(cx, "Permanently delete 3 items?", "Cancel");
    key(cx, erase);
    wait_until!(view, cx, asked);
    assert!(root.join("app.js.map").is_file());
    select(cx, "omega");
    ask(cx, "Permanently delete “omega”?", "Delete Permanently");
    key(cx, erase);
    wait_until!(view, cx, said("deleted omega"));
    assert!(!root.join("omega").exists());

    // Unsaved text goes only after a question of its own.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&root.join("notes.txt"), None, w, cx));
        })
        .unwrap();
    key(cx, "x");
    view.read_with(cx, |app, _| assert!(app.tabs[app.active].dirty()));
    select(cx, "notes.txt");
    let question = "“notes.txt” has unsaved changes. Delete it anyway?";
    ask(cx, question, "Delete Permanently");
    key(cx, erase);
    wait_until!(view, cx, said("deleted notes.txt"));
    view.read_with(cx, |app, _| {
        assert!(app.index(&root.join("notes.txt")).is_none());
    });

    // A copy in the same folder gets its own name and opens.
    select(cx, "java/com/acme/App.java");
    key(cx, "cmd-c");
    key(cx, "cmd-v");
    wait_until!(view, cx, said("created App copy.java"));
    view.downgrade()
        .update_in(cx, |app, w, _| {
            let copy = root.join("java/com/acme/App copy.java");
            assert_eq!(app.active_path(), Some(copy.as_path()));
            assert!(app.explorer.focus.is_focused(w));
        })
        .unwrap();

    // Files of another program are newer on the clipboard than that copy.
    let other = root.with_file_name("Other program");
    let outside = other.join("outside.txt");
    view.update(cx, |_, cx| {
        let paths = ExternalPaths([outside.clone()].into_iter().collect());
        let item = ClipboardItem {
            entries: vec![ClipboardEntry::ExternalPaths(paths)],
        };
        clipboard::put(item, cx);
    });
    select(cx, ".vscode");
    let question = "Paste a copy of “outside.txt”?";
    ask(cx, question, "Paste and Don’t Ask Again");
    key(cx, "cmd-v");
    wait_until!(view, cx, said("created outside.txt"));
    let pasted = root.join(".vscode/outside.txt");
    assert_eq!(fs::read_to_string(&pasted).unwrap(), "outside");
    assert!(outside.is_file());
    view.read_with(cx, |app, _| {
        let setting = app.settings.user.get("explorer.confirmPasteNative");
        assert_eq!(setting, Some(&json!(false)));
    });

    // Dropped folders are copied or join the workspace. A file that exists
    // is replaced only after a review.
    let drop = |cx: &mut AsyncApp, path: PathBuf, folder: &str| {
        let folder = root.join(folder);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.drop_outside(&[path], &folder, w, cx))
            .unwrap();
    };
    let question = "Copy the folder here, or add it to the workspace?";
    ask(cx, question, "Copy Folder");
    drop(cx, other.join("pictures"), "");
    wait_until!(view, cx, said("created pictures"));
    assert!(root.join("pictures/one.txt").is_file());
    fs::write(&outside, "newer").unwrap();
    drop(cx, outside.clone(), ".vscode");
    draw(cx, "explorer-files-replace");
    view.read_with(cx, |app, _| {
        let titles = || app.choices.iter().map(|choice| choice.title.as_str());
        assert!(titles().any(|title| title == "Replace · outside.txt"));
    });
    key(cx, "escape");
    assert_eq!(fs::read_to_string(&pasted).unwrap(), "outside");

    // Commands of the menu, by hand and by an extension.
    select(cx, "java/com/acme/App.java");
    command(cx, file_commands::SELECT);
    key(
        cx,
        if cfg!(windows) {
            "shift-alt-r"
        } else {
            "cmd-alt-r"
        },
    );
    command(cx, file_commands::TERMINAL);
    view.update(cx, |app, _| {
        let file = root.join("java/com/acme/App.java");
        let folder = file.parent().unwrap().to_owned();
        assert_eq!(std::mem::take(&mut app.explorer.shown), [file, folder]);
    });
    select(cx, "java/com/acme/Util.java");
    command(cx, file_commands::COMPARE);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        matches!(app.tabs.get(app.active), Some(Tab::Diff(editor, _))
            if editor.title == "App.java ↔ Util.java")
    });
    // For a comparison, the active file is the changed one.
    key(cx, "cmd-k");
    key(cx, "p");
    let util = root.join("java/com/acme/Util.java");
    let text = copied(cx);
    assert!(text.ends_with(&native("hello-world/java/com/acme/Util.java")));
    assert!(!cfg!(windows) || text.starts_with(|c: char| c.is_ascii_uppercase()));
    command(cx, "explorer.collapse");
    view.read_with(cx, |app, _| {
        assert!(app.workspace.position(&util).is_none());
    });
    command(cx, file_commands::SHOW_ACTIVE);
    draw(cx, "");
    view.downgrade()
        .update_in(cx, |app, w, _| {
            assert_eq!(cursor(app).unwrap(), "Util.java");
            assert!(app.workspace.position(&util).is_some());
            assert!(app.explorer.focus.is_focused(w));
        })
        .unwrap();
    view.read_with(cx, |app, _| app.execute("files.paths"));
    wait_until!(view, cx, said("paths done"));
    assert_eq!(copied(cx), native("java/com/acme/Util.java"));
    view.update(cx, |app, _| {
        assert_eq!(
            std::mem::take(&mut app.explorer.shown),
            std::slice::from_ref(&util)
        );
    });

    // A terminal starts in the folder.
    select(cx, "java/com/acme");
    command(cx, file_commands::SHELL);
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        app.active_terminal()
            .is_some_and(|terminal| terminal.read(cx).contents().contains("acme"))
    });

    // Find in Folder limits the search and waits for text.
    select(cx, "java/com/acme");
    key(cx, "shift-alt-f");
    draw(cx, "explorer-files-search");
    view.read_with(cx, |app, cx| {
        assert!(app.side_visible(Sidebar::Search) && app.search.filters);
        let include = app.search.include.read(cx).value();
        assert_eq!(include.as_ref(), "./java/com/acme");
    });
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified Explorer rows, typed names, outside changes, permanent deletion, files of other programs, paths, comparisons, terminals and folder search."
    );
}
