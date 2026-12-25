//! The search field above every tree: what it marks and hides, its keys and
//! buttons, and letters that go to a row. Also Outline beside a comparison,
//! and symbols that are dragged out of it.
use super::*;
use crate::workbench::diff::many::{Entry, Opening, contents};
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, point,
};
use list_commands::List;
use source_control::{changes, git_fixture::run_at, graph};
use tree_find::{CLOSE, FIND, MATCH, MODE, TYPE};

const ANIMALS: &str = "src/animals.zoo";

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("finding")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    let write = |name: &str, text: &str| {
        let path = base.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(ANIMALS, "lion\n");
    run_at(&base, None, &["init", "--template=", "-b", "main"]);
    run_at(&base, None, &["config", "core.autocrlf", "false"]);
    let commit = |time: u64, message: &str| {
        run_at(&base, None, &["add", "--all"]);
        run_at(
            &base,
            Some(1_700_000_000 + time),
            &["commit", "-m", message],
        );
    };
    commit(0, "Add the lions");
    write(ANIMALS, "lion\ntiger\n");
    write("src/deep/otter.txt", "wet\n");
    commit(100, "Feed the otters");
    write(ANIMALS, "lion\ntiger\nzebra\n");
    write("src/plants.zoo", "oak\nfern\n");
    write("docs/notes.txt", "a lion and a tiger\n");
    commit(200, "Paint the fence");
    write("src/plants.zoo", "oak\nmoss\nfern\n");
    run_at(&base, None, &["add", "--all"]);
    write(ANIMALS, "lion\notter\ntiger\nzebra\n");
    write("src/deep/otter.txt", "dry\n");
    write("docs/notes.txt", "a lion and a tiger\nor two\n");
    write("lib/lions.txt", "new\n");
    let extension = root.with_file_name("finding-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"finding","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "languages":[{"id":"zoo","extensions":[".zoo"]}],
          "viewsContainers":{"activitybar":[{"id":"zoo","title":"Zoo","icon":"$(list-tree)"}]},
          "views":{"zoo":[{"id":"zoo.list","name":"Zoo"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { languages, window, workspace, DocumentSymbol, Location, Range, TreeItem, Uri } = require('vscode');
exports.activate = context => {
  const at = path => Uri.joinPath(workspace.workspaceFolders[0].uri, path);
  const rows = { animals: ['lion', 'otter', 'tiger'], plants: ['clematis', 'fern'] };
  const line = (doc, row) => doc.lineAt(row).range;
  context.subscriptions.push(window.createTreeView('zoo.list', { canSelectMany: true, treeDataProvider: {
    getChildren: name => name ? rows[name] : ['animals', 'notes', 'plants'],
    getTreeItem: name => {
      const item = new TreeItem(name === 'fern' ? { label: name, highlights: [[2, 4]] } : name, rows[name] ? 2 : 0);
      item.id = name;
      return item;
    },
  } }), languages.registerDocumentSymbolProvider({ language: 'zoo' }, {
    provideDocumentSymbols(doc) {
      const words = doc.getText().split('\n').slice(0, -1);
      const zoo = new DocumentSymbol('Zoo', '', 4, line(doc, 0).union(line(doc, words.length - 1)), line(doc, 0));
      zoo.children = words.map((word, row) => new DocumentSymbol(word, '', 12, line(doc, row), line(doc, row)));
      return [zoo];
    },
  }), languages.registerReferenceProvider({ language: 'zoo' }, {
    provideReferences: () => [
      new Location(at('src/animals.zoo'), new Range(0, 0, 0, 4)),
      new Location(at('src/animals.zoo'), new Range(2, 0, 2, 5)),
      new Location(at('docs/notes.txt'), new Range(0, 2, 0, 6)),
    ],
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

/// The rows of a tree, each with its first text.
fn names(app: &Workbench, list: List) -> Vec<String> {
    let rows = app.row_names(list).into_iter();
    rows.map(|names| names.into_iter().next().unwrap_or_default())
        .collect()
}

fn current(app: &Workbench, list: List) -> Option<String> {
    let at = app.lines(list).1?;
    names(app, list).into_iter().nth(at)
}

fn outline(app: &Workbench) -> Vec<String> {
    let name = |row: &outline::model::Row| app.outline.tree.item(row.item).symbol.name.clone();
    app.outline.rows.iter().map(name).collect()
}

fn symbols<'a>(words: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let words = words.into_iter();
    ["Zoo"]
        .into_iter()
        .chain(words)
        .map(str::to_owned)
        .collect()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..300 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
            draw(cx, "");
        }
    };
    let rows = |cx: &mut AsyncApp, list| view.read_with(cx, |app, _| names(app, list));
    let at = |cx: &mut AsyncApp, list| view.read_with(cx, |app, _| current(app, list));
    let stops = |cx: &mut AsyncApp, list| {
        view.read_with(cx, |app, _| {
            let all = names(app, list);
            let stops = app.stops(list).into_iter();
            stops.map(|row| all[row].clone()).collect::<Vec<_>>()
        })
    };
    // Where the keyboard is: in the field, in the tree, or elsewhere.
    let place = |cx: &mut AsyncApp, list: List| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let field = app.search_focused(list, w, cx);
                (field, app.focused_list(w) == Some(list))
            })
            .unwrap()
    };
    let holds = |cx: &mut AsyncApp, name: &str| {
        let context = view
            .downgrade()
            .update_in(cx, |app, w, cx| app.list_context(w, cx))
            .unwrap();
        context.contains(&(name, true))
    };
    let open = |cx: &mut AsyncApp, name: &str, line: usize| {
        let place = Some(Pos { line, character: 1 });
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&base.join(name), place, w, cx)
            })
            .unwrap();
        draw(cx, "");
    };
    let chosen = |cx: &mut AsyncApp, editor: &Entity<EditorState>| {
        editor.read_with(cx, |state, _| {
            let (range, _) = state.selections().remove(0);
            state.text().slice(range).to_string()
        })
    };

    // The tree of an extension: the first match, marks, and the way between
    // the matches. The field is a part of the list.
    let zoo = List::Tree(0);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.finding"));
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command", "id":"zoo.list.focus", "args":[]}));
    });
    wait_for!(|app: &Workbench, _: &App| app.trees.first().is_some_and(|t| t.0.rows.len() == 8));
    press(cx, &["down", "f3"]);
    assert_eq!(place(cx, zoo), (true, false));
    press(cx, &["t", "i"]);
    assert_eq!(stops(cx, zoo), ["tiger", "clematis"]);
    assert_eq!(at(cx, zoo).as_deref(), Some("tiger"));
    for name in ["listFocus", "listSupportsFind", "treeFindOpen"] {
        assert!(holds(cx, name), "{name}");
    }
    draw(cx, "tree-finding-extension");
    press(cx, &["enter"]);
    assert_eq!(place(cx, zoo), (false, true));
    press(cx, &["down"]);
    assert_eq!(at(cx, zoo).as_deref(), Some("clematis"));
    press(cx, &["alt-up"]);
    assert_eq!(at(cx, zoo).as_deref(), Some("plants"));
    press(cx, &["home"]);
    assert_eq!(at(cx, zoo).as_deref(), Some("tiger"));

    // Its buttons: only matches with the rows around them, and letters that
    // stand together.
    run(cx, MODE);
    assert_eq!(rows(cx, zoo), ["animals", "tiger", "plants", "clematis"]);
    draw(cx, "tree-finding-filter");
    // All rows are only the ones that can be seen.
    press(cx, &["cmd-a"]);
    wait_for!(|app: &Workbench, _: &App| {
        let tree = &app.trees[0].0;
        tree.selection.len() == 1 && tree.at().is_some_and(|row| tree.rows[row].label == "tiger")
    });
    press(cx, &["f3", "c", "l", "s"]);
    assert_eq!(rows(cx, zoo), ["plants", "clematis"]);
    run(cx, MATCH);
    assert_eq!(rows(cx, zoo), Vec::<String>::new());
    press(cx, &["f3", "f", "e", "r"]);
    assert_eq!(rows(cx, zoo), ["plants", "fern"]);
    draw(cx, "tree-finding-own-marks");
    press(cx, &["t"]);
    assert_eq!(rows(cx, zoo), Vec::<String>::new());
    draw(cx, "tree-finding-nothing");
    press(cx, &["escape"]);
    assert_eq!((rows(cx, zoo).len(), place(cx, zoo)), (8, (false, true)));
    assert!(!holds(cx, "treeFindOpen"));

    // The field opens with the text of the last time, and a letter replaces it.
    press(cx, &["home", "cmd-alt-f"]);
    let text = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            app.field_of(zoo).unwrap().read(cx).value().to_string()
        })
    };
    assert_eq!(text(cx), "fert");
    press(cx, &["l"]);
    assert_eq!(text(cx), "l");
    press(cx, &["down"]);
    assert_eq!(place(cx, zoo), (false, true));
    press(cx, &["escape"]);

    // Letters go to a row, or only after a command.
    press(cx, &["home", "o"]);
    assert_eq!(at(cx, zoo).as_deref(), Some("otter"));
    set(cx, "workbench.list.typeNavigationMode", json!("trigger"));
    let pause = Duration::from_millis(900);
    cx.background_executor().timer(pause).await;
    press(cx, &["p"]);
    assert_eq!(at(cx, zoo).as_deref(), Some("otter"));
    run(cx, TYPE);
    press(cx, &["p"]);
    assert_eq!(at(cx, zoo).as_deref(), Some("plants"));
    set(cx, "workbench.list.typeNavigationMode", json!("automatic"));

    // Changes: a file is found by its folder, too.
    press(cx, &["ctrl-shift-g"]);
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 5);
    run(cx, changes::NEXT_GROUP);
    assert_eq!(place(cx, List::Changes), (false, true));
    let all = rows(cx, List::Changes);
    run(cx, FIND);
    press(cx, &["d", "e", "e", "p"]);
    assert_eq!(stops(cx, List::Changes), ["otter.txt"]);
    assert_eq!(at(cx, List::Changes).as_deref(), Some("otter.txt"));
    assert_eq!(rows(cx, List::Changes), all);
    draw(cx, "tree-finding-changes");
    run(cx, MODE);
    assert_eq!(rows(cx, List::Changes), ["Changes", "otter.txt"]);
    run(cx, changes::TREE);
    let tree = rows(cx, List::Changes);
    assert!(tree.last().unwrap().ends_with("deep"), "{tree:?}");
    draw(cx, "tree-finding-changes-tree");
    run(cx, changes::LIST);
    run(cx, CLOSE);
    assert_eq!(rows(cx, List::Changes), all);

    // The graph, and a setting that changes a search at once.
    run(cx, graph::FOCUS);
    wait_for!(|app: &Workbench, _: &App| app.graph.rows.len() == 3);
    press(cx, &["f3", "f", "e"]);
    assert_eq!(
        stops(cx, List::Graph),
        ["Paint the fence", "Feed the otters"]
    );
    draw(cx, "tree-finding-graph");
    press(cx, &["e", "d"]);
    set(cx, "workbench.list.defaultFindMode", json!("filter"));
    assert_eq!(rows(cx, List::Graph), ["Feed the otters"]);
    set(cx, "workbench.list.defaultFindMode", json!("highlight"));
    assert_eq!(rows(cx, List::Graph).len(), 3);
    press(cx, &["escape"]);
    assert_eq!(place(cx, List::Graph), (false, true));

    // Timeline.
    open(cx, ANIMALS, 0);
    run(cx, "timeline.focus");
    wait_for!(|app: &Workbench, _: &App| {
        !app.timeline.loading() && names(app, List::Timeline).len() >= 3
    });
    let all = rows(cx, List::Timeline);
    assert!(
        all.ends_with(&["Feed the otters".into(), "Add the lions".into()]),
        "{all:?}"
    );
    press(cx, &["f3", "t", "h", "e", "space", "o", "t"]);
    assert_eq!(stops(cx, List::Timeline), ["Feed the otters"]);
    draw(cx, "tree-finding-timeline");
    press(cx, &["escape", "home", "a"]);
    assert_eq!(at(cx, List::Timeline).as_deref(), Some("Add the lions"));

    // The list of a breadcrumb, where Escape closes everything.
    run(cx, "breadcrumbs.focusAndSelect");
    wait_for!(|app: &Workbench, _: &App| app.crumbs.list.is_some());
    press(cx, &["f3", "t", "i"]);
    assert_eq!(stops(cx, List::Crumbs), ["tiger"]);
    assert_eq!(at(cx, List::Crumbs).as_deref(), Some("tiger"));
    draw(cx, "tree-finding-crumbs");
    press(cx, &["escape"]);
    view.read_with(cx, |app, _| assert!(app.crumbs.list.is_none()));

    // References: Escape closes the field first, then the view.
    open(cx, ANIMALS, 0);
    run(cx, "editor.action.referenceSearch.trigger");
    wait_for!(|app: &Workbench, _: &App| app.peek.is_some());
    let peek = List::References;
    press(cx, &["f3", "n", "o", "t"]);
    assert_eq!(stops(cx, peek), ["notes.txt"]);
    draw(cx, "tree-finding-references");
    run(cx, MODE);
    assert_eq!(rows(cx, peek), ["notes.txt"]);
    press(cx, &["escape"]);
    view.read_with(cx, |app, _| assert!(app.peek.is_some()));
    assert!(rows(cx, peek).len() > 2);
    press(cx, &["escape"]);
    view.read_with(cx, |app, _| assert!(app.peek.is_none()));

    // The files of several changes.
    let uri = |name: &str| String::from(url::Url::from_file_path(base.join(name)).unwrap());
    let entry = |name: &str| Entry {
        original: None,
        modified: Some(uri(name)),
        open: None,
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let opening = Opening {
                label: "Review".into(),
                address: Some("test:finding".into()),
                files: [ANIMALS, "docs/notes.txt", "lib/lions.txt"]
                    .map(entry)
                    .into(),
                ..Default::default()
            };
            app.show_multi_diff(opening, Default::default(), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.active_multi_diff().is_some_and(|page| !page.busy())
    });
    run(cx, contents::FOCUS);
    let files = view.read_with(cx, |app, _| {
        List::Listed(app.active_multi_diff().unwrap().id)
    });
    press(cx, &["f3", "l", "i"]);
    assert_eq!(stops(cx, files), ["lions.txt"]);
    run(cx, MODE);
    assert_eq!(rows(cx, files), ["lions.txt"]);
    draw(cx, "tree-finding-files");
    press(cx, &["escape"]);
    assert_eq!(rows(cx, files).len(), 3);
    run(cx, "close");

    // Outline beside a comparison has the symbols of the changed text, and
    // goes to them there.
    let compare = |cx: &mut AsyncApp, name: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let row = names(app, List::Changes);
                let row = row.iter().position(|row| row == name).unwrap();
                app.open_change_row(row, false, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    compare(cx, "plants.zoo");
    run(cx, outline::FOCUS);
    let plants = symbols(["oak", "moss", "fern"]);
    wait_for!(|app: &Workbench, _: &App| outline(app) == plants);
    // The comparison took the keyboard when it was ready.
    run(cx, outline::FOCUS);
    press(cx, &["end", "enter"]);
    draw(cx, "tree-finding-comparison");
    let modified = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let Some(Tab::Diff(diff, _)) = app.front_tab() else {
                panic!("the comparison is not in front");
            };
            app.modified_doc(diff).unwrap().editor.clone()
        })
    };
    let side = modified(cx);
    let line = side.read_with(cx, |state, _| Pos::at(state.text(), state.cursor()).line);
    assert_eq!(line, 2);
    view.read_with(cx, |app, _| assert_eq!(app.outline.selected(), Some(3)));
    compare(cx, "animals.zoo");
    let animals = symbols(["lion", "otter", "tiger", "zebra"]);
    wait_for!(|app: &Workbench, _: &App| outline(app) == animals);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let revision = app.outline.revision;
            app.open_symbol((revision, 3), true, false, w, cx);
        })
        .unwrap();
    draw(cx, "tree-finding-live-comparison");
    let side = modified(cx);
    assert_eq!(chosen(cx, &side), "tiger");
    run(cx, "workbench.action.closeAllEditors");

    // A symbol opens its file elsewhere, or becomes the path in a text.
    let mouse = |cx: &mut AsyncApp, event: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(event, cx);
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let moved = |cx: &mut AsyncApp, position: Point<Pixels>, pressed, modifiers| {
        let event = MouseMoveEvent {
            position,
            pressed_button: pressed,
            modifiers,
        };
        mouse(cx, PlatformInput::MouseMove(event));
    };
    let left = Some(MouseButton::Left);
    let none = Modifiers::none();
    let take = |cx: &mut AsyncApp, row: usize| {
        let from = view.read_with(cx, |app, _| {
            let handle = app.scroll_of(List::Outline).unwrap().0.borrow();
            let origin = handle.base_handle.bounds().origin;
            origin + point(px(70.), px(22. * row as f32 + 11.))
        });
        moved(cx, from, None, none);
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position: from,
            click_count: 1,
            ..Default::default()
        };
        mouse(cx, PlatformInput::MouseDown(down));
        moved(cx, from + point(px(6.), px(0.)), left, none);
        assert!(cx.update(|cx| cx.has_active_drag()));
    };
    let release = |cx: &mut AsyncApp, position: Point<Pixels>, modifiers| {
        let up = MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
        };
        mouse(cx, PlatformInput::MouseUp(up));
        assert!(!cx.update(|cx| cx.has_active_drag()));
    };
    let center = |cx: &mut AsyncApp, group: usize| {
        view.read_with(cx, |app, cx| {
            let ix = app.groups.selected(group).unwrap();
            let editor = app.tabs[ix].editor().unwrap().read(cx);
            editor.input_bounds().center()
        })
    };
    open(cx, "docs/notes.txt", 0);
    run(cx, "split");
    run(cx, "group.first");
    open(cx, ANIMALS, 0);
    run(cx, outline::FOCUS);
    wait_for!(|app: &Workbench, _: &App| outline(app) == animals);
    let to = center(cx, 1);
    take(cx, 3);
    moved(cx, to, left, none);
    draw(cx, "tree-finding-drag");
    release(cx, to, none);
    wait_for!(|app: &Workbench, _: &App| {
        let shown = app.groups.selected(1).map(|ix| &app.tabs[ix]);
        shown.is_some_and(|tab| {
            tab.view_key()
                .is_some_and(|key| key.ends_with("animals.zoo"))
        })
    });
    let editor = view.read_with(cx, |app, _| {
        let ix = app.groups.selected(1).unwrap();
        app.tabs[ix].editor().unwrap().clone()
    });
    assert_eq!(chosen(cx, &editor), "tiger");
    draw(cx, "tree-finding-dropped");

    // With Shift, the text gets the path of the file.
    run(cx, "close");
    run(cx, "group.first");
    run(cx, outline::FOCUS);
    wait_for!(|app: &Workbench, _: &App| outline(app) == animals);
    let shift = Modifiers::shift();
    take(cx, 3);
    moved(cx, to, left, shift);
    release(cx, to, shift);
    wait_for!(|app: &Workbench, _: &App| {
        let notes = app.text_at(&base.join("docs/notes.txt")).unwrap();
        notes.text.to_string().contains("animals.zoo") && !notes.text.to_string().contains('#')
    });
    draw(cx, "tree-finding-path");
    println!(
        "Verified the search field above the trees of extensions, changes, commits, Timeline, breadcrumbs, references and compared files, its keys and settings, letters that go to a row, and Outline beside comparisons with symbols that are dragged."
    );
}
