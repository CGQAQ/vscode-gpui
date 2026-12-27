//! Context menus with the Menu key and Shift+F10. The menus are real windows
//! of the system, so this only takes down where they would open.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp, Pixels, PlatformInput, Point, ScrollStrategy, point};
use source_control::changes::Key;
use std::sync::Mutex;

static OPENED: Mutex<Vec<(String, Point<Pixels>)>> = Mutex::new(Vec::new());

thread_local! {
    /// What can be chosen in the menu that came last.
    static ITEMS: std::cell::RefCell<Vec<(String, Box<dyn gpui::Action>)>> = Default::default();
}

pub(in crate::workbench) fn keep_items(menu: &NativeMenu) {
    ITEMS.set(menu.choices());
}

/// The items of the menu that came last. They are gone afterwards.
pub(in crate::workbench) fn items() -> Vec<(String, Box<dyn gpui::Action>)> {
    ITEMS.take()
}

/// Whether a menu must not open, because this check asks for it.
pub(in crate::workbench) fn keeps(about: &str, at: Point<Pixels>) -> bool {
    let probes = [
        "ACCOUNTS",
        "ARRIVALS",
        "DEBUG_MENUS",
        "EVERY_MENU",
        "HIDDEN_BUTTONS",
        "KEY_MENUS",
        "MENU_KEY",
        "MENU_PLACES",
        "REACH",
        "REACH_BARS",
        "REACH_NOTEBOOK",
        "REMOTE_EXPLORER",
        "ROW_BUTTONS",
        "SETTINGS_PAGE",
        "SHORTCUTS_PAGE",
        "STICKY",
        "TAB_KEYS",
        "TOOLBARS",
        "VIEW_KEYS",
    ];
    let is_set = |name| std::env::var_os(format!("CODE_GPUI_{name}_PROBE")).is_some();
    let active = probes.into_iter().any(is_set);
    if active {
        OPENED.lock().unwrap().push((about.to_owned(), at));
    }
    active
}

/// The menus since this was asked the last time.
pub(in crate::workbench) fn opened() -> Vec<(String, Point<Pixels>)> {
    std::mem::take(&mut *OPENED.lock().unwrap())
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("menus");
    fs::create_dir_all(&base).unwrap();
    for ix in 0..60 {
        fs::write(
            base.join(format!("file{ix:02}.txt")),
            "one\ntwo\n".repeat(150),
        )
        .unwrap();
    }
    let other = root.with_file_name("other");
    fs::create_dir_all(&other).unwrap();
    for folder in [&base, &other] {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(folder)
            .args(["init", "--template=", "-b", "main"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    // Menus with items of an extension open after its answer.
    let extension = root.with_file_name("menu-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"menus","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
            "commands":[{"command":"menus.look","title":"Look at It"}],
            "views":{"explorer":[{"id":"menus.tree","name":"Branches"}]},
            "menus":{"explorer/context":[{"command":"menus.look"}],
                "view/item/context":[{"command":"menus.look"}],
                "openEditors/context":[{"command":"menus.look"}]}}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        "const { commands, languages, window, Diagnostic, Range, TreeItem, Uri, workspace } = require('vscode');
exports.activate = context => {
  const problems = languages.createDiagnosticCollection('menus');
  const file = Uri.joinPath(workspace.workspaceFolders[0].uri, 'file00.txt');
  problems.set(file, [0, 1].map(line => new Diagnostic(new Range(line, 0, line, 3), 'Problem ' + line)));
  context.subscriptions.push(problems, commands.registerCommand('menus.look', () => {}),
    window.registerTreeDataProvider('menus.tree', {
      getChildren: item => item ? [] : ['oak', 'elm'],
      getTreeItem: name => new TreeItem(name),
    }));
};
",
    )
    .unwrap();
    let files = [0, 1].map(|ix| base.join(format!("file0{ix}.txt")).into());
    Launch {
        project: workspace::Project::open(vec![base, other]).unwrap(),
        disable_extensions: false,
        files: files.into(),
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    async fn rest(cx: &mut AsyncApp, time: u64) {
        let time = Duration::from_millis(time);
        cx.background_executor().timer(time).await;
    }
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    // A key without a text. One that is made up has its name as a text.
    let press = |cx: &mut AsyncApp, name: &'static str| {
        draw(cx, "");
        let event = KeyDownEvent {
            keystroke: Keystroke::parse(name).unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(PlatformInput::KeyDown(event), cx);
            })
            .unwrap();
    };
    /// The only menu that opens, after a key.
    macro_rules! menu {
        ($key:expr) => {{
            press(cx, $key);
            for _ in 0..100 {
                draw(cx, "");
                if !OPENED.lock().unwrap().is_empty() {
                    break;
                }
                rest(cx, 20).await;
            }
            let mut opened = opened();
            assert_eq!(opened.len(), 1, "{opened:?}");
            opened.pop().unwrap()
        }};
    }
    let update =
        |cx: &mut AsyncApp, run: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| run(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let editor = |app: &Workbench| app.tabs[app.active].editor().unwrap().clone();
    // Below the cursor.
    let caret = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let editor = editor(app);
            let state = editor.read(cx);
            let at = state.cursor();
            let bounds = state.range_to_bounds(&(at..at)).unwrap();
            point(bounds.left(), bounds.top() + state.line_height().unwrap())
        })
    };
    let near = |one: Point<Pixels>, other: Point<Pixels>| {
        let gap = one - other;
        assert!(
            gap.x.abs() < px(2.) && gap.y.abs() < px(3.),
            "{one:?} {other:?}"
        );
    };

    // The text at the cursor.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.menus") && app.tabs.len() == 2);
    update(cx, &|app, w, cx| {
        app.focus_editor(w, cx);
        let editor = editor(app);
        editor.update(cx, |state, cx| {
            state.set_selections(vec![(10..10, false)], cx)
        });
    });
    for name in ["shift-f10", "menu"] {
        let (about, at) = menu!(name);
        assert_eq!(about, "editor");
        near(at, caret(cx));
    }
    // The cursor is out of sight, and the text goes back to it.
    update(cx, &|app, _, cx| {
        editor(app).update(cx, |state, cx| state.set_scroll_y_f64(-3000., cx));
    });
    let (_, at) = menu!("menu");
    assert!(at.y > px(30.) && at.y < px(730.), "{at:?}");
    near(at, caret(cx));
    view.update(cx, |app, cx| {
        app.write_preference(false, "editor.contextmenu", json!(false), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    press(cx, "menu");
    press(cx, "shift-f10");
    rest(cx, 300).await;
    draw(cx, "");
    assert!(OPENED.lock().unwrap().is_empty());

    // A file, first without one, then in and out of sight.
    update(cx, &|app, w, cx| {
        app.show_side(Sidebar::Explorer, w, cx);
        app.explorer.selection.single(None);
        w.focus(&app.explorer.focus, cx);
    });
    let base = view.read_with(cx, |app, _| app.workspace.root.clone());
    let (about, _) = menu!("menu");
    assert_eq!(Path::new(&about), base);
    let pointer = view
        .downgrade()
        .update_in(cx, |_, w, _| w.mouse_position())
        .unwrap();
    for (name, with) in [("file03.txt", "menu"), ("file55.txt", "shift-f10")] {
        let path = base.join(name);
        update(cx, &|app, w, cx| {
            app.explorer.selection.single(Some(path.clone()));
            w.focus(&app.explorer.focus, cx);
            cx.notify();
        });
        let (about, at) = menu!(with);
        assert_eq!(Path::new(&about), path);
        view.read_with(cx, |app, _| {
            let state = app.tree_scroll.0.borrow();
            let list = state.base_handle.bounds();
            let row = app.workspace.position(&path).unwrap() as f32;
            let height =
                state.last_item_size.unwrap().contents.height / app.workspace.rows().len() as f32;
            let top = list.top() + state.base_handle.offset().y + height * row;
            assert!(
                list.contains(&at) && at.y > top && at.y < top + height,
                "{at:?} {top:?}"
            );
            assert_eq!(app.explorer.selection.cursor.as_ref(), Some(&path));
        });
    }
    draw(cx, "menu-key-file");
    let after = view
        .downgrade()
        .update_in(cx, |_, w, _| w.mouse_position())
        .unwrap();
    assert_eq!(pointer, after);

    // An open editor.
    update(cx, &|app, w, cx| {
        app.explorer.selection.single(None);
        app.tree_scroll.scroll_to_item(0, ScrollStrategy::Top);
        if !app.section_open(explorer::sections::Section::OpenEditors) {
            app.command(&Cmd(open_editors::FOCUS), w, cx);
        }
        let row = app.open_editor_rows()[1];
        app.open_editors.selected = Some(app.row_key(row));
        w.focus(&app.open_editors.focus, cx);
        cx.notify();
    });
    let (about, _) = menu!("menu");
    assert_eq!(about, "file01.txt");

    // A change that Git shows far below.
    update(cx, &|app, w, cx| app.show_side(Sidebar::Git, w, cx));
    wait_for!(|app: &Workbench, _: &App| app.all_repositories().len() == 2);
    wait_for!(|app: &Workbench, _: &App| app.changes.rows.len() > 50);
    draw(cx, "");
    // The other repository comes below all of its changes.
    update(cx, &|app, w, cx| {
        let far = base.join("file59.txt");
        let mut rows = app.changes.rows.iter();
        let row = rows.position(|row| matches!(&row.key, Key::File(_, path) if *path == far));
        app.changes.select(row.unwrap());
        w.focus(&app.changes.focus, cx);
        cx.notify();
    });
    draw(cx, "");
    let (about, at) = menu!("shift-f10");
    assert!(about.contains("file59.txt"), "{about}");
    view.read_with(cx, |app, _| {
        let list = app.changes.scroll.0.borrow().base_handle.bounds();
        assert!(list.contains(&at));
    });
    draw(cx, "menu-key-change");
    // The second of two repositories.
    let place = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let repos = app.all_repositories();
            app.repositories.at = Some(repos[1].id);
            w.focus(&app.repositories.focus, cx);
            cx.notify();
            app.repositories.scroll.0.borrow().base_handle.bounds()
        })
        .unwrap();
    let (about, at) = menu!("menu");
    assert_eq!(about, "other");
    assert!(place.contains(&at), "{at:?} {place:?}");
    draw(cx, "menu-key-repository");

    // Results, problems and the tree of an extension.
    let inside = |cx: &mut AsyncApp,
                  scroll: fn(&Workbench) -> &gpui::UniformListScrollHandle,
                  row: f32,
                  at: Point<Pixels>| {
        view.read_with(cx, |app, _| {
            let state = scroll(app).0.borrow();
            let list = state.base_handle.bounds();
            let top = list.top() + state.base_handle.offset().y + px(22. * row);
            assert!(
                list.contains(&at) && at.y > top && at.y < top + px(22.),
                "{at:?} {top:?}"
            );
        });
    };
    update(cx, &|app, w, cx| {
        app.show_side(Sidebar::Search, w, cx);
        let query = app.search.query.clone();
        query.update(cx, |query, cx| query.set_value("one", w, cx));
        app.run_search(cx);
        w.focus(&app.found.focus, cx);
    });
    wait_for!(
        |app: &Workbench, _: &App| !app.search.searching && app.found.results.rows().len() > 100
    );
    key(cx, "down");
    key(cx, "down");
    let (about, at) = menu!("menu");
    assert_eq!(about, "search");
    inside(cx, |app| &app.found.scroll, 1., at);

    update(cx, &|app, w, cx| app.command(&Cmd(problems::FOCUS), w, cx));
    wait_for!(|app: &Workbench, _: &App| app.problem_view.tree.rows.len() == 3);
    key(cx, "end");
    let (about, at) = menu!("menu");
    assert_eq!(about, "problem");
    inside(cx, |app| &app.problem_view.scroll, 2., at);
    draw(cx, "menu-key-problem");

    view.read_with(cx, |app, _| app.execute("menus.tree.focus"));
    wait_for!(|app: &Workbench, _: &App| app.trees.first().is_some_and(|t| t.0.rows.len() == 2));
    draw(cx, "");
    key(cx, "down");
    key(cx, "down");
    let (about, at) = menu!("shift-f10");
    assert_eq!(about, "tree");
    inside(cx, |app| &app.trees[0].1, 1., at);
    draw(cx, "menu-key-tree");
    println!(
        "Verified the context menu by keyboard at the cursor, on files, open editors, changes, repositories, results, problems and trees of extensions."
    );
}
