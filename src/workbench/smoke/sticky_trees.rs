//! Rows that stay at the top of a tree, lists that scroll to the side, and
//! the text of a row for the keyboard.
use super::*;
use gpui::{AsyncApp, Modifiers, point};
use list_commands::List;
use source_control::git_fixture::run as git;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("sticky-trees");
    let leaves = base.join("forest/oak/leaves");
    fs::create_dir_all(&leaves).unwrap();
    for number in 10..50 {
        fs::write(leaves.join(format!("leaf{number}.txt")), "green\n").unwrap();
    }
    let long = "a file whose name is much too long for the side bar of this window.txt";
    for name in ["forest/pine.txt", "zebra.txt", long] {
        fs::write(base.join(name), "word\n").unwrap();
    }
    let lines: Vec<_> = (0..90).map(|line| format!("word {line}\n")).collect();
    fs::write(base.join("notes.txt"), lines.concat()).unwrap();
    fs::create_dir(base.join(".vscode")).unwrap();
    let settings = r#"{"explorer.autoReveal":false,"explorer.compactFolders":false,
        "scm.defaultViewMode":"tree","scm.compactFolders":false,"git.untrackedChanges":"mixed"}"#;
    fs::write(base.join(".vscode/settings.json"), settings).unwrap();
    git(&base, &["init", "--template=", "-b", "main"]);
    let extension = root.with_file_name("sticky-trees-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"pins","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "viewsContainers":{"activitybar":[{"id":"zoo","title":"Zoo","icon":"$(list-tree)"}]},
          "views":{"zoo":[{"id":"zoo.list","name":"Zoo"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, comments, languages, window, workspace, Diagnostic, DocumentSymbol, Range, TreeItem, Uri, WorkspaceEdit } = require('vscode');
exports.activate = context => {
  const at = path => Uri.joinPath(workspace.workspaceFolders[0].uri, path);
  const many = (name, length) => Array.from({ length }, (_, i) => name + ' ' + (i + 1));
  const rows = { animals: ['birds'], birds: many('bird', 60), stones: many('stone', 40) };
  const symbol = (name, from, to, inside = []) => {
    const range = new Range(from, 0, to, 1);
    const made = new DocumentSymbol(name, '', 4, range, range);
    made.children = inside;
    return made;
  };
  const words = Array.from({ length: 60 }, (_, i) => symbol('Word' + i, i + 2, i + 2));
  context.subscriptions.push(window.createTreeView('zoo.list', { treeDataProvider: {
    getChildren: name => name ? rows[name] : ['animals', 'stones'],
    getTreeItem: name => {
      const item = new TreeItem(name, rows[name] ? 2 : 0);
      item.id = name;
      item.tooltip = 'All about ' + name;
      return item;
    },
  } }), languages.registerDocumentSymbolProvider({ pattern: '**/notes.txt' }, {
    provideDocumentSymbols: () => [symbol('Book', 0, 80, [symbol('Chapter', 1, 70, words)])] }));
  const found = languages.createDiagnosticCollection('zoo');
  const marks = Array.from({ length: 60 }, (_, i) => new Diagnostic(new Range(i, 0, i, 4), 'Word ' + i + ' is wrong'));
  found.set(at('notes.txt'), marks);
  const talk = comments.createCommentController('zoo', 'Zoo');
  for (let line = 0; line < 30; line++) {
    talk.createCommentThread(at('notes.txt'), new Range(line, 0, line, 4),
      [{ author: { name: 'Ann' }, body: 'Remark ' + line, mode: 1 }]);
  }
  context.subscriptions.push(found, talk, commands.registerCommand('zoo.change', () => {
    const edit = new WorkspaceEdit();
    for (let line = 0; line < 40; line++) {
      edit.replace(at('notes.txt'), new Range(line, 0, line, 4), 'term', { label: 'Words', needsConfirmation: true });
    }
    return workspace.applyEdit(edit);
  }));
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
    let set = |cx: &mut AsyncApp, name: &'static str, value: Value| {
        view.update(cx, |app, cx| app.set_preference(true, name, value, cx));
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let pins = |cx: &mut AsyncApp, list: List| {
        view.read_with(cx, |app, _| app.lists.pins.rows(list).to_vec())
    };
    // The first row that is visible, and what is above it.
    let top = |cx: &mut AsyncApp, list: List| {
        view.read_with(cx, |app, _| {
            let handle = app.scroll_of(list).unwrap().0.borrow();
            f32::from(handle.base_handle.offset().y) / -22.
        })
    };
    let scroll = |cx: &mut AsyncApp, list: List, rows: f32| {
        view.update(cx, |app, cx| {
            let handle = app.scroll_of(list).unwrap().0.borrow();
            handle
                .base_handle
                .set_offset(point(px(0.), px(-22. * rows)));
            cx.notify();
        });
        draw(cx, "");
    };
    let line = |cx: &mut AsyncApp, list: List, line: usize| {
        view.read_with(cx, |app, _| {
            let handle = app.scroll_of(list).unwrap().0.borrow();
            let origin = handle.base_handle.bounds().origin;
            (
                f32::from(origin.x),
                f32::from(origin.y) + 22. * line as f32 + 11.,
            )
        })
    };
    let click = |cx: &mut AsyncApp, x: f32, y: f32| {
        click(cx, x, y, 1, Modifiers::none());
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded("fixture.pins") && app.problems.len() == 60
    });

    // Explorer: .vscode, forest, oak, leaves and the files in it.
    let files = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let cursor = app.explorer.selection.cursor.as_ref();
            let name = cursor.and_then(|path| path.file_name());
            let name = name.map(|name| name.to_string_lossy().into_owned());
            (name.unwrap_or_default(), app.workspace.rows().len())
        })
    };
    press(cx, "cmd-shift-e");
    run(cx, "list.focusFirst");
    for _ in 0..3 {
        run(cx, "list.focusDown");
        run(cx, "list.expand");
    }
    let (cursor, all) = files(cx);
    assert_eq!((cursor.as_str(), all), ("leaves", 48));
    assert!(pins(cx, List::Files).is_empty());
    scroll(cx, List::Files, 12.5);
    assert_eq!(pins(cx, List::Files), [1, 2, 3]);
    draw(cx, "pins-explorer");

    // A click goes to the row, and one on the arrow closes it.
    scroll(cx, List::Files, 12.);
    let (x, y) = line(cx, List::Files, 1);
    click(cx, x + 90., y);
    draw(cx, "pins-explorer-click");
    assert_eq!(files(cx), ("oak".into(), 48));
    assert_eq!((pins(cx, List::Files), top(cx, List::Files)), (vec![], 1.));
    scroll(cx, List::Files, 12.);
    let (x, y) = line(cx, List::Files, 2);
    click(cx, x + 34., y);
    assert_eq!(files(cx), ("leaves".into(), 8));
    press(cx, "right");
    assert_eq!(files(cx).1, 48);

    // The row with the keyboard is never below them.
    run(cx, "list.focusLast");
    let mut covered = 0;
    for _ in 0..30 {
        press(cx, "up");
        let row = view.read_with(cx, |app, _| {
            let cursor = app.explorer.selection.cursor.clone().unwrap();
            app.workspace.position(&cursor).unwrap()
        });
        let above = pins(cx, List::Files).len() as f32;
        covered += usize::from((row as f32) < top(cx, List::Files) + above - 0.01);
    }
    assert_eq!(covered, 0);

    // The keyboard on the rows themselves.
    let enter = |cx: &mut AsyncApp| {
        press(cx, "tab");
        let list = view
            .downgrade()
            .update_in(cx, |app, w, _| app.focused_pins(w));
        assert_eq!(list.unwrap(), Some(List::Files));
    };
    scroll(cx, List::Files, 20.);
    enter(cx);
    for name in ["up", "up", "up", "down"] {
        press(cx, name);
    }
    draw(cx, "pins-explorer-keys");
    let context = view
        .downgrade()
        .update_in(cx, |app, w, cx| app.list_context(w, cx))
        .unwrap();
    assert!(
        context.contains(&("treestickyScrollFocused", true)),
        "{context:?}"
    );
    press(cx, "enter");
    assert_eq!(files(cx), ("oak".into(), 48));
    scroll(cx, List::Files, 20.);
    enter(cx);
    press(cx, "down");
    press(cx, "down");
    press(cx, "left");
    assert_eq!(files(cx), ("leaves".into(), 8));
    press(cx, "right");

    // Fewer rows, or none.
    scroll(cx, List::Files, 20.);
    set(cx, "workbench.tree.stickyScrollMaxItemCount", json!(2));
    draw(cx, "");
    assert_eq!(pins(cx, List::Files), [1, 2]);
    run(cx, tree_pins::TOGGLE);
    scroll(cx, List::Files, 21.);
    draw(cx, "pins-off");
    let on = view.read_with(cx, |app, _| app.is_pinned(List::Files, 1));
    assert!(!on);
    run(cx, tree_pins::TOGGLE);
    set(cx, "workbench.tree.stickyScrollMaxItemCount", json!(7));
    assert_eq!(pins(cx, List::Files), [1, 2, 3]);

    // Long rows, and the text of a row.
    set(cx, "workbench.list.horizontalScrolling", json!(true));
    scroll(cx, List::Files, 0.);
    run(cx, "list.focusFirst");
    draw(cx, "pins-wide-left");
    let side = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            f32::from(app.tree_scroll.0.borrow().base_handle.offset().x)
        })
    };
    for _ in 0..12 {
        run(cx, list_extras::RIGHT);
    }
    assert_eq!(side(cx), -120.);
    draw(cx, "pins-wide-right");
    scroll(cx, List::Files, 20.);
    for _ in 0..4 {
        run(cx, list_extras::RIGHT);
    }
    draw(cx, "pins-wide-pinned");
    for _ in 0..5 {
        run(cx, list_extras::LEFT);
    }
    assert_eq!(side(cx), 0.);
    set(cx, "workbench.list.horizontalScrolling", json!(false));
    run(cx, "list.focusLast");
    run(cx, "list.focusParent");
    run(cx, "list.focusFirst");
    run(cx, "list.focusDown");
    press(cx, "cmd-k");
    press(cx, "cmd-i");
    draw(cx, "pins-hover");
    assert!(view.read_with(cx, |app, _| app.lists.hovers()));
    press(cx, "escape");
    assert!(!view.read_with(cx, |app, _| app.lists.hovers()));

    // The tree of an extension.
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command", "id":"zoo.list.focus", "args":[]}));
    });
    wait_for!(|app: &Workbench, _: &App| app.trees.first().is_some_and(|t| t.0.rows.len() == 103));
    let zoo = List::Tree(0);
    scroll(cx, zoo, 9.);
    assert_eq!(pins(cx, zoo), [0, 1]);
    draw(cx, "pins-tree");
    // The end of a folder pushes its row away.
    scroll(cx, zoo, 60.5);
    assert_eq!(pins(cx, zoo), [0, 1]);
    draw(cx, "pins-tree-end");
    scroll(cx, zoo, 9.);
    let (x, y) = line(cx, zoo, 1);
    click(cx, x + 80., y);
    wait_for!(|app: &Workbench, _: &App| app.trees[0].0.at() == Some(1));
    assert_eq!((pins(cx, zoo), top(cx, zoo)), (vec![], 0.));
    run(cx, list_extras::HOVER);
    draw(cx, "pins-tree-hover");

    // Outline, Problems, Search, the changes and the lists of breadcrumbs.
    let notes = view.read_with(cx, |app, _| app.workspace.root.join("notes.txt"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&notes, None, w, cx))
        .unwrap();
    press(cx, "cmd-shift-e");
    run(cx, "outline.focus");
    wait_for!(|app: &Workbench, _: &App| app.outline.rows.len() == 62);
    scroll(cx, List::Outline, 8.);
    assert_eq!(pins(cx, List::Outline), [0, 1]);
    draw(cx, "pins-outline");
    run(cx, "problems");
    scroll(cx, List::Problems, 15.);
    assert_eq!(pins(cx, List::Problems), [0]);
    draw(cx, "pins-problems");
    let (x, y) = line(cx, List::Problems, 0);
    click(cx, x + 90., y);
    assert_eq!(top(cx, List::Problems), 0.);
    let left = view.read_with(cx, |app, _| {
        (
            app.problem_view.tree.selected,
            app.problem_view.tree.rows.len(),
        )
    });
    assert_eq!(left, (Some(0), 61));
    run(cx, "workbench.panel.comments");
    wait_for!(|app: &Workbench, _: &App| app.comments.list.rows.len() == 31);
    scroll(cx, List::Comments, 15.);
    assert_eq!(pins(cx, List::Comments), [0]);
    draw(cx, "pins-comments");
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command", "id":"zoo.change", "args":[]}));
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.bottom == Bottom::RefactorPreview
            && app
                .refactor
                .live
                .as_ref()
                .is_some_and(|live| live.rows.len() > 40)
    });
    scroll(cx, List::Refactor, 15.);
    assert!(!pins(cx, List::Refactor).is_empty());
    draw(cx, "pins-refactoring");
    run(cx, "refactorPreview.discard");
    run(cx, "search");
    for letter in ["w", "o", "r", "d"] {
        press(cx, letter);
    }
    wait_for!(|app: &Workbench, _: &App| app.found.results.rows().len() > 90);
    scroll(cx, List::Search, 30.);
    assert_eq!(pins(cx, List::Search).len(), 1);
    draw(cx, "pins-search");
    run(cx, "scm");
    wait_for!(|app: &Workbench, _: &App| app.changes.rows.len() > 45);
    scroll(cx, List::Changes, 20.);
    assert_eq!(pins(cx, List::Changes).len(), 4);
    draw(cx, "pins-changes");
    let (x, y) = line(cx, List::Changes, 0);
    click(cx, x + 90., y);
    assert_eq!(top(cx, List::Changes), 0.);
    assert!(view.read_with(cx, |app, _| app.changes.rows.len() > 45));
    // The commands of lists work here, too.
    press(cx, "cmd-left");
    assert_eq!(view.read_with(cx, |app, _| app.changes.rows.len()), 1);
    draw(cx, "pins-changes-closed");
    press(cx, "right");
    assert!(view.read_with(cx, |app, _| app.changes.rows.len() > 1));
    run(cx, "breadcrumbs.focusAndSelect");
    let crumbs = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| app.crumbs.list.as_ref().map(|list| list.len()))
    };
    for id in [
        "list.focusFirst",
        "list.expand",
        "list.focusDown",
        "list.expand",
    ] {
        run(cx, id);
    }
    assert_eq!(crumbs(cx), Some(62));
    scroll(cx, List::Crumbs, 10.);
    assert_eq!(pins(cx, List::Crumbs), [0, 1]);
    draw(cx, "pins-crumbs");
    let (x, y) = line(cx, List::Crumbs, 1);
    click(cx, x + 60., y);
    assert_eq!((crumbs(cx), top(cx, List::Crumbs)), (Some(62), 0.));
    println!(
        "Verified rows that stay at the top of the Explorer, an extension's tree, Outline, Problems, Comments, Refactor Preview, Search, changes and breadcrumbs, with clicks and keys, long rows and the text of a row."
    );
}
