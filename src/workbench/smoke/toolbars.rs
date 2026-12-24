//! Buttons without a mouse: a header is one stop for Tab and has the arrow
//! keys, and the chosen row of a list has its buttons after the list.
use super::*;
use crate::workbench::source_control::{changes::Key, git_fixture::run as git};
use gpui::{AnyWindowHandle, AsyncApp, FocusHandle, KeyUpEvent, PlatformInput};
use menu_key_probe::opened;
use screen_reader_probe::read;
use toolbars::{ButtonAction, VIEW};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("toolbars");
    fs::create_dir(&base).unwrap();
    for name in ["one.txt", "two.txt"] {
        fs::write(base.join(name), "word\n").unwrap();
    }
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["add", "--all"]);
    git(&base, &["commit", "-m", "Start"]);
    fs::write(base.join("one.txt"), "word\nword two\n").unwrap();
    fs::write(base.join("two.txt"), "word\nand a word\n").unwrap();
    let extension = root.with_file_name("toolbars-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"tools","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
          "commands":[{"command":"nest.feed","title":"Feed","icon":"$(heart)"},
            {"command":"nest.free","title":"Set Free","icon":"$(trash)"}],
          "menus":{"view/item/context":[
            {"command":"nest.feed","when":"view == nest.list","group":"inline@1"},
            {"command":"nest.free","when":"view == nest.list","group":"inline@2"}]},
          "viewsContainers":{"activitybar":[{"id":"nest","title":"Nest","icon":"$(list-tree)"}]},
          "views":{"nest":[{"id":"nest.list","name":"Birds"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window, EventEmitter, TreeItem } = require('vscode');
exports.activate = context => {
  const changed = new EventEmitter();
  let birds = ['owl', 'robin', 'wren'];
  context.subscriptions.push(changed, window.createTreeView('nest.list', { treeDataProvider: {
    onDidChangeTreeData: changed.event,
    getChildren: () => birds,
    getTreeItem: name => Object.assign(new TreeItem(name), { id: name }),
  } }), commands.registerCommand('nest.feed', () => {}),
  commands.registerCommand('nest.free', name => {
    birds = birds.filter(bird => bird !== name);
    changed.fire();
  }));
};
",
    )
    .unwrap();
    Launch {
        files: vec![base.join("one.txt").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![extension],
    }
}

/// The button with the keyboard, and the one that tells its name.
type Here = (Option<String>, Option<String>);

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let update =
        |cx: &mut AsyncApp, run: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| run(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        // A button is pressed when the key comes up.
        let keystroke = view.read_with(cx, |_, cx| keystroke(name, cx));
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let here = |cx: &mut AsyncApp| -> Here {
        let app = view.downgrade();
        app.update_in(cx, |app, w, _| {
            let links = &app.parts.links;
            let text = |id: &SharedString| id.to_string();
            (
                links.focused(w).as_ref().map(text),
                links.bars.tip.as_ref().map(text),
            )
        })
        .unwrap()
    };
    let at = |id: &str| (Some(id.to_owned()), Some(id.to_owned()));
    let in_list = |cx: &mut AsyncApp, list: fn(&Workbench) -> FocusHandle| {
        let app = view.downgrade();
        app.update_in(cx, |app, w, _| list(app).is_focused(w))
            .unwrap()
    };

    // The header of the Explorer.
    let explorer = |app: &Workbench| app.explorer.focus.clone();
    update(cx, &|app, w, cx| {
        app.show_side(Sidebar::Explorer, w, cx);
        w.focus(&explorer(app), cx);
    });
    let buttons =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.parts.links.bars.ids("side-bar"));
    let mut steps = 0;
    while here(cx).0.is_none_or(|id| !buttons(cx).contains(&id)) {
        press(cx, "shift-tab");
        steps += 1;
        assert!(steps < 20, "Tab does not reach the header");
    }
    let all = buttons(cx);
    assert!(all.len() > 3, "{all:?}");
    let first = all.first().unwrap();
    let last = all.last().unwrap();
    assert_eq!(here(cx), at(first));
    for (name, id) in [
        ("left", last),
        ("right", first),
        ("end", last),
        ("home", first),
        ("right", &all[1]),
    ] {
        press(cx, name);
        assert_eq!(here(cx), at(id), "{name}");
    }
    draw(cx, "toolbars-header");
    // One step leaves all of them, and comes back to the same one.
    press(cx, "tab");
    assert!(here(cx).0.is_none_or(|id| !all.contains(&id)));
    press(cx, "shift-tab");
    assert_eq!(here(cx), at(&all[1]));

    // The menu of a button with the keyboard. A hidden one is no stop.
    let menu = |cx: &mut AsyncApp| {
        opened();
        press(cx, "shift-f10");
        opened().pop().map(|menu| menu.0).unwrap_or_default()
    };
    assert_eq!(all[1], "header-explorer.file");
    let lines = menu(cx);
    assert!(lines.contains("|Hide 'New File…'|"), "{lines}");
    let turn = ButtonAction::Toggle {
        menu: VIEW,
        name: "explorer.newFile".into(),
    };
    update(cx, &|app, w, cx| {
        app.button_action(&turn, w, cx);
        w.focus(&explorer(app), cx);
    });
    let rest = buttons(cx);
    assert!(
        rest.len() + 1 == all.len() && !rest.contains(&all[1]),
        "{rest:?}"
    );
    for _ in 0..20 {
        press(cx, "shift-tab");
        if here(cx).0.is_some_and(|id| rest.contains(&id)) {
            break;
        }
    }
    assert_eq!(here(cx), at(&rest[0]));
    press(cx, "right");
    assert_eq!(here(cx), at(&all[2]));
    update(cx, &|app, w, cx| app.button_action(&turn, w, cx));
    assert_eq!(buttons(cx), all);

    // The title bar, and what is above an editor.
    for (row, from, to, title) in [
        ("layout", "header-sidebar", "header-panel", "Toggle Panel"),
        (
            "editor-0",
            "group-0-new",
            "group-0-split",
            "Split Editor Right",
        ),
    ] {
        let ids = view.read_with(cx, |app, _| app.parts.links.bars.ids(row));
        assert!(ids.iter().any(|id| id == from), "{row}: {ids:?}");
        update(cx, &|app, w, cx| {
            let focus = app.parts.links.focus(from.into(), cx);
            w.focus(&focus, cx);
        });
        press(cx, "right");
        assert_eq!(here(cx), at(to));
        let lines = menu(cx);
        assert!(lines.contains(&format!("|Hide '{title}'|")), "{lines}");
    }

    // Results of a search.
    let found = |app: &Workbench| app.found.focus.clone();
    update(cx, &|app, w, cx| {
        app.show_side(Sidebar::Search, w, cx);
        app.search.replacing = true;
        let query = app.search.query.clone();
        query.update(cx, |input, cx| input.set_value("word", w, cx));
        app.run_search(cx);
    });
    let hits = |app: &Workbench| app.search.matches.len();
    wait_for!(|app: &Workbench, _: &App| !app.search.searching && hits(app) == 4);
    update(cx, &|app, w, cx| w.focus(&found(app), cx));
    press(cx, "home");
    press(cx, "down");
    press(cx, "tab");
    let [replace, dismiss] = ["replace", "remove"].map(|name| {
        let ids = view.read_with(cx, |app, _| app.parts.links.bars.ids("search-row"));
        let mut ids = ids
            .into_iter()
            .filter(|id| id.to_lowercase().contains(name));
        ids.next().unwrap_or_else(|| panic!("no {name}"))
    });
    assert_eq!(here(cx), at(&replace));
    press(cx, "right");
    assert_eq!(here(cx), at(&dismiss));
    draw(cx, "toolbars-search");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| hits(app) == 3);
    draw(cx, "");
    assert!(in_list(cx, found));
    // The next row starts at the button that was used last. Keys that are not
    // for the buttons are for the list.
    press(cx, "tab");
    assert_eq!(here(cx), at(&dismiss));
    press(cx, "up");
    assert!(in_list(cx, found) && here(cx) == (None, None));
    press(cx, "tab");
    assert_eq!(here(cx), at(&dismiss));
    press(cx, "escape");
    assert!(in_list(cx, found), "{:?}", here(cx));

    // Changes of Git.
    let changes = |app: &Workbench| app.changes.focus.clone();
    update(cx, &|app, w, cx| {
        app.show_side(Sidebar::Git, w, cx);
        app.refresh_git(cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 2);
    update(cx, &|app, w, cx| w.focus(&changes(app), cx));
    press(cx, "end");
    let file = |app: &Workbench| matches!(app.changes.selected, Some(Key::File(..)));
    assert!(view.read_with(cx, |app, _| file(app)));
    press(cx, "tab");
    assert_eq!(here(cx), at("change-open"));
    press(cx, "end");
    assert_eq!(here(cx), at("change-index"));
    draw(cx, "toolbars-changes");
    press(cx, "enter");
    let staged = |app: &Workbench| {
        let changes = app.git.changes.iter().filter(|change| change.staged);
        app.git_update.is_none().then(|| changes.count())
    };
    wait_for!(|app: &Workbench, _: &App| staged(app) == Some(1));

    // The row is gone, and the list has the keyboard.
    draw(cx, "");
    draw(cx, "");
    assert!(in_list(cx, changes), "{:?}", here(cx));
    // It went on to the file in the editor. Its button needs another Tab.
    assert!(view.read_with(cx, |app, _| {
        matches!(&app.changes.selected, Some(Key::File(_, path)) if path.ends_with("one.txt"))
    }));
    press(cx, "tab");
    assert_eq!(here(cx), at("change-index"));

    // The rows of an extension, and what a screen reader finds.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.tools"));
    update(cx, &|app, _, _| app.execute("nest.list.focus"));
    let birds = |app: &Workbench| -> Vec<String> {
        let tree = app.trees.iter().find(|(tree, _)| tree.id == "nest.list");
        let rows = tree.into_iter().flat_map(|(tree, _)| &tree.rows);
        rows.map(|row| row.label.clone()).collect()
    };
    wait_for!(|app: &Workbench, _: &App| birds(app) == ["owl", "robin", "wren"]);
    press(cx, "down");
    press(cx, "down");
    wait_for!(|app: &Workbench, _: &App| {
        app.trees.iter().any(|(tree, _)| tree.at() == Some(1))
    });
    draw(cx, "");
    press(cx, "tab");
    assert_eq!(here(cx), at("tree-nest.list-0"));
    press(cx, "right");
    let tree = read(view, cx, &draw).await;
    tree.find("Toolbar", "Nest: Birds actions");
    assert_eq!(tree.row().0, "Set Free");
    draw(cx, "toolbars-tree");
    press(cx, "space");
    wait_for!(|app: &Workbench, _: &App| birds(app) == ["owl", "wren"]);
    println!(
        "Verified one stop for Tab in a header, its arrow keys, names and menus without hidden buttons, the title bar, an editor, and the buttons of rows in Search, Source Control and a tree of an extension."
    );
}
