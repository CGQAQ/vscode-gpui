//! Everything that a click uses can be used without a mouse: the headers of
//! views, and the buttons of rows in the Refactor Preview, a call hierarchy,
//! the graph, Test Coverage and the Extensions view.
use super::*;
use crate::workbench::{
    gallery::shelves::Shelf, source_control::git_fixture::run as git, view_locations::Inner,
};
use gpui::{AnyWindowHandle, AsyncApp, FocusHandle, KeyUpEvent, PlatformInput};
use screen_reader_probe::read;
use std::collections::HashMap;

/// Rows of lists and the like. Arrow keys choose them.
const ROWS: [&str; 9] = [
    "TreeItem",
    "ListItem",
    "ListBoxOption",
    "MenuItem",
    "MenuItemCheckBox",
    "MenuItemRadio",
    "Tab",
    "Row",
    "Cell",
];

/// The space beside rows only takes the selection away.
const SPACES: [&str; 3] = ["Tree", "List", "TabList"];

/// Parts with keys of their own, which don't need a stop for each button.
/// Space changes the box of a chosen row.
const OWN_KEYS: [&str; 4] = ["activity-bar", "status-bar", "crumb", "refactor-check"];

fn has(node: &Value, action: &str) -> bool {
    let actions = node["aria"]["on_action"].as_array();
    actions.is_some_and(|all| all.iter().any(|one| one == action))
}

/// What reacts to a click in the window and never gets the keyboard. Rows of
/// lists don't count, and neither do buttons in rows that are not chosen.
pub(super) fn unreached(w: &Window) -> Vec<String> {
    let tree: Value = serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap();
    let nodes = tree["nodes"].as_object().unwrap();
    let mut parents = HashMap::new();
    for (id, node) in nodes {
        for child in node["children"].as_array().into_iter().flatten() {
            parents.insert(child.as_str().unwrap(), id.as_str());
        }
    }
    let role = |node: &Value| node["aria"]["role"].as_str().unwrap().to_owned();
    let words = |node: &Value| {
        let label = node["aria"]["label"].as_str().unwrap_or("-");
        format!("{} {label:?} {}", role(node), node["element_id"])
    };
    let clicks = nodes.iter().filter(|(_, node)| has(node, "Click"));
    let missing = clicks.filter_map(|(id, node)| {
        let above = std::iter::successors(parents.get(id.as_str()), |id| parents.get(**id));
        let above: Vec<_> = above.map(|id| &nodes[*id]).collect();
        let is_row = |node: &Value| ROWS.contains(&&*role(node));
        let own_keys = |node: &Value| {
            let id = node["element_id"].as_str().unwrap_or_default();
            OWN_KEYS
                .iter()
                .any(|part| id.contains(&format!("\"{part}\"")))
        };
        // Tab stops at one of the tabs beside each other.
        let beside = || {
            let all = above.first().and_then(|list| list["children"].as_array());
            let mut all = all.into_iter().flatten().filter_map(Value::as_str);
            all.any(|id| role(&nodes[id]) == role(node) && has(&nodes[id], "Focus"))
        };
        let kept = match is_row(node) {
            true => above.iter().any(|node| has(node, "Focus")) || beside(),
            false => {
                let row = above.iter().find(|node| is_row(node));
                row.is_some_and(|row| row["aria"]["selected"] != true)
            }
        };
        let kept = kept
            || SPACES.contains(&&*role(node))
            || own_keys(node)
            || above.iter().any(|node| own_keys(node));
        (!has(node, "Focus") && !kept).then(|| {
            let above = above.iter().filter(|node| role(node) != "Window").take(3);
            let above: Vec<_> = above.map(|node| words(node)).collect();
            format!("{} in {}", words(node), above.join(" < "))
        })
    });
    missing.collect()
}

/// Collects them in a file, for people who look for such places.
pub(super) fn collect(w: &Window) {
    static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let Some(file) = std::env::var_os("CODE_GPUI_SMOKE_REACH") else {
        return;
    };
    if !w.is_a11y_active() {
        return;
    }
    let mut seen = SEEN.lock().unwrap();
    for line in unreached(w) {
        if !seen.contains(&line) {
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&file)
                .unwrap();
            std::io::Write::write_all(&mut file, format!("{line}\n").as_bytes()).unwrap();
            seen.push(line);
        }
    }
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("reach");
    coverage_view_probe::files(&base);
    fs::write(base.join("main.txt"), "let word = one;\nuse(word);\n").unwrap();
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["add", "--all"]);
    git(&base, &["commit", "-m", "Start"]);
    let extension = root.with_file_name("reach-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"reach","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { languages, CallHierarchyIncomingCall: Incoming, CallHierarchyItem: Item,
  CallHierarchyOutgoingCall: Outgoing, Range, SymbolKind, WorkspaceEdit } = require('vscode');
exports.activate = context => {
  const at = new Range(0, 4, 0, 8);
  const item = (name, uri) => new Item(SymbolKind.Function, name, '', uri, at, at);
  context.subscriptions.push(
    languages.registerRenameProvider('plaintext', {
      provideRenameEdits(document, position, name) {
        const edit = new WorkspaceEdit();
        edit.replace(document.uri, at, name);
        edit.replace(document.uri, new Range(1, 4, 1, 8), name);
        return edit;
      },
    }),
    languages.registerCallHierarchyProvider('plaintext', {
      prepareCallHierarchy: document => item('word', document.uri),
      provideCallHierarchyIncomingCalls: from => ['one', 'two'].map(name =>
        new Incoming(item(name + ' for ' + from.name, from.uri), [at])),
      provideCallHierarchyOutgoingCalls: to => [new Outgoing(item('all', to.uri), [at])],
    }));
};
",
    )
    .unwrap();
    // For the Extensions view, which asks nobody outside of this process.
    let package = |name: &str| {
        let manifest = json!({"publisher":"local", "name":name, "version":"1.0.0",
            "engines":{"vscode":"*"}});
        signed_registry::archive(&[("extension/package.json", manifest.to_string().as_bytes())])
    };
    let dir = crate::installed::for_workspace(&base).unwrap();
    for name in ["one", "two"] {
        let file = root.with_file_name(format!("{name}.vsix"));
        fs::write(&file, package(name)).unwrap();
        let stage = crate::installed::stage(&file, &dir).unwrap();
        stage.install().unwrap();
    }
    crate::registry::mock_requests(move |url| {
        let releases = |_: &str, _: &str| vec![signed_registry::Release::old("1.0.0")];
        signed_registry::answer(url, releases, |_, name, _| package(name))
    });
    let coverage = "host/test/coverage-view-fixture";
    Launch {
        files: vec![base.join("main.txt").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![
            extension,
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(coverage),
        ],
    }
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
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
    let command = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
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
    // The button with the keyboard.
    let here = |cx: &mut AsyncApp| -> String {
        let app = view.downgrade();
        let id = app.update_in(cx, |app, w, _| app.parts.links.focused(w));
        id.unwrap().map_or("none".into(), |id| id.to_string())
    };
    let in_list = |cx: &mut AsyncApp, list: &dyn Fn(&Workbench) -> FocusHandle| {
        let app = view.downgrade();
        app.update_in(cx, |app, w, _| list(app).is_focused(w))
            .unwrap()
    };
    let bar =
        |cx: &mut AsyncApp, name: &str| view.read_with(cx, |app, _| app.parts.links.bars.ids(name));
    // Only the mouse reaches these, in the parts with one of the names.
    let gaps = std::cell::RefCell::new(vec![]);
    let missing = |cx: &mut AsyncApp, parts: &[&str]| {
        let app = view.downgrade();
        let all = app.update_in(cx, |_, w, _| unreached(w)).unwrap();
        let all = all.into_iter();
        let all = all.filter(|line| parts.iter().any(|part| line.contains(part)));
        gaps.borrow_mut().extend(all);
    };
    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded("fixture.reach") && app.is_loaded("gpui.coverage-view-fixture")
    });
    let tree = read(view, cx, &draw).await;
    tree.find("Button", "Outline");

    // The headers of the Explorer. Each one is a stop, the arrow keys go
    // between them, and Left and Right close and open a view.
    let open = |cx: &mut AsyncApp, inner: Inner| {
        view.read_with(cx, |app, _| match inner {
            Inner::Outline => !app.sections.collapsed(explorer::sections::Section::Outline),
            _ => !app
                .sections
                .collapsed(explorer::sections::Section::Timeline),
        })
    };
    let head = |cx: &mut AsyncApp, id: &str| {
        let id = SharedString::from(id.to_owned());
        update(cx, &|app, w, cx| {
            let focus = app.parts.links.focus(id.clone(), cx);
            w.focus(&focus, cx);
        });
    };
    let [outline, timeline] = [Inner::Outline, Inner::Timeline].map(Inner::view);
    head(cx, outline);
    assert!(!open(cx, Inner::Outline));
    press(cx, "right");
    assert!(open(cx, Inner::Outline) && here(cx) == outline);
    let tree = read(view, cx, &draw).await;
    let line = tree.at("gpui_focus").unwrap();
    assert_eq!(
        (&line["role"], &line["label"], &line["expanded"]),
        (&json!("Button"), &json!("Outline"), &json!(true))
    );
    draw(cx, "reach-explorer");
    press(cx, "right");
    assert!(open(cx, Inner::Outline));
    press(cx, "down");
    assert_eq!(here(cx), timeline);
    press(cx, "enter");
    assert!(open(cx, Inner::Timeline) && here(cx) == timeline);
    press(cx, "space");
    assert!(!open(cx, Inner::Timeline));
    press(cx, "up");
    press(cx, "left");
    assert!(!open(cx, Inner::Outline) && here(cx) == outline);
    menu_key_probe::opened();
    press(cx, "shift-f10");
    let menu = menu_key_probe::opened().pop().unwrap();
    assert_eq!(menu.0, "header");
    missing(cx, &["Side Bar"]);

    // Run and Debug.
    update(cx, &|app, w, cx| app.show_side(Sidebar::Debug, w, cx));
    draw(cx, "reach-debug");
    head(cx, "debug-section-2");
    let closed = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.debug.collapsed[2]);
    let before = closed(cx);
    press(cx, if before { "right" } else { "left" });
    assert_eq!(closed(cx), !before);
    press(cx, "enter");
    assert_eq!(closed(cx), before);
    for above in [1, 3, 0, crate::workbench::debug::welcome::SECTION] {
        press(cx, "up");
        assert_eq!(here(cx), format!("debug-section-{above}"));
    }
    missing(cx, &["Side Bar"]);

    // A new name shows its changes first.
    let in_changes = |cx: &mut AsyncApp| {
        let app = view.downgrade();
        app.update_in(cx, |app, w, _| app.refactor_focused(w))
            .unwrap()
    };
    update(cx, &|app, w, cx| {
        let start = Pos {
            line: 0,
            character: 5,
        };
        let path = app.tabs[0].path().unwrap().to_owned();
        assert!(app.open_file(&path, Some(start), w, cx));
        app.focus_editor(w, cx);
    });
    press(cx, "f2");
    wait_for!(|app: &Workbench, _: &App| app.picker.as_ref().and_then(Picker::input).is_some());
    for letter in ["t", "e", "r", "m"] {
        key(cx, letter);
    }
    draw(cx, "");
    key(cx, "shift-enter");
    wait_for!(|app: &Workbench, _: &App| app.refactoring());
    press(cx, "down");
    press(cx, "down");
    let tree = read(view, cx, &draw).await;
    assert_eq!(
        tree.row(),
        ("Refactor Preview", "line 1, replacing word with term")
    );
    let line = tree.find("TreeItem", "line 1, replacing word with term");
    assert_eq!(line["toggled"], "True");
    missing(cx, &["Panel"]);
    press(cx, "tab");
    assert_eq!(here(cx), crate::workbench::refactor::APPLY);
    press(cx, "tab");
    assert_eq!(here(cx), crate::workbench::refactor::DISCARD);
    draw(cx, "reach-refactor");
    // From a button, the keys of the list still work.
    press(cx, "shift-tab");
    press(cx, "shift-tab");
    assert!(in_changes(cx));
    press(cx, "tab");
    press(cx, "tab");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| !app.refactoring());
    view.read_with(cx, |app, _| {
        let doc = app.tabs[0].doc().unwrap();
        assert!(doc.text.contains("let word") && !app.tabs[0].dirty());
    });

    // Who calls something, and who calls that.
    let calls = |app: &Workbench| app.hierarchy.as_ref().unwrap().focus.clone();
    let named = |app: &Workbench, name: &str| {
        let view = app.hierarchy.as_ref();
        view.is_some_and(|view| {
            let first = view.page.items.first();
            !view.page.loading && first.is_some_and(|item| item.symbol.name == name)
        })
    };
    command(cx, "editor.showCallHierarchy");
    wait_for!(|app: &Workbench, _: &App| named(app, "one for word"));
    update(cx, &|app, w, cx| w.focus(&calls(app), cx));
    press(cx, "down");
    missing(cx, &["Side Bar"]);
    press(cx, "tab");
    assert_eq!(bar(cx, "hierarchy-row"), ["hierarchy-row-drill"]);
    assert_eq!(here(cx), "hierarchy-row-drill");
    draw(cx, "reach-calls");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| named(app, "one for two for word"));
    let tabs = bar(cx, "hierarchy");
    assert_eq!(tabs.len(), 2, "{tabs:?}");
    head(cx, &tabs[0]);
    press(cx, "right");
    assert_eq!(here(cx), tabs[1]);
    press(cx, "space");
    wait_for!(|app: &Workbench, _: &App| named(app, "all"));
    let tree = read(view, cx, &draw).await;
    assert_eq!(tree.find("Tab", "Outgoing")["selected"], true);

    // Commits and their files.
    let graph = |app: &Workbench| app.graph.focus.clone();
    update(cx, &|app, w, cx| {
        app.show_side(Sidebar::Git, w, cx);
        app.refresh_git(cx);
    });
    wait_for!(|app: &Workbench, _: &App| !app.graph.rows.is_empty());
    update(cx, &|app, w, cx| w.focus(&graph(app), cx));
    press(cx, "home");
    press(cx, "tab");
    let buttons = bar(cx, "commit");
    if buttons.first() != Some(&here(cx)) {
        draw(cx, "reach-graph");
        let tree = read(view, cx, &draw).await;
        let at = view.read_with(cx, |app, _| (app.graph.position(), app.graph.rows.len()));
        panic!(
            "{buttons:?} {} {at:?} {:?}",
            here(cx),
            tree.at("gpui_focus")
        );
    }
    let tree = read(view, cx, &draw).await;
    let name = tree.at("gpui_focus").unwrap()["label"].clone();
    assert_eq!(name, "Open Changes");
    draw(cx, "reach-graph");
    missing(cx, &["Side Bar"]);
    press(cx, "escape");
    assert!(in_list(cx, &graph));
    head(cx, Inner::Graph.view());
    press(cx, "left");
    assert!(view.read_with(cx, |app, _| app.graph.memory.closed));
    press(cx, "right");
    assert!(!view.read_with(cx, |app, _| app.graph.memory.closed));

    // Coverage: its rows, the buttons above a file, and its toolbar.
    let covered = |app: &Workbench| app.coverage.focus.clone().unwrap();
    command(cx, "testing.coverageAll");
    wait_for!(|app: &Workbench, _: &App| app.coverage.is_open() && !app.testing.running);
    command(cx, coverage::VIEW);
    assert!(in_list(cx, &covered));
    missing(cx, &["Side Bar"]);
    head(cx, "coverage-heading");
    press(cx, "left");
    assert!(view.read_with(cx, |app, _| app.coverage.closed));
    press(cx, "right");
    update(cx, &|app, w, cx| {
        let path = app.workspace.root.join("src/divide.js");
        assert!(app.open_file(&path, None, w, cx));
    });
    wait_for!(|app: &Workbench, cx: &App| app.coverage.probe(cx).is_some());
    missing(cx, &["Name(\"coverage"]);
    // One or the other has the buttons.
    for name in ["coverage-0", "coverage-bar-0"] {
        let buttons = bar(cx, name);
        assert!(!buttons.is_empty(), "{name}");
        head(cx, &buttons[0]);
        press(cx, "end");
        assert_eq!(&here(cx), buttons.last().unwrap(), "{name}");
        if name == "coverage-0" {
            command(cx, coverage::TOOLBAR);
        }
    }
    draw(cx, "reach-coverage");
    missing(cx, &["Name(\"coverage"]);

    // An extension has its buttons after the list.
    command(cx, "extensions");
    wait_for!(|app: &Workbench, _: &App| !app.shelf_ids(Shelf::Installed).is_empty());
    missing(cx, &["Side Bar"]);
    press(cx, "down");
    press(cx, "tab");
    let buttons = bar(cx, "extension");
    assert!(!buttons.is_empty(), "no buttons");
    assert_eq!(here(cx), buttons[0], "{buttons:?}");
    draw(cx, "reach-extensions");
    press(cx, "escape");
    press(cx, "shift-tab");
    assert_eq!(gaps.take(), [""; 0], "only the mouse reaches these");
    println!(
        "Verified the headers of views with keys, and without a mouse the buttons of a refactoring, a call hierarchy, commits, test coverage and extensions."
    );
}
