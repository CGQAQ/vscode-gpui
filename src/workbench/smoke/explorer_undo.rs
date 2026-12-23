//! Undo and redo for files, and the search field above them, with a real
//! extension watching. Deletions skip the system Trash here.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    fs::remove_dir_all(root.join("src")).unwrap();
    fs::remove_file(root.join("Cargo.toml")).unwrap();
    for (path, text) in [
        ("alpha.txt", "alpha"),
        ("beta/one.txt", "1"),
        ("beta/two.txt", "2"),
        ("delta/readme.txt", "delta"),
        ("gamma/deep/report.md", "report"),
        ("gamma/deep/other.md", "other"),
        (
            ".vscode/settings.json",
            r#"{"files.enableTrash":false,"explorer.confirmDragAndDrop":false}"#,
        ),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fs::File::create(root.join("large.bin"))
        .unwrap()
        .set_len((5 << 20) + 1)
        .unwrap();
    let extension = root.with_file_name("undo-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"undo","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"]
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { commands, workspace, window } = require('vscode');
exports.activate = context => {
  const report = text => window.showInformationMessage(text);
  const names = files => files.map(uri => uri.path.split('/').slice(-2).join('/')).sort().join(',');
  context.subscriptions.push(
    workspace.onDidCreateFiles(e => report('created ' + names(e.files))),
    workspace.onDidDeleteFiles(e => report('deleted ' + names(e.files))),
    workspace.onDidRenameFiles(e => report('moved ' + names(e.files.map(file => file.newUri)))),
    commands.registerCommand('fixture.undo', () => commands.executeCommand('undo')),
  );
  report('undo ready');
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
    let line = |row: &workspace::tree::Entry| {
        let parts: Vec<_> = row.parts().map(|part| name(part)).collect();
        format!("{}{}", " ".repeat(row.depth), parts.join("/"))
    };
    app.workspace.rows().iter().map(line).collect()
}

fn cursor(app: &Workbench) -> Option<String> {
    app.explorer.selection.cursor.as_deref().map(name)
}

/// The names in the folder, as they are spelled on disk.
fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    cx.update(answers::install);
    let said = |text: &'static str, times: usize| {
        move |app: &Workbench, _: &App| {
            app.output.iter().filter(|line| *line == text).count() == times
        }
    };
    let update =
        |cx: &mut AsyncApp,
         run: &mut dyn FnMut(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| run(app, w, cx))
                .unwrap();
            draw(cx, "");
        };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &mut |app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let select = |cx: &mut AsyncApp, path: &str| {
        update(cx, &mut |app, w, cx| {
            w.focus(&app.explorer.focus, cx);
            app.show_in_tree(&root.join(path), true);
        });
    };
    let steps = |undo: &'static [&'static str], redo: &'static [&'static str]| {
        move |app: &Workbench, _: &App| {
            !app.explorer.busy() && app.explorer.steps() == [undo.to_vec(), redo.to_vec()]
        }
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        update(cx, &mut |app, _, cx| {
            app.write_preference(false, name, value.clone(), cx)
                .unwrap();
        });
    };
    let ask = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let asked = |cx: &mut AsyncApp| assert!(cx.update(|cx| answers::done(cx)));
    wait_until!(view, cx, said("undo ready", 1));

    // A new file asks before it goes, and comes back with its text.
    command(cx, "explorer.file");
    for ch in ["n", "e", "w", ".", "t", "x", "t", "enter"] {
        key(cx, ch);
    }
    let created = format!("created {}/new.txt", name(root));
    let new = root.join("new.txt");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.active_path()
        == Some(&*new));
    fs::write(&new, "typed").unwrap();
    key(cx, "cmd-shift-e");
    wait_until!(view, cx, steps(&["Create new.txt"], &[]));
    ask(cx, "Would you like to undo “Create new.txt”?", "No");
    key(cx, "cmd-z");
    draw(cx, "");
    wait_until!(view, cx, steps(&["Create new.txt"], &[]));
    ask(cx, "Would you like to undo “Create new.txt”?", "Yes");
    key(cx, "cmd-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| !new.exists()
        && app.index(&new).is_none());
    asked(cx);
    wait_until!(view, cx, steps(&[], &["Create new.txt"]));
    key(cx, "cmd-shift-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.explorer.busy()
        && new.exists());
    assert_eq!(fs::read_to_string(&new).unwrap(), "typed");
    // Extensions hear of it as if it was new.
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let lines = app.output.iter().filter(|line| **line == created);
        lines.count() == 2
    });
    view.read_with(cx, |app, _| assert_eq!(cursor(app).unwrap(), "new.txt"));
    wait_until!(view, cx, steps(&["Create new.txt"], &[]));

    // A name that changes only its case.
    let idle = |app: &Workbench, _: &App| !app.explorer.busy();
    let rename = |cx: &mut AsyncApp, from: &str, to: &str| {
        update(cx, &mut |app, w, cx| {
            app.exercise_rename(root.join(from), to, w, cx)
        });
    };
    rename(cx, "alpha.txt", "ALPHA.txt");
    wait_until!(view, cx, idle);
    assert!(files(root).contains(&"ALPHA.txt".to_owned()));
    select(cx, "ALPHA.txt");
    key(cx, "cmd-z");
    wait_until!(view, cx, idle);
    assert!(files(root).contains(&"alpha.txt".to_owned()));
    wait_until!(
        view,
        cx,
        steps(&["Create new.txt"], &["Rename alpha.txt to ALPHA.txt"])
    );

    // Files from two folders go back to both. An open one keeps its editor.
    let one = root.join("beta/one.txt");
    update(cx, &mut |app, w, cx| {
        assert!(app.open_file(&one, None, w, cx));
        let paths = ["beta/one.txt", "beta/two.txt", "delta/readme.txt"];
        let paths = paths.map(|path| root.join(path));
        app.drop_into(&paths, &root.join("gamma"), w, cx);
    });
    wait_until!(
        view,
        cx,
        said("moved gamma/one.txt,gamma/readme.txt,gamma/two.txt", 1)
    );
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(&*root.join("gamma/one.txt")));
    });
    select(cx, "gamma/one.txt");
    // An extension runs the command for the tree with the keyboard.
    view.read_with(cx, |app, _| app.execute("fixture.undo"));
    wait_until!(
        view,
        cx,
        said("moved beta/one.txt,beta/two.txt,delta/readme.txt", 1)
    );
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(&*one));
        assert_eq!(app.explorer.selection.visible(&app.workspace).len(), 3);
    });
    assert_eq!(files(&root.join("gamma")), ["deep"]);

    // The setting decides about copies.
    select(cx, "alpha.txt");
    key(cx, "cmd-c");
    key(cx, "cmd-v");
    let copy = root.join("alpha copy.txt");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.explorer.busy()
        && copy.exists());
    select(cx, "alpha copy.txt");
    ask(cx, "Would you like to undo “Copy alpha copy.txt”?", "Yes");
    key(cx, "cmd-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.explorer.busy()
        && !copy.exists());
    asked(cx);
    key(cx, "cmd-y");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.explorer.busy()
        && copy.exists());
    set(cx, "explorer.confirmUndo", json!("light"));
    key(cx, "cmd-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.explorer.busy()
        && !copy.exists());

    // A deleted folder returns with everything in it.
    let gamma = root.join("gamma");
    select(cx, "gamma");
    ask(cx, "Permanently delete “gamma”?", "Delete Permanently");
    key(cx, "shift-delete");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.explorer.busy()
        && !gamma.exists());
    asked(cx);
    key(cx, "cmd-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.explorer.busy()
        && gamma.exists());
    assert_eq!(files(&gamma.join("deep")), ["other.md", "report.md"]);
    let report = fs::read_to_string(gamma.join("deep/report.md")).unwrap();
    assert_eq!(report, "report");
    wait_until!(view, cx, steps(&["Create new.txt"], &["Delete gamma"]));
    key(cx, "cmd-y");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.explorer.busy()
        && !gamma.exists());
    // Another program took the name.
    fs::write(&gamma, "").unwrap();
    key(cx, "cmd-z");
    let refused = |text: &'static str| {
        move |app: &Workbench, _: &App| app.output.iter().any(|line| line.contains(text))
    };
    wait_until!(
        view,
        cx,
        refused("Could not undo “Delete gamma”. “gamma” already exists.")
    );
    // The contents are safe until there is room for them.
    wait_until!(view, cx, steps(&["Create new.txt", "Delete gamma"], &[]));
    fs::remove_file(&gamma).unwrap();
    key(cx, "cmd-z");
    wait_until!(view, cx, steps(&["Create new.txt"], &["Delete gamma"]));
    assert_eq!(files(&gamma.join("deep")), ["other.md", "report.md"]);
    key(cx, "cmd-y");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.explorer.busy()
        && !gamma.exists());

    // Large files are gone for good, and that is said.
    select(cx, "large.bin");
    ask(cx, "Permanently delete “large.bin”?", "Delete Permanently");
    key(cx, "shift-delete");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.explorer.busy()
        && !root.join("large.bin").exists());
    key(cx, "cmd-z");
    wait_until!(
        view,
        cx,
        refused("“large.bin” was not kept. It was too large.")
    );

    // Without the setting nothing happens.
    set(cx, "explorer.enableUndo", json!(false));
    key(cx, "cmd-z");
    draw(cx, "");
    assert!(new.exists());
    set(cx, "explorer.enableUndo", json!(true));

    // Find marks the files. A closed folder counts what is in it.
    command(cx, "explorer.collapse");
    select(cx, "new.txt");
    let everything = [
        ".vscode",
        "beta",
        "delta",
        "alpha.txt",
        "new.txt",
        "notes.txt",
    ];
    view.read_with(cx, |app, _| assert_eq!(rows(app), everything));
    key(cx, "f3");
    for ch in ["o", "n", "e"] {
        key(cx, ch);
    }
    let found = |query: &'static str| {
        move |app: &Workbench, _: &App| {
            let find = &app.explorer.find;
            find.found.is_some() && !find.searching() && find.query == query
        }
    };
    wait_until!(view, cx, found("one"));
    view.read_with(cx, |app, _| {
        assert_eq!(rows(app), everything);
        assert_eq!(app.found_inside(&root.join("beta")), 1);
        assert_eq!(cursor(app).unwrap(), "beta");
        assert_eq!(app.found_letters(&one), [0, 1, 2]);
    });
    draw(cx, "explorer-undo-find");
    key(cx, "enter");
    for (pressed, row) in [("right", "beta"), ("right", "one.txt"), ("up", "beta")] {
        key(cx, pressed);
        view.read_with(cx, |app, _| assert_eq!(cursor(app).unwrap(), row));
    }

    // Filter shows only matches, in folders that open and close on their own.
    command(cx, tree_find::MODE);
    view.read_with(cx, |app, _| assert_eq!(rows(app), ["beta", " one.txt"]));
    draw(cx, "explorer-undo-filter");
    key(cx, "f3");
    for ch in ["t", "x", "t"] {
        key(cx, ch);
    }
    wait_until!(view, cx, found("txt"));
    let texts = [
        "beta",
        " one.txt",
        " two.txt",
        "delta",
        " readme.txt",
        "alpha.txt",
        "new.txt",
        "notes.txt",
    ];
    view.read_with(cx, |app, _| {
        assert_eq!(rows(app), texts);
        assert_eq!(cursor(app).unwrap(), "one.txt");
    });
    // The arrows pass over folders that hold matches in sight.
    key(cx, "down");
    for (pressed, row) in [
        ("down", "two.txt"),
        ("down", "readme.txt"),
        ("end", "notes.txt"),
        ("home", "one.txt"),
    ] {
        key(cx, pressed);
        view.read_with(cx, |app, _| assert_eq!(cursor(app).unwrap(), row));
    }
    // A deleted match goes, and undo brings it back into the list.
    select(cx, "beta/two.txt");
    ask(cx, "Permanently delete “two.txt”?", "Delete Permanently");
    key(cx, "shift-delete");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        !app.explorer.busy() && !rows(app).contains(&" two.txt".to_owned())
    });
    key(cx, "cmd-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.workspace.filtered() && rows(app) == texts
    });
    // Letters that are spread out count only in a fuzzy search.
    key(cx, "f3");
    for ch in ["r", "m", "e"] {
        key(cx, ch);
    }
    wait_until!(view, cx, found("rme"));
    view.read_with(cx, |app, _| assert_eq!(rows(app), ["delta", " readme.txt"]));
    command(cx, tree_find::MATCH);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        !app.explorer.find.searching() && app.workspace.rows().is_empty()
    });
    draw(cx, "explorer-undo-nothing");
    // Escape shows everything again. The cursor stays in sight.
    key(cx, "escape");
    view.read_with(cx, |app, _| {
        let rows = rows(app);
        assert!(!app.explorer.find.open && !app.workspace.filtered());
        assert_eq!(
            rows[..5],
            [".vscode", "beta", " one.txt", " two.txt", "delta"]
        );
        assert!(rows.contains(&" readme.txt".to_owned()));
        assert_eq!(cursor(app).unwrap(), "readme.txt");
    });

    // Letters can wait for a command.
    set(cx, "workbench.list.typeNavigationMode", json!("trigger"));
    key(cx, "n");
    view.read_with(cx, |app, _| assert_eq!(cursor(app).unwrap(), "readme.txt"));
    command(cx, tree_find::TYPE);
    key(cx, "n");
    view.read_with(cx, |app, _| assert_eq!(cursor(app).unwrap(), "new.txt"));
    // A new file needs its place among all files.
    key(cx, "f3");
    for ch in ["1", "2"] {
        key(cx, ch);
    }
    wait_until!(view, cx, found("12"));
    view.read_with(cx, |app, _| assert!(app.workspace.filtered()));
    command(cx, "explorer.file");
    view.read_with(cx, |app, _| {
        assert!(app.explorer.edit.is_some() && !app.explorer.find.open);
        assert!(rows(app).contains(&"notes.txt".to_owned()));
    });
    key(cx, "escape");
    asked(cx);
    println!(
        "Verified undo and redo of new, renamed, moved, copied and deleted files, large files, and finding files by name with marks, filters and keys."
    );
}
