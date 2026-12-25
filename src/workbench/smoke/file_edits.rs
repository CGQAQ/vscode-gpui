//! Files that a real extension changes, moves and deletes: in its own file
//! system, outside of the workspace, and whole folders in it.
use super::*;
use gpui::AsyncApp;
use workspace::operations;

pub(super) fn launch(root: &Path) -> Launch {
    fs::remove_dir_all(root.join("src")).unwrap();
    let outside = root.with_file_name("outside");
    for path in [
        "folder/one.txt",
        "folder/two.txt",
        "other/three.txt",
        "four.txt",
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, name(&path)).unwrap();
    }
    fs::create_dir(&outside).unwrap();
    operations::KEEP.set(root.with_file_name("trash")).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/files-fixture");
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![fixture],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    cx.update(answers::install);
    let outside = root.with_file_name("outside");
    let update =
        |cx: &mut AsyncApp,
         run: &mut dyn FnMut(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| run(app, w, cx))
                .unwrap();
            draw(cx, "");
        };
    // Runs the body of a function in the extension. `edit` is a new edit,
    // `file` makes the address of a file on the disk.
    let run = |cx: &mut AsyncApp, body: &str| {
        let body = format!(
            "const edit = new v.WorkspaceEdit(), {{ file }} = v.Uri, mem = path => v.Uri.parse('mem:/' + path);
             const [root, outside] = args, start = new v.Position(0, 0);
             const apply = () => v.workspace.applyEdit(edit); {body}"
        );
        let args = json!([body, root.to_str(), outside.to_str()]);
        view.update(cx, |app, _| {
            app.output.clear();
            app.send(json!({"type":"command","id":"test.files","args":args}));
        });
    };
    let said = |text: &str| {
        let text = format!(r#"{{"value":{text},"#);
        move |app: &Workbench, _: &App| app.output.iter().any(|line| line.contains(&text))
    };
    let ask = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let asked = |cx: &mut AsyncApp| assert!(cx.update(|cx| answers::done(cx)));
    let provided = |app: &Workbench| {
        let tabs = app.tabs.iter().filter_map(|tab| match tab {
            Tab::Virtual(doc) => Some((doc.uri.clone(), doc.dirty(), doc.text.to_string())),
            _ => None,
        });
        tabs.collect::<Vec<_>>()
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("test.files"));
    let four = root.join("four.txt");
    update(cx, &mut |app, w, cx| {
        assert!(app.open_file(&four, None, w, cx));
    });

    // A changed file of the extension opens behind the editor.
    run(
        cx,
        "edit.createFile(mem('a.txt')); edit.insert(mem('a.txt'), start, 'first'); return apply();",
    );
    wait_until!(view, cx, said("true"));
    let tab = |uri: &str, text: &str| vec![(uri.to_owned(), true, text.to_owned())];
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(&*four));
        assert_eq!(provided(app), tab("mem:/a.txt", "first"));
    });
    draw(cx, "file-edits-behind");

    // It keeps its unsaved text and its undo steps when it moves.
    let editor = view.read_with(cx, |app, _| {
        let doc = app.tabs.iter().find_map(|tab| match tab {
            Tab::Virtual(doc) => Some(doc.editor.entity_id()),
            _ => None,
        });
        doc.unwrap()
    });
    run(
        cx,
        "edit.renameFile(mem('a.txt'), mem('b.rs')); return apply();",
    );
    wait_until!(view, cx, said("true"));
    update(cx, &mut |app, w, cx| {
        assert_eq!(provided(app), tab("mem:/b.rs", "first"));
        let is = |tab: &Tab| matches!(tab, Tab::Virtual(doc) if doc.editor.entity_id() == editor);
        let ix = app.tabs.iter().position(is).unwrap();
        let Tab::Virtual(doc) = &app.tabs[ix] else {
            unreachable!()
        };
        assert_eq!((doc.title.as_str(), doc.language()), ("b.rs", "rust"));
        app.activate(ix, w, cx);
        app.focus_editor(w, cx);
    });
    key(cx, "end");
    key(cx, "x");
    wait_until!(view, cx, |app: &Workbench, _: &App| provided(app)
        == tab("mem:/b.rs", "firstx"));
    key(cx, "cmd-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| provided(app)
        == tab("mem:/b.rs", "first"));
    draw(cx, "file-edits-moved");

    // One question for a file that nothing brings back.
    run(cx, "edit.deleteFile(mem('b.rs')); return apply();");
    let label = "Permanently delete mem:/b.rs with unsaved changes";
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .choices
        .iter()
        .any(|choice| choice.title == label));
    draw(cx, "file-edits-question");
    key(cx, "down");
    key(cx, "enter");
    wait_until!(view, cx, said("true"));
    view.read_with(cx, |app, _| assert!(provided(app).is_empty()));

    // A folder leaves the workspace, and the unsaved text goes along.
    let one = root.join("folder/one.txt");
    update(cx, &mut |app, w, cx| {
        assert!(app.open_file(&one, None, w, cx));
        app.focus_editor(w, cx);
    });
    key(cx, "x");
    run(
        cx,
        "edit.renameFile(file(root + '/folder'), file(outside + '/moved')); return apply();",
    );
    wait_until!(view, cx, said("true"));
    let gone = outside.join("moved/one.txt");
    view.read_with(cx, |app, _| {
        let doc = app.tabs[app.index(&gone).unwrap()].doc().unwrap();
        assert_eq!((doc.text.as_str(), doc.dirty()), ("xone.txt", true));
        assert!(app.index(&one).is_none() && app.explorer.steps()[0].is_empty());
    });
    assert_eq!(fs::read_to_string(&gone).unwrap(), "one.txt");
    assert!(!root.join("folder").exists());

    // Nothing asks about a file that the Recycle Bin and Undo have.
    run(
        cx,
        "edit.deleteFile(file(root + '/other'), { recursive: true }); return apply();",
    );
    wait_until!(view, cx, said("true"));
    let other = root.join("other");
    assert!(!other.exists());
    let steps = |undo: &'static [&'static str]| {
        move |app: &Workbench, _: &App| {
            !app.explorer.busy() && app.explorer.steps()[0] == undo.to_vec()
        }
    };
    wait_until!(view, cx, steps(&["Delete other"]));
    update(cx, &mut |app, w, cx| w.focus(&app.explorer.focus, cx));
    key(cx, "cmd-z");
    wait_until!(view, cx, steps(&[]));
    assert_eq!(
        fs::read_to_string(other.join("three.txt")).unwrap(),
        "three.txt"
    );
    asked(cx);

    // One edit is one step, whatever it does.
    let files = || {
        ["other", "new", "new/a.txt", "third", "third/three.txt"]
            .map(|path| root.join(path).exists())
    };
    run(
        cx,
        "edit.renameFile(file(root + '/other'), file(root + '/third'));
         edit.createFile(file(root + '/new'), { folder: true });
         edit.createFile(file(root + '/new/a.txt')); return apply();",
    );
    wait_until!(view, cx, said("true"));
    let after = [false, true, true, true, true];
    let made = steps(&["Rename other to third", "Create new", "Create a.txt"]);
    wait_until!(view, cx, made);
    assert_eq!(files(), after);
    ask(cx, "Would you like to undo “Workspace Edit”?", "Yes");
    key(cx, "cmd-z");
    wait_until!(view, cx, steps(&[]));
    assert_eq!(files(), [true, false, false, false, false]);
    asked(cx);
    key(cx, "cmd-shift-z");
    wait_until!(view, cx, made);
    assert_eq!(files(), after);
    ask(cx, "Would you like to undo “Workspace Edit”?", "Yes");
    key(cx, "cmd-z");
    wait_until!(view, cx, steps(&[]));
    asked(cx);

    // Its texts are steps between the files. Undo in one of them takes back
    // everything, in order.
    let three = root.join("other/three.txt");
    update(cx, &mut |app, w, cx| {
        assert!(app.open_file(&three, None, w, cx));
        assert!(app.open_file(&four, None, w, cx));
        app.focus_editor(w, cx);
    });
    let texts = |place: &'static str, four: &'static str, three: &'static str| {
        let paths = [(root.join("four.txt"), four), (root.join(place), three)];
        move |app: &Workbench, _: &App| {
            !app.explorer.busy()
                && paths.iter().all(|(path, text)| {
                    let doc = app.index(path).and_then(|ix| app.tabs[ix].doc());
                    doc.is_some_and(|doc| doc.text.as_str() == *text)
                })
        }
    };
    let before = texts("other/three.txt", "four.txt", "three.txt");
    let changed = texts("third/three.txt", "3 four.txt", "2 1 three.txt");
    wait_until!(view, cx, &before);
    run(
        cx,
        "edit.insert(file(root + '/other/three.txt'), start, '1 ');
         edit.renameFile(file(root + '/other'), file(root + '/third'));
         edit.insert(file(root + '/third/three.txt'), start, '2 ');
         edit.insert(file(root + '/four.txt'), start, '3 ');
         edit.createFile(file(root + '/new'), { folder: true }); return apply();",
    );
    wait_until!(view, cx, said("true"));
    let made = steps(&[
        "Workspace Edit",
        "Rename other to third",
        "Workspace Edit",
        "Create new",
    ]);
    wait_until!(view, cx, made);
    wait_until!(view, cx, &changed);
    ask(cx, "Would you like to undo “Workspace Edit”?", "Yes");
    key(cx, "cmd-z");
    wait_until!(view, cx, steps(&[]));
    wait_until!(view, cx, &before);
    assert_eq!(files(), [true, false, false, false, false]);
    asked(cx);
    key(cx, "cmd-shift-z");
    wait_until!(view, cx, made);
    wait_until!(view, cx, &changed);
    assert!(root.join("new").exists() && !three.exists());
    // Explorer does the same.
    update(cx, &mut |app, w, cx| w.focus(&app.explorer.focus, cx));
    ask(cx, "Would you like to undo “Workspace Edit”?", "Yes");
    key(cx, "cmd-z");
    wait_until!(view, cx, steps(&[]));
    wait_until!(view, cx, &before);
    assert_eq!(files(), [true, false, false, false, false]);
    asked(cx);

    // Unsaved text, and a file that skips the Recycle Bin.
    let question = "“moved” with unsaved changes in 1 file?";
    let remove = "edit.deleteFile(file(outside + '/moved'), { recursive: true }); return apply();";
    ask(cx, &format!("Delete {question}"), "Cancel");
    run(cx, remove);
    wait_until!(view, cx, said("false"));
    assert!(gone.exists() && view.read_with(cx, |app, _| app.index(&gone).is_some()));
    ask(cx, &format!("Delete {question}"), explorer::MOVE_TO_TRASH);
    run(cx, remove);
    wait_until!(view, cx, said("true"));
    assert!(!gone.exists() && view.read_with(cx, |app, _| app.index(&gone).is_none()));
    ask(cx, "Permanently delete “four.txt”?", "Cancel");
    run(
        cx,
        "edit.deleteFile(file(root + '/four.txt'), { skipTrashBin: true }); return apply();",
    );
    wait_until!(view, cx, said("false"));
    assert!(four.exists());
    asked(cx);

    // An extension moves a file by itself. Undo brings that back too.
    run(
        cx,
        "await v.workspace.fs.rename(file(root + '/four.txt'), file(root + '/five.txt')); return 5;",
    );
    wait_until!(view, cx, said("5"));
    wait_until!(view, cx, steps(&["Rename four.txt to five.txt"]));
    view.read_with(cx, |app, _| {
        assert!(app.index(&root.join("five.txt")).is_some() && app.index(&four).is_none());
    });
    draw(cx, "file-edits-end");
    println!(
        "Verified edits of extensions in their own file systems, for whole folders and outside of the workspace, with unsaved text, questions, the bin and undo."
    );
}
