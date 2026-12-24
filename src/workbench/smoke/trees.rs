//! How far the rows of trees go in and the lines beside them, the columns of
//! the problems, and the commands for hovers and preferred ways to paste.
use super::*;
use crate::workbench::{problems, settings::preferred};
use gpui::{AsyncApp, Modifiers, point};
use list_commands::List;

const INDENT: &str = "workbench.tree.indent";
const GUIDES: &str = "workbench.tree.renderIndentGuides";

pub(super) fn launch(root: &Path) -> Launch {
    let profile = root.with_file_name("trees-profile");
    fs::create_dir_all(&profile).unwrap();
    let mine = "{\n  // Mine\n  \"editor.tabSize\": 2\n}\n";
    fs::write(profile.join("settings.json"), mine).unwrap();
    crate::workbench::settings::probe::PROFILE
        .set(profile)
        .unwrap();
    let base = root.with_file_name("trees");
    let leaves = base.join("forest/oak/leaves");
    fs::create_dir_all(&leaves).unwrap();
    for number in 10..18 {
        fs::write(leaves.join(format!("leaf{number}.txt")), "green\n").unwrap();
    }
    for name in ["forest/oak/acorn.txt", "forest/pine.txt", "notes.txt"] {
        fs::write(base.join(name), "word\n").unwrap();
    }
    fs::create_dir(base.join(".vscode")).unwrap();
    let settings = r#"{"explorer.autoReveal":false,"explorer.compactFolders":false,
        "workbench.tree.expandMode":"doubleClick"}"#;
    fs::write(base.join(".vscode/settings.json"), settings).unwrap();
    let extension = root.with_file_name("trees-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"woods","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "viewsContainers":{"activitybar":[{"id":"woods","title":"Woods","icon":"$(list-tree)"}]},
          "views":{"woods":[{"id":"woods.list","name":"Woods"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { languages, tests, window, workspace, Diagnostic, DiagnosticRelatedInformation, Hover, Location, Range, TreeItem, Uri } = require('vscode');
exports.activate = context => {
  const at = path => Uri.joinPath(workspace.workspaceFolders[0].uri, path);
  const rows = { trunk: ['branch', 'bark'], branch: ['twig', 'bud'], twig: ['leaf', 'thorn'], root: ['hair'] };
  context.subscriptions.push(window.createTreeView('woods.list', { treeDataProvider: {
    getChildren: name => name ? rows[name] : ['trunk', 'root'],
    getTreeItem: name => Object.assign(new TreeItem(name, rows[name] ? 2 : 0), { id: name }),
  } }), languages.registerHoverProvider({ pattern: '**/notes.txt' }, { provideHover: () => new Hover('About a word') }));
  const found = languages.createDiagnosticCollection('woods');
  const mark = (text, code) => Object.assign(new Diagnostic(new Range(0, 0, 0, 4), text), { source: 'woods', code });
  const long = mark('This is wrong\nand this too', 'W1');
  long.relatedInformation = [new DiagnosticRelatedInformation(new Location(at('forest/pine.txt'), new Range(0, 0, 0, 1)), 'As it is here')];
  found.set(at('notes.txt'), [long, mark('Another mistake', 'W2')]);
  const suite = tests.createTestController('woods', 'Woods');
  const outer = suite.createTestItem('outer', 'Outer');
  const inner = suite.createTestItem('inner', 'Inner');
  suite.items.add(outer);
  outer.children.add(inner);
  outer.children.add(suite.createTestItem('last', 'Last test'));
  for (let i = 1; i <= 60; i++) inner.children.add(suite.createTestItem('t' + i, 'Test ' + i));
  context.subscriptions.push(found, suite);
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
    // `row` counts from the top of the visible part.
    let click_row = |cx: &mut AsyncApp, list: List, row: f32, height: f32, x: f32| {
        let origin = view.read_with(cx, |app, _| {
            let handle = app.scroll_of(list).unwrap().0.borrow();
            handle.base_handle.bounds().origin
        });
        let y = f32::from(origin.y) + (row + 0.5) * height;
        click(cx, f32::from(origin.x) + x, y, 1, Modifiers::none());
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded("fixture.woods") && app.problems.len() == 2
    });

    // Explorer: .vscode, forest, oak, leaves with its files, acorn, pine, notes.
    let files = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.workspace.rows().len());
    press(cx, "cmd-shift-e");
    run(cx, "list.focusFirst");
    for _ in 0..3 {
        run(cx, "list.focusDown");
        run(cx, "list.expand");
    }
    assert_eq!(files(cx), 15);
    draw(cx, "trees-lines");
    // With 40 pixels for each folder, the arrow of the third one is there.
    set(cx, INDENT, json!(40));
    set(cx, GUIDES, json!("always"));
    let row = view.read_with(cx, |app, _| {
        let mut rows = app.workspace.rows().iter();
        rows.position(|row| row.path.ends_with("leaves")).unwrap() as f32
    });
    click_row(cx, List::Files, row, 22., 38.);
    assert_eq!(files(cx), 15);
    let depth = view.read_with(cx, |app, _| app.workspace.rows()[row as usize].depth);
    let arrow = 18. + 40. * depth as f32;
    click_row(cx, List::Files, row, 22., arrow);
    assert_eq!(files(cx), 7);
    click_row(cx, List::Files, row, 22., arrow);
    assert_eq!(files(cx), 15);
    draw(cx, "trees-wide");
    set(cx, GUIDES, json!("none"));
    set(cx, INDENT, json!(16));
    draw(cx, "trees-plain");

    // The text of a row for the keyboard.
    run(cx, list_extras::HOVER_ANY);
    assert!(view.read_with(cx, |app, _| app.lists.hovers()));
    press(cx, "escape");
    assert!(!view.read_with(cx, |app, _| app.lists.hovers()));

    // The tree of an extension.
    set(cx, GUIDES, json!("always"));
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command", "id":"woods.list.focus", "args":[]}));
    });
    wait_for!(|app: &Workbench, _: &App| app.trees.first().is_some_and(|t| t.0.rows.len() == 9));
    click_row(cx, List::Tree(0), 2., 22., 90.);
    wait_for!(|app: &Workbench, _: &App| app.trees[0].0.at() == Some(2));
    draw(cx, "trees-extension");
    // The pointer is still over the tree.
    set(cx, GUIDES, json!("onHover"));
    draw(cx, "trees-pointer");
    set(cx, GUIDES, json!("always"));

    // Suites stay at the top of the tests in them.
    run(cx, "workbench.view.testing");
    let tests = |app: &Workbench| app.testing.items.len();
    wait_for!(|app: &Workbench, _: &App| !app.testing.items.is_empty());
    for (row, count) in [(0, 2), (1, 4), (2, 64)] {
        if view.read_with(cx, |app, _| tests(app) < count) {
            view.update(cx, |app, cx| {
                let id = app.testing.items[row].id.clone();
                app.test_action("toggle", Some(&id), cx);
            });
        }
        wait_for!(|app: &Workbench, _: &App| tests(app) == count);
    }
    let pins =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.lists.pins.rows(List::Tests).to_vec());
    let scroll = |cx: &mut AsyncApp, rows: f32| {
        view.update(cx, |app, cx| {
            let handle = app.test_tree.scroll.0.borrow();
            let offset = point(px(0.), px(-24. * rows));
            handle.base_handle.set_offset(offset);
            cx.notify();
        });
        draw(cx, "");
    };
    draw(cx, "trees-tests");
    scroll(cx, 20.);
    assert_eq!(pins(cx), [0, 1, 2]);
    draw(cx, "trees-tests-pinned");
    // A click goes to the suite, and its arrow closes it.
    click_row(cx, List::Tests, 1., 24., 90.);
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.test_tree.selected,
            Some(app.testing.items[1].id.clone())
        );
        assert_eq!(tests(app), 64);
    });
    assert!(pins(cx).is_empty() || pins(cx) == [0]);
    scroll(cx, 20.);
    click_row(cx, List::Tests, 2., 24., 4. + 2. * 16. + 7.);
    wait_for!(|app: &Workbench, _: &App| tests(app) == 4);

    // Problems, and the columns of their table.
    set(cx, INDENT, json!(24));
    run(cx, problems::FOCUS);
    run(cx, "list.focusFirst");
    draw(cx, "trees-problems");
    run(cx, problems::columns::RESIZE);
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));
    run(cx, problems::TABLE);
    run(cx, problems::FOCUS);
    run(cx, problems::columns::RESIZE);
    let labels = view.read_with(cx, |app, _| {
        let Some(Picker::Extension { items, .. }) = &app.picker else {
            panic!("No list of columns");
        };
        let items = items.as_ref().unwrap().iter();
        items.map(|item| item.label.clone()).collect::<Vec<_>>()
    });
    assert_eq!(labels, ["Code", "Message", "File", "Source"]);
    press(cx, "down");
    press(cx, "down");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        matches!(&app.picker, Some(Picker::Extension { items: None, .. }))
    });
    let type_text = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.query
                    .update(cx, |query, cx| query.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    type_text(cx, "400");
    draw(cx, "trees-column");
    press(cx, "enter");
    view.read_with(cx, |app, _| assert!(app.picker.is_some()));
    type_text(cx, "60");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.problem_view.widths[3] == Some(0.6));
    draw(cx, "trees-columns");
    // They come back with the window.
    let saved = view.read_with(cx, |app, _| {
        serde_json::to_value(app.problem_memory()).unwrap()
    });
    for (memory, width) in [(json!({}), None), (saved, Some(0.6))] {
        let memory: problems::Memory = serde_json::from_value(memory).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.recall_problems(memory, w, cx);
                assert_eq!(app.problem_view.widths[3], width);
            })
            .unwrap();
    }

    // The same command shows the hover of the editor.
    let notes = view.read_with(cx, |app, _| app.workspace.root.join("notes.txt"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&notes, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.code_actions.features.editor_has_hover_provider);
    run(cx, list_extras::HOVER_ANY);
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_some());
    draw(cx, "trees-hover");

    // The lists of preferred ways to drop and to paste get a place in the file.
    for (id, name) in [
        (preferred::DROP_ACTION, preferred::DROP),
        (preferred::PASTE_ACTION, preferred::PASTE),
    ] {
        run(cx, id);
        wait_for!(|app: &Workbench, _: &App| {
            let doc = app.tabs.get(app.active).and_then(Tab::doc);
            doc.is_some_and(|doc| doc.text.contains(name))
        });
        view.read_with(cx, |app, cx| {
            let tab = &app.tabs[app.active];
            assert!(tab.dirty());
            let state = tab.editor().unwrap().read(cx);
            let before = state.text().slice(0..state.cursor()).to_string();
            assert!(before.ends_with(&format!("\"{name}\": [")), "{before}");
            assert!(before.contains("// Mine"));
        });
    }
    draw(cx, "trees-preferred");
    println!(
        "Verified the indent of trees and the lines beside their rows, suites at the top of the tests, columns of problems, one command for hovers and the lists of preferred drops and pastes."
    );
}
