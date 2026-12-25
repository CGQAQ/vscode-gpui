//! The changes of renames and other refactorings: seen, compared, left out,
//! applied and discarded.
use super::*;
use crate::workbench::refactor::{self, Row};
use gpui::{AsyncApp, Modifiers};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("refactoring");
    let extension = root.with_file_name("refactoring-extension");
    for folder in [&base.join("lib"), &extension] {
        fs::create_dir_all(folder).unwrap();
    }
    for (name, text) in [
        ("main.txt", "let word = one;\nuse(word);\n"),
        ("lib/other.txt", "print(word);\n"),
        ("old.txt", "old\n"),
        ("gone.txt", "gone\n"),
    ] {
        fs::write(base.join(name), text).unwrap();
    }
    fs::write(
        extension.join("package.json"),
        r#"{"name":"refactoring","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const v = require('vscode');
exports.activate = context => {
  const file = name => v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, name);
  const change = async (edit, word, next, metadata) => {
    for (const name of ['main.txt', 'lib/other.txt']) {
      const open = v.workspace.textDocuments.find(d => d.uri.path === file(name).path);
      const text = open ? open.getText() : Buffer.from(await v.workspace.fs.readFile(file(name))).toString();
      text.split('\n').forEach((line, row) => {
        const at = line.indexOf(word);
        if (at >= 0) edit.replace(file(name), new v.Range(row, at, row, at + word.length), next, metadata);
      });
    }
    return edit;
  };
  context.subscriptions.push(
    v.languages.registerRenameProvider('*', {
      provideRenameEdits: (document, position, name) => change(new v.WorkspaceEdit(),
        document.getText(document.getWordRangeAtPosition(position)), name),
    }),
    v.languages.registerCodeActionsProvider('*', {
      async provideCodeActions() {
        const action = new v.CodeAction('Tidy files', v.CodeActionKind.RefactorRewrite);
        const files = { label: 'Files', needsConfirmation: true, description: 'New names', iconPath: new v.ThemeIcon('files') };
        action.edit = await change(new v.WorkspaceEdit(), 'print', 'show', { label: 'Calls', needsConfirmation: false });
        action.edit.createFile(file('new.txt'), { contents: Buffer.from('new\n') }, files);
        action.edit.renameFile(file('old.txt'), file('lib/moved.txt'), {}, files);
        action.edit.insert(file('lib/moved.txt'), new v.Position(0, 0), 'very ', files);
        action.edit.deleteFile(file('gone.txt'), {}, files);
        return [action];
      },
    }, { providedCodeActionKinds: [v.CodeActionKind.RefactorRewrite] }));
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.txt").into()],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    cx.update(answers::install);
    let base = root.with_file_name("refactoring");
    let (main, other) = (base.join("main.txt"), base.join("lib/other.txt"));
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let read = |path: &Path| fs::read_to_string(path).unwrap();
    let previewing = |app: &Workbench, _: &App| app.refactoring();
    let idle = |app: &Workbench, _: &App| !app.refactoring();
    // The file that the comparison shows, with its text afterwards.
    let compared = |app: &Workbench| {
        let page = app.active_multi_diff()?;
        let (name, _) = page.cursor()?;
        let text = page.after(&name)?.to_owned();
        Some((name, text))
    };
    let is = |name: &str, text: &str| Some((name.to_owned(), text.to_owned()));
    let checks = |app: &Workbench| {
        let live = app.refactor.live.as_ref().unwrap();
        let rows = live.rows.iter();
        rows.map(|row| live.model.is_checked(*row))
            .collect::<Vec<_>>()
    };
    let context = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| {
                let on = app.refactor_context().into_iter().filter(|(_, on)| *on);
                let names = on.filter_map(|(name, _)| name.strip_prefix("refactorPreview."));
                (app.refactor_focused(w), names.collect::<Vec<_>>())
            })
            .unwrap()
    };
    // The place of a row, or of the buttons below all rows.
    let place = |cx: &mut AsyncApp, row: Option<usize>| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let [list, buttons] = app.refactor.bounds[..] else {
                panic!("no list")
            };
            match row {
                Some(row) => (
                    f32::from(list.left()),
                    f32::from(list.top()) + (row as f32 + 0.5) * 22.,
                ),
                None => (f32::from(buttons.left()), f32::from(buttons.center().y)),
            }
        })
    };
    let ask = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let at = Pos {
                    line: 0,
                    character: 5,
                };
                assert!(app.open_file(&main, Some(at), w, cx));
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
        key(cx, "f2");
    };
    let prompted = |app: &Workbench, _: &App| {
        let input = app.picker.as_ref().and_then(Picker::input);
        input.is_some_and(|input| input.options.preview && input.options.prompt.is_some())
    };
    let plain = Modifiers::default();

    // Shift+Enter shows what a new name would change, and nothing else happens.
    // The extension offers renames, and then these. The app has actions of its own.
    wait_for!(|app: &Workbench, _: &App| {
        let [.., (_, kinds)] = app.code_actions.context();
        kinds.contains("refactor.rewrite")
    });
    ask(cx);
    wait_for!(prompted);
    for letter in ["t", "e", "r", "m"] {
        key(cx, letter);
    }
    draw(cx, "refactor-prompt");
    key(cx, "shift-enter");
    wait_for!(previewing);
    draw(cx, "refactor-tree");
    view.read_with(cx, |app, _| {
        assert!(app.bottom_visible && app.bottom == Bottom::RefactorPreview);
        let live = app.refactor.live.as_ref().unwrap();
        // Two files, one with two changes.
        assert_eq!(live.rows.len(), 5);
        assert_eq!(checks(app), [true; 5]);
        assert_eq!(app.tabs[0].doc().unwrap().text, read(&main));
    });
    let keys = ["enabled", "groupByFile", "hasCheckedChanges"];
    assert_eq!(context(cx), (true, keys.to_vec()));

    // The arrow keys compare. Space takes a change out of the comparison.
    key(cx, "down");
    key(cx, "down");
    wait_for!(|app: &Workbench, _: &App| compared(app) == is("other.txt", "print(term);\n"));
    draw(cx, "refactor-compare");
    key(cx, "end");
    let both = "let term = one;\nuse(term);\n";
    wait_for!(|app: &Workbench, _: &App| compared(app) == is("main.txt", both));
    key(cx, "space");
    let first = "let term = one;\nuse(word);\n";
    wait_for!(|app: &Workbench, _: &App| compared(app) == is("main.txt", first));
    draw(cx, "refactor-unchecked");
    view.read_with(cx, |app, _| {
        assert_eq!(checks(app), [true, true, true, true, false]);
        assert!(app.active_path().is_none());
        // Both files are in one tab, which has no place in the next session.
        let titles: Vec<_> = app.tabs.iter().map(|tab| tab.title().to_owned()).collect();
        assert_eq!(titles, ["main.txt", "Refactor Preview (2 files)"]);
    });
    // Left goes to the file and closes it.
    key(cx, "left");
    key(cx, "left");
    view.read_with(cx, |app, _| {
        let live = app.refactor.live.as_ref().unwrap();
        assert_eq!((live.rows.len(), live.at()), (3, Some(2)));
    });
    key(cx, "right");
    let (x, y) = place(cx, Some(1));
    click(cx, x + 44., y, 1, plain);
    draw(cx, "refactor-by-mouse");
    view.read_with(cx, |app, _| {
        assert_eq!(checks(app), [false, false, true, true, false]);
    });
    click(cx, x + 44., y, 1, plain);
    draw(cx, "");
    for name in ["f3", "m", "a", "i"] {
        key(cx, name);
    }
    draw(cx, "refactor-search");
    key(cx, "escape");
    view.read_with(cx, |app, _| {
        assert_eq!(app.refactor.live.as_ref().unwrap().at(), Some(2));
    });

    // The accepted changes are made and saved. All else is as before.
    key(cx, "secondary-enter");
    wait_for!(idle);
    wait_for!(|_: &Workbench, _: &App| read(&other) == "print(term);\n");
    wait_for!(|_: &Workbench, _: &App| read(&main) == "let term = one;\nuse(word);\n");
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 1 && !app.tabs[0].dirty());
    draw(cx, "refactor-applied");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(!app.bottom_visible && app.bottom != Bottom::RefactorPreview);
            assert!(app.tabs[0].editor().unwrap().focus_handle(cx).is_focused(w));
        })
        .unwrap();

    // Several types, one of which waits for a check.
    run(cx, code_actions::REFACTOR);
    wait_for!(|app: &Workbench, _: &App| app.action_list.titles().len() == 1);
    draw(cx, "");
    key(cx, "secondary-enter");
    wait_for!(previewing);
    draw(cx, "refactor-by-file");
    view.read_with(cx, |app, _| {
        let live = app.refactor.live.as_ref().unwrap();
        let files = live.rows.iter();
        let files = files.filter(|row| matches!(row, Row::File(None, _)));
        assert_eq!(files.count(), 4);
        assert!(!live.grouped_by_type());
    });
    run(cx, refactor::GROUPING);
    draw(cx, "refactor-by-type");
    view.read_with(cx, |app, _| {
        let live = app.refactor.live.as_ref().unwrap();
        assert!(live.grouped_by_type());
        assert_eq!(live.rows[0], Row::Category(0));
        assert_eq!(live.model.categories[0].label, "Files");
        assert!(!checks(app)[0] && *checks(app).last().unwrap());
    });
    // Check the new file and the new name. The other file stays.
    let named = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| {
            let live = app.refactor.live.as_ref().unwrap();
            let mut rows = live.rows.iter();
            rows.position(
                |row| matches!(row, Row::File(_, file) if live.model.files[*file].name() == name),
            )
            .unwrap()
        })
    };
    for name in ["new.txt", "old.txt"] {
        let row = named(cx, name);
        let (x, y) = place(cx, Some(row));
        click(cx, x + 44., y, 1, plain);
        draw(cx, "");
    }
    let row = named(cx, "old.txt");
    let (x, y) = place(cx, Some(row));
    click(cx, x + 200., y, 1, plain);
    wait_for!(|app: &Workbench, _: &App| compared(app) == is("old.txt", "very old\n"));
    draw(cx, "refactor-files");

    // A second refactoring has to wait, or takes the place of the first.
    let another = "Another refactoring is being previewed.";
    macro_rules! rename {
        () => {
            ask(cx);
            wait_for!(prompted);
            key(cx, "x");
            key(cx, "shift-enter");
        };
    }
    cx.update(|cx| answers::expect(cx, another, "Cancel"));
    rename!();
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    draw(cx, "");
    view.read_with(cx, |app, _| {
        let live = app.refactor.live.as_ref().unwrap();
        assert_eq!(live.model.categories.len(), 2);
    });
    let (x, y) = place(cx, None);
    click(cx, x + 40., y, 1, plain);
    wait_for!(idle);
    wait_for!(|_: &Workbench, _: &App| base.join("lib/moved.txt").exists());
    wait_for!(|_: &Workbench, _: &App| read(&other) == "show(term);\n");
    wait_for!(|_: &Workbench, _: &App| read(&base.join("lib/moved.txt")) == "very old\n");
    assert_eq!(read(&base.join("new.txt")), "new\n");
    assert!(base.join("gone.txt").exists() && !base.join("old.txt").exists());

    rename!();
    wait_for!(previewing);
    cx.update(|cx| answers::expect(cx, another, "Continue"));
    rename!();
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    wait_for!(previewing);
    let (x, y) = place(cx, None);
    click(cx, x + 100., y, 1, plain);
    draw(cx, "refactor-discarded");
    view.read_with(cx, |app, _| {
        assert!(!app.refactoring() && !app.bottom_visible);
        assert!(app.tabs.iter().all(|tab| !matches!(tab, Tab::Changes(_))));
    });
    assert_eq!(read(&main), "let term = one;\nuse(word);\n");

    // Without the setting the changed files stay open and unsaved.
    view.update(cx, |app, cx| {
        app.write_preference(false, "files.refactoring.autoSave", json!(false), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    // The extension host looks at the file with the settings now and then.
    let timer = cx.background_executor().timer(Duration::from_millis(1500));
    timer.await;
    ask(cx);
    wait_for!(prompted);
    key(cx, "y");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.tabs.iter().filter(|tab| tab.dirty()).count() == 2);
    draw(cx, "refactor-unsaved");
    assert_eq!(read(&main), "let term = one;\nuse(word);\n");
    println!(
        "Verified the preview of renames and code actions, with checks, types, comparisons, questions, saved files and the panel afterwards."
    );
}
