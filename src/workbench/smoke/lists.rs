//! Lists and trees with the keyboard, and what a click does in them.
use super::*;
use gpui::{AsyncApp, Modifiers};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("lists");
    for folder in ["animals/birds", "plants", ".vscode"] {
        fs::create_dir_all(base.join(folder)).unwrap();
    }
    for (file, text) in [
        ("animals/birds/robin.txt", "red bird\n"),
        ("animals/birds/wren.txt", "small bird\n"),
        ("animals/cat.txt", "no bird\n"),
        ("notes.txt", "one\ntwo\n"),
        ("plants/oak.txt", "tree\n"),
        (
            ".vscode/settings.json",
            r#"{"explorer.autoReveal":false,"explorer.compactFolders":false}"#,
        ),
    ] {
        fs::write(base.join(file), text).unwrap();
    }
    let extension = root.with_file_name("lists-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"lists","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "viewsContainers":{"activitybar":[{"id":"zoo","title":"Zoo","icon":"$(list-tree)"}]},
          "views":{"zoo":[{"id":"zoo.list","name":"Zoo"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, languages, window, workspace, Diagnostic, Range, TreeItem, Uri } = require('vscode');
exports.activate = context => {
  const at = path => Uri.joinPath(workspace.workspaceFolders[0].uri, path);
  const rows = { animals: ['birds', 'cat'], birds: ['robin', 'wren'],
    plants: Array.from({ length: 80 }, (_, i) => 'plant ' + (i + 1)) };
  context.subscriptions.push(window.createTreeView('zoo.list', { canSelectMany: true, treeDataProvider: {
    getChildren: name => name ? rows[name] : ['animals', 'notes', 'plants'],
    getTreeItem: name => {
      const item = new TreeItem(name, !rows[name] ? 0 : name === 'birds' ? 2 : 1);
      item.id = name;
      if (name === 'notes') item.command = { command: 'zoo.open', title: 'Open' };
      return item;
    },
  } }), commands.registerCommand('zoo.open', () => window.showTextDocument(at('notes.txt'), { preserveFocus: true })),
  commands.registerCommand('zoo.down', () => commands.executeCommand('list.focusDown')));
  const found = languages.createDiagnosticCollection('zoo');
  for (const path of ['notes.txt', 'plants/oak.txt']) {
    found.set(at(path), ['First', 'Second'].map(text => new Diagnostic(new Range(0, 0, 0, 1), text + ' in ' + path)));
  }
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    macro_rules! wait_for {
        ($test:expr) => {{
            wait_until!(view, cx, $test);
            draw(cx, "");
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &'static str, value: &'static str| {
        view.update(cx, |app, cx| {
            app.set_preference(true, name, json!(value), cx);
        });
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let place = |scroll: &UniformListScrollHandle, row: usize| {
        let handle = &scroll.0.borrow().base_handle;
        let (origin, offset) = (handle.bounds().origin, handle.offset());
        let y = f32::from(origin.y + offset.y) + row as f32 * 22. + 11.;
        (f32::from(origin.x), y)
    };
    let secondary = Modifiers {
        platform: cfg!(target_os = "macos"),
        control: !cfg!(target_os = "macos"),
        ..Default::default()
    };
    let none = Modifiers::none();
    let send = |cx: &mut AsyncApp, id: &str| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command", "id":id, "args":[]}));
        });
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.lists") && app.problems.len() == 4);

    // Explorer: parents, siblings and everything at once.
    let files = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let root = &app.workspace.root;
            let shown = |path: &PathBuf| {
                let path = path.strip_prefix(root).unwrap();
                path.to_string_lossy().replace('\\', "/")
            };
            let cursor = app.explorer.selection.cursor.as_ref().map(shown);
            let chosen = app.explorer.selection.visible(&app.workspace);
            let rows = app.workspace.rows().len();
            (
                cursor.unwrap_or_default(),
                chosen.iter().map(shown).collect::<Vec<_>>(),
                rows,
            )
        })
    };
    press(cx, "cmd-shift-e");
    run(cx, "list.focusFirst");
    run(cx, "list.focusDown");
    assert_eq!(files(cx).0, "animals");
    run(cx, "list.expand");
    run(cx, "list.focusDown");
    run(cx, "list.toggleExpand");
    run(cx, "list.focusDown");
    let (cursor, _, open) = files(cx);
    assert_eq!((cursor.as_str(), open), ("animals/birds/robin.txt", 8));
    run(cx, "list.focusParent");
    assert_eq!(files(cx).0, "animals/birds");
    run(cx, "list.expandSelectionDown");
    assert_eq!(files(cx).1.len(), 2);
    press(cx, "cmd-shift-enter");
    assert_eq!(files(cx).1, ["animals/birds"]);
    run(cx, "list.selectAll");
    assert!(files(cx).1.len() > 5);
    run(cx, "list.clear");
    assert_eq!(files(cx).1.len(), 1);
    run(cx, "list.clear");
    assert_eq!(files(cx).0, "");
    run(cx, "list.focusLast");
    run(cx, "list.focusFirst");
    run(cx, "list.focusDown");
    run(cx, "list.collapseAllToFocus");
    assert_eq!((files(cx).0.as_str(), files(cx).2), ("animals", 4));
    run(cx, "list.expand");
    assert_eq!(files(cx).2, 6);
    run(cx, "list.focusLast");
    run(cx, "list.focusUp");
    run(cx, "list.expand");
    run(cx, "list.focusDown");
    press(cx, "cmd-left");
    assert_eq!((files(cx).0.as_str(), files(cx).2), ("plants", 4));

    // A search makes the arrows stop at matches. With Alt they do not.
    for id in [
        "list.focusFirst",
        "list.focusDown",
        "list.expand",
        "list.focusDown",
        "list.expand",
        "list.find",
    ] {
        run(cx, id);
    }
    for letter in ["t", "x", "t"] {
        press(cx, letter);
    }
    wait_for!(|app: &Workbench, _: &App| {
        let find = &app.explorer.find;
        find.found.is_some() && !find.searching() && find.query == "txt"
    });
    press(cx, "enter");
    press(cx, "home");
    assert_eq!(files(cx).0, "animals/birds/robin.txt");
    press(cx, "alt-home");
    assert_eq!(files(cx).0, ".vscode");
    press(cx, "alt-down");
    assert_eq!(files(cx).0, "animals");
    press(cx, "down");
    assert_eq!(files(cx).0, "animals/birds/robin.txt");
    press(cx, "alt-end");
    assert_eq!(files(cx).0, "notes.txt");
    press(cx, "escape");
    press(cx, "cmd-left");

    // The tree of an extension.
    let zoo = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let tree = &app.trees[0].0;
            let name = |row: usize| tree.rows[row].label.clone();
            let chosen = (0..tree.rows.len()).filter(|row| {
                let handle = &tree.rows[*row].handle;
                tree.selection.contains(handle)
            });
            (
                tree.at().map(name).unwrap_or_default(),
                chosen.map(name).collect::<Vec<_>>(),
            )
        })
    };
    send(cx, "zoo.list.focus");
    wait_for!(|app: &Workbench, _: &App| app.trees.first().is_some_and(|t| t.0.rows.len() == 3));
    press(cx, "down");
    assert_eq!(zoo(cx), ("animals".into(), vec![]));
    press(cx, "right");
    wait_for!(|app: &Workbench, _: &App| app.trees[0].0.rows.len() == 7);
    // Several keys arrive before the extension answers the first one.
    for name in ["right", "down", "down", "left"] {
        press(cx, name);
    }
    assert_eq!(zoo(cx), ("birds".into(), vec![]));
    draw(cx, "lists-tree-focus");
    let context = view
        .downgrade()
        .update_in(cx, |app, w, cx| app.list_context(w, cx))
        .unwrap();
    for name in [
        "listFocus",
        "listSupportsMultiselect",
        "treeElementCanCollapse",
        "treeElementHasParent",
    ] {
        assert!(context.contains(&(name, true)), "{name} {context:?}");
    }
    press(cx, "shift-down");
    press(cx, "shift-down");
    wait_for!(|app: &Workbench, _: &App| app.trees[0].0.selection.len() == 2);
    assert_eq!(
        zoo(cx),
        ("wren".into(), vec!["robin".into(), "wren".into()])
    );
    draw(cx, "lists-tree-several");
    press(cx, "cmd-a");
    wait_for!(|app: &Workbench, _: &App| app.trees[0].0.selection.len() == 3);
    press(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.trees[0].0.selection.is_empty());
    press(cx, "n");
    assert_eq!(zoo(cx).0, "notes");
    send(cx, "zoo.down");
    wait_for!(|app: &Workbench, _: &App| app.trees[0].0.at() == Some(6));
    assert_eq!(zoo(cx).0, "plants");
    press(cx, "space");
    wait_for!(|app: &Workbench, _: &App| app.trees[0].0.rows.len() == 87);
    assert_eq!(zoo(cx), ("plants".into(), vec![]));
    let offset = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            f32::from(app.trees[0].1.0.borrow().base_handle.offset().y)
        })
    };
    assert_eq!(offset(cx), 0.);
    press(cx, "cmd-up");
    press(cx, "cmd-down");
    assert_eq!(offset(cx), -10.);
    press(cx, "end");
    assert_eq!(zoo(cx).0, "plant 80");
    assert!(offset(cx) < -500.);
    draw(cx, "lists-tree-end");
    press(cx, "cmd-left");
    wait_for!(|app: &Workbench, _: &App| app.trees[0].0.rows.len() == 3);
    assert_eq!(zoo(cx).0, "plants");
    press(cx, "up");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 1);
    assert_eq!(zoo(cx), ("notes".into(), vec!["notes".into()]));
    run(cx, "close");

    // One click chooses, two open. Only the arrow reacts to one.
    set(cx, "workbench.list.openMode", "doubleClick");
    set(cx, "workbench.tree.expandMode", "doubleClick");
    let tree_row =
        |cx: &mut AsyncApp, row| view.read_with(cx, |app, _| place(&app.trees[0].1, row));
    let (x, y) = tree_row(cx, 1);
    click(cx, x + 60., y, 1, none);
    let (_, below) = tree_row(cx, 2);
    click(cx, x + 60., below, 1, none);
    wait_for!(|app: &Workbench, _: &App| {
        let tree = &app.trees[0].0;
        tree.selection.len() == 1 && tree.selection.contains(&tree.rows[2].handle)
    });
    view.read_with(cx, |app, _| {
        assert!(app.tabs.is_empty() && app.trees[0].0.rows.len() == 3);
    });
    let (_, above) = tree_row(cx, 0);
    click(cx, x + 16., above, 1, none);
    wait_for!(|app: &Workbench, _: &App| app.trees[0].0.rows.len() > 3);
    let (_, y) = tree_row(cx, 0);
    click(cx, x + 60., y, 2, none);
    wait_for!(|app: &Workbench, _: &App| app.trees[0].0.rows.len() == 3);
    let (_, y) = tree_row(cx, 1);
    click(cx, x + 60., y, 2, none);
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 1);
    run(cx, "close");

    press(cx, "cmd-shift-e");
    let file_row =
        |cx: &mut AsyncApp, row| view.read_with(cx, |app, _| place(&app.tree_scroll, row));
    let (x, animals) = file_row(cx, 1);
    let (_, notes) = file_row(cx, 3);
    click(cx, x + 65., animals, 1, none);
    click(cx, x + 65., notes, 1, none);
    assert_eq!((files(cx).0.as_str(), files(cx).2), ("notes.txt", 4));
    assert!(view.read_with(cx, |app, _| app.tabs.is_empty()));
    click(cx, x + 65., animals, 2, none);
    assert_eq!(files(cx).2, 6);
    click(cx, x + 18., animals, 1, none);
    assert_eq!(files(cx).2, 4);
    click(cx, x + 65., notes, 2, none);
    assert!(view.read_with(cx, |app, _| app.tabs.len() == 1));
    set(cx, "workbench.list.openMode", "singleClick");
    set(cx, "workbench.tree.expandMode", "singleClick");

    // The key that adds a row, and the one that opens to the side.
    let alt = Modifiers::alt();
    click(cx, x + 65., notes, 1, none);
    click(cx, x + 65., animals, 1, secondary);
    assert_eq!(files(cx).1, ["animals", "notes.txt"]);
    set(cx, "workbench.list.multiSelectModifier", "alt");
    click(cx, x + 65., notes, 1, none);
    click(cx, x + 65., animals, 1, alt);
    assert_eq!(files(cx).1, ["animals", "notes.txt"]);
    assert_eq!(view.read_with(cx, |app, _| app.groups.len()), 1);
    click(cx, x + 65., notes, 1, secondary);
    click(cx, x + 65., notes, 2, secondary);
    draw(cx, "lists-beside");
    assert_eq!(view.read_with(cx, |app, _| app.groups.len()), 2);
    run(cx, "close");
    set(cx, "workbench.list.multiSelectModifier", "ctrlCmd");

    // Problems: files close, and a message opens without losing the list.
    run(cx, "problems");
    let problems = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| {
                let panel = &app.problem_view;
                assert!(panel.focus.is_focused(w));
                (panel.tree.selected, panel.tree.rows.len())
            })
            .unwrap()
    };
    run(cx, "list.focusLast");
    assert_eq!(problems(cx), (Some(5), 6));
    run(cx, "list.focusParent");
    assert_eq!(problems(cx), (Some(3), 6));
    run(cx, "list.focusLast");
    press(cx, "cmd-left");
    assert_eq!(problems(cx), (Some(1), 2));
    run(cx, "list.expand");
    run(cx, "list.focusDown");
    run(cx, "list.selectAndPreserveFocus");
    assert_eq!(problems(cx), (Some(2), 4));
    view.read_with(cx, |app, _| {
        let open = app.tabs[app.active].path().unwrap();
        assert!(!open.ends_with("notes.txt") || app.problems[0].path.ends_with("oak.txt"));
    });
    draw(cx, "lists-problems");

    // Search: the files close and open.
    run(cx, "search");
    for letter in ["b", "i", "r", "d"] {
        press(cx, letter);
    }
    wait_for!(|app: &Workbench, _: &App| app.found.results.rows().len() == 6);
    view.downgrade()
        .update_in(cx, |app, w, cx| w.focus(&app.found.focus, cx))
        .unwrap();
    let results = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let results = &app.found.results;
            (results.at(&app.search.matches), results.rows().len())
        })
    };
    run(cx, "list.focusLast");
    press(cx, "cmd-left");
    assert_eq!(results(cx), (Some(2), 3));
    run(cx, "list.expand");
    run(cx, "list.focusDown");
    run(cx, "list.focusParent");
    assert_eq!(results(cx), (Some(2), 4));
    draw(cx, "lists-search");
    println!(
        "Verified list commands in Explorer, Problems, Search and the tree of an extension, and what one click, two clicks and a modifier do."
    );
}
