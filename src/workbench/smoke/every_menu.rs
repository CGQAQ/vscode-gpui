//! An extension that adds an entry to every menu that extensions can add to.
//! Each entry is there, and its command gets what that of VS Code gets.
use super::*;
use crate::workbench::menus::MenuSpot;
use gpui::{
    AnyWindowHandle, AsyncApp, Div, Focusable, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, PromptButton, Stateful, canvas, point, px,
};
use source_control::{git_fixture::run, merge};
use std::{cell::RefCell, collections::HashMap, net::TcpListener, sync::LazyLock};

/// The workflows that click buttons and links by their names.
static ACTIVE: LazyLock<bool> = LazyLock::new(|| {
    let probes = [
        "DIAGRAMS",
        "EVERY_MENU",
        "LANGUAGE_DETECTION",
        "REMOTE_EXPLORER",
        "SETTING_NOTES",
        "SHARE_BUTTON",
    ];
    probes
        .iter()
        .any(|name| std::env::var_os(format!("CODE_GPUI_{name}_PROBE")).is_some())
});

thread_local! {
    /// Where the buttons were drawn, by their names. The first one counts.
    static BUTTONS: RefCell<HashMap<String, Point<Pixels>>> = RefCell::default();
}

/// Takes down where a button is.
pub(in crate::workbench) fn marked(button: Stateful<Div>, name: &str) -> Stateful<Div> {
    if !*ACTIVE {
        return button;
    }
    let name = name.to_owned();
    let note = canvas(
        move |bounds, _, _| {
            BUTTONS.with_borrow_mut(|all| {
                all.entry(name.clone()).or_insert(bounds.center());
            });
        },
        |_, (), _, _| {},
    );
    button.child(note.absolute().top_0().left_0().size_full())
}

/// Where the button with this name is in the next frame.
pub(super) fn place_of(name: &str, draw: impl FnOnce()) -> Option<Point<Pixels>> {
    BUTTONS.with_borrow_mut(HashMap::clear);
    draw();
    BUTTONS.with_borrow(|all| all.get(name).copied())
}

/// The app asks before it forwards the port of this workflow.
pub(super) fn answer(text: &str, buttons: &[PromptButton]) -> usize {
    assert!(text.starts_with("Forward port "), "{text}");
    let forward = PromptButton::new("Forward Locally");
    buttons
        .iter()
        .position(|button| *button == forward)
        .unwrap()
}

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("every")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir_all(&base).unwrap();
    let git = |args: &[&str]| run(&base, args);
    git(&["init", "--template=", "-b", "main"]);
    for (name, value) in [
        ("core.autocrlf", "false"),
        ("commit.gpgsign", "false"),
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
    ] {
        git(&["config", name, value]);
    }
    let commit = |both: &str, subject: &str| {
        fs::write(base.join("both.md"), format!("{both}\n")).unwrap();
        git(&["add", "--all"]);
        git(&["commit", "-m", subject]);
    };
    fs::write(base.join("notes.txt"), "one\ntwo\nthree\nfour\n").unwrap();
    commit("base", "First");
    git(&["tag", "v1"]);
    git(&["checkout", "-b", "other"]);
    commit("other", "Theirs");
    git(&["checkout", "main"]);
    commit("main", "Ours");
    let merge = std::process::Command::new("git")
        .current_dir(&base)
        .args(["merge", "--no-edit", "other"])
        .output()
        .unwrap();
    assert_eq!(merge.status.code(), Some(1));
    fs::write(base.join("notes.txt"), "one\n2\nthree\nfour\n").unwrap();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    Launch {
        files: vec![base.join("notes.txt").into()],
        project: workspace::Project::single(base),
        disable_extensions: false,
        extensions: vec![here.join("host/test/every-menu-fixture")],
    }
}

/// What the commands of the extension got, the last one first.
fn told(app: &Workbench) -> Vec<Value> {
    let lines = app.output.iter().rev();
    let found = lines.filter_map(|line| line.get(line.find('[')?..));
    found
        .filter_map(|text| serde_json::from_str(text.trim_end()).ok())
        .collect()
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
            // Some lists only follow while they are drawn.
            for _ in 0..250 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            wait_until!(view, cx, $condition);
        }};
    }
    macro_rules! settle {
        () => {
            for _ in 0..10 {
                draw(cx, "");
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
        };
    }
    macro_rules! with {
        (|$app:ident, $w:ident, $c:ident| $what:expr) => {{
            let result = view
                .downgrade()
                .update_in(cx, |$app: &mut Workbench, $w, $c| $what)
                .unwrap();
            draw(cx, "");
            result
        }};
    }
    macro_rules! command {
        ($id:expr) => {
            with!(|app, w, c| app.command(&Cmd($id), w, c))
        };
    }
    macro_rules! set {
        ($name:expr, $value:expr) => {
            with!(|app, _w, c| {
                app.write_preference(false, $name, json!($value), c)
                    .unwrap();
                app.apply_settings(c);
            })
        };
    }
    macro_rules! hears {
        ($act:expr) => {{
            // They can lie on top of a button.
            command!("notifications.clearAll");
            let before = view.read_with(cx, |app, _| told(app).len());
            $act;
            wait_for!(move |app: &Workbench, _: &App| told(app).len() > before);
            view.read_with(cx, |app, _| told(app).remove(0))
        }};
    }
    let send = |cx: &mut AsyncApp, input| {
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(input, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let click = |cx: &mut AsyncApp, position: Point<Pixels>| {
        let button = MouseButton::Left;
        let events = [
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                ..Default::default()
            }),
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            }),
        ];
        for event in events {
            send(cx, event);
        }
    };
    macro_rules! press {
        ($name:expr) => {{
            settle!();
            BUTTONS.with_borrow_mut(HashMap::clear);
            draw(cx, "");
            let place = BUTTONS.with_borrow(|all| all.get($name).copied());
            let place = place.unwrap_or_else(|| {
                draw(cx, "every-menu-missing");
                let names = BUTTONS.with_borrow(|all| all.keys().cloned().collect::<Vec<_>>());
                panic!("no button {} in {names:?}", $name)
            });
            click(cx, place);
        }};
    }
    // A button with the name of its place.
    macro_rules! button {
        ($name:expr) => {{
            let said = hears!(press!($name));
            assert_eq!(said[0], $name);
            said
        }};
    }
    // The menu that opens after something. It comes without the entries of
    // extensions if the host is too busy.
    macro_rules! menu {
        ($name:expr, $act:expr) => {{
            let mut items = vec![];
            for _ in 0..5 {
                settle!();
                menu_key_probe::opened();
                $act;
                let mut found = vec![];
                for _ in 0..100 {
                    draw(cx, "");
                    found = menu_key_probe::opened();
                    if !found.is_empty() {
                        break;
                    }
                    let wait = cx.background_executor().timer(Duration::from_millis(40));
                    wait.await;
                }
                assert!(found.len() < 2, "{found:?}");
                items = menu_key_probe::items();
                if items.iter().any(|item| item.0 == $name) {
                    break;
                }
            }
            items
        }};
    }
    macro_rules! has {
        ($items:expr, $names:expr) => {{
            let items: &[(String, Box<dyn gpui::Action>)] = &$items;
            for name in $names {
                let found = items.iter().filter(|item| item.0 == name).count();
                let names: Vec<_> = items.iter().map(|item| &item.0).collect();
                assert_eq!(found, 1, "{name} in {names:?}");
            }
        }};
    }
    macro_rules! chosen {
        ($items:expr, $name:expr) => {{
            let items = $items;
            has!(items, [$name]);
            let (_, action) = items.into_iter().find(|item| item.0 == $name).unwrap();
            hears!(
                handle
                    .update(cx, |_, w, cx| w.dispatch_action(action, cx))
                    .unwrap()
            )
        }};
    }

    // The bars of the window.
    wait_for!(|app: &Workbench, _: &App| {
        let title = MenuSpot::new("titleBar", Some(0), json!({}));
        app.spot_entries(&title).len() == 1
    });
    assert_eq!(button!("titleBar"), json!(["titleBar"]));
    let said = hears!({
        command!("workbench.action.focusStatusBar");
        key(cx, "right");
        key(cx, "enter");
        wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && app.choices.len() == 1);
        draw(cx, "every-menu-remote");
        key(cx, "enter");
    });
    assert_eq!(said, json!(["statusBar/remoteIndicator"]));

    // A text and its tab, and a file.
    with!(|app, w, c| app.focus_editor(w, c));
    let items = menu!("editor/context", key(cx, "shift-f10"));
    has!(
        items,
        [
            "editor/context",
            "editor/context/copy",
            "editor/context/share"
        ]
    );
    with!(|app, w, c| {
        app.show_side(Sidebar::Explorer, w, c);
        let file = app.workspace.root.join("notes.txt");
        app.explorer.selection.single(Some(file));
        w.focus(&app.explorer.focus, c);
    });
    let items = menu!("explorer/context", key(cx, "shift-f10"));
    has!(items, ["explorer/context", "explorer/context/share"]);
    assert_eq!(
        chosen!(items, "explorer/context/share"),
        json!([
            "explorer/context/share",
            "file:notes.txt",
            ["file:notes.txt"]
        ])
    );

    // Run and Debug.
    command!("debug.view");
    assert_eq!(
        button!("viewContainer/title"),
        json!(["viewContainer/title"])
    );

    // Source Control: the field, the graph and the repositories.
    command!("scm");
    wait_for!(|app: &Workbench, _: &App| {
        app.git.changes.len() == 2 && app.graph.nodes.len() >= 2
    });
    draw(cx, "every-menu-git");
    let said = button!("scm/inputBox");
    assert_eq!(said[1], "file:every");
    for shown in [false, true] {
        let key = "scm.showInputActionButton";
        view.update(cx, |app, cx| {
            app.settings.user[key] = json!(shown);
            cx.notify();
        });
        // Its name is another one while the command runs.
        let mut names = ["scm/inputBox", "Cancel"].into_iter();
        let is_there = names.any(|name| place_of(name, || draw(cx, "")).is_some());
        assert_eq!(is_there, shown);
    }
    let groups = json!([
        {"resourceGroupId":"merge", "resources":["file:both.md"]},
        {"resourceGroupId":"index", "resources":[]},
        {"resourceGroupId":"workingTree", "resources":["file:notes.txt"]},
        {"resourceGroupId":"untracked", "resources":[]},
    ]);
    assert_eq!(said[2], groups);
    let git = json!({"id":"git", "label":"Git", "rootUri":"file:every"});
    assert_eq!(
        button!("scm/history/title"),
        json!(["scm/history/title", git])
    );
    with!(|app, w, c| w.focus(&app.graph.focus, c));
    key(cx, "home");
    draw(cx, "every-menu-graph");
    let items = menu!("scm/historyItem/context", key(cx, "shift-f10"));
    let said = chosen!(items, "scm/historyItem/context");
    assert_eq!((&said[1], &said[2]["subject"]), (&git, &json!("Ours")));
    // Commands of Code GPUI have a row for each name, too.
    let mut items = menu!("scm/historyItem/context", key(cx, "shift-f10"));
    items.retain(|(_, action)| action.name().ends_with("SpotCommand"));
    let said = chosen!(items, "main");
    assert_eq!(said[0], "scm/historyItemRef/context");
    assert_eq!(
        (&said[2]["subject"], &said[3]),
        (&json!("Ours"), &json!("refs/heads/main"))
    );
    let items = menu!("scm/repositories/title", press!("Views and More Actions…"));
    assert_eq!(
        chosen!(items, "scm/repositories/title"),
        json!(["scm/repositories/title"])
    );
    set!("scm.repositories.selectionMode", "single");
    set!("scm.repositories.explorer", true);
    draw(cx, "every-menu-repositories");
    with!(|app, w, c| w.focus(&app.repositories.focus, c));
    key(cx, "home");
    key(cx, "down");
    let items = menu!("scm/artifactGroup/context", key(cx, "shift-f10"));
    let said = chosen!(items, "scm/artifactGroup/context");
    assert_eq!((&said[1], &said[2]["id"]), (&git, &json!("branches")));
    key(cx, "right");
    wait_for!(|app: &Workbench, _: &App| {
        let lines = app.repository_lines(&app.all_repositories());
        lines.iter().any(|line| line.name == "main")
    });
    key(cx, "down");
    draw(cx, "every-menu-branches");
    let items = menu!("scm/artifact/context", key(cx, "shift-f10"));
    let said = chosen!(items, "scm/artifact/context");
    assert_eq!(
        (&said[1], &said[2]["id"]),
        (&git, &json!("refs/heads/main"))
    );

    // A port.
    let target = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = target.local_addr().unwrap().port();
    cx.update(modal::install);
    command!(FORWARD_PORT);
    wait_for!(|app: &Workbench, _: &App| matches!(&app.picker,
        Some(Picker::Extension { items: None, title: Some(title), .. }) if title == "Forward a Port"));
    with!(|app, w, c| {
        (app.query).update(c, |input, c| input.set_value(port.to_string(), w, c));
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.ports.rows().len() == 2);
    command!(LIST_PORTS);
    wait_for!(|app: &Workbench, _: &App| app.ports.chosen().is_some());
    draw(cx, "every-menu-ports");
    let items = menu!("ports/item/context", key(cx, "shift-f10"));
    let said = chosen!(items, "ports/item/context");
    assert_eq!(said[1]["remotePort"], port);
    for name in ["ports/item/port/inline", "ports/item/origin/inline"] {
        assert_eq!(button!(name)[1]["remotePort"], port);
    }
    command!("workbench.action.closePanel");

    // One changed file, and all of them.
    with!(|app, w, c| app.focus_editor(w, c));
    command!("git.openChange");
    wait_for!(|app: &Workbench, _: &App| matches!(app.front_tab(), Some(Tab::Diff(..))));
    let uris = json!(["git:notes.txt", "file:notes.txt"]);
    let said = button!("diffEditor/gutter/hunk");
    draw(cx, "every-menu-change");
    let at = &said[1];
    assert_eq!(json!([at["originalUri"], at["modifiedUri"]]), uris);
    assert_eq!(at["originalWithModifiedChanges"], "one\n2\nthree\nfour\n");
    let lines = json!({"startLineNumber":2, "endLineNumberExclusive":3});
    assert_eq!(at["mapping"]["original"], lines);
    with!(|app, w, c| {
        let Some(Tab::Diff(editor, _)) = app.front_tab() else {
            unreachable!()
        };
        let text = editor.right_editor().unwrap().clone();
        w.focus(&text.focus_handle(c), c);
        text.update(c, |state, c| state.set_selections(vec![(4..5, false)], c));
    });
    let said = button!("diffEditor/gutter/selection");
    draw(cx, "every-menu-selection");
    assert_eq!(said[1]["modifiedUri"], "file:notes.txt");
    assert_eq!(button!("editor/title")[1], "file:notes.txt");
    command!("git.viewChanges");
    wait_for!(|app: &Workbench, _: &App| app.active_multi_diff().is_some());
    let said = button!("editor/title");
    assert!(said[1].as_str().unwrap().starts_with("multi"), "{said}");
    let said = button!("multiDiffEditor/content");
    draw(cx, "every-menu-changes");
    assert_eq!(said.as_array().unwrap().len(), 2);
    assert_eq!(
        button!("multiDiffEditor/resource/title")[0],
        "multiDiffEditor/resource/title"
    );

    // A file with conflicts.
    with!(|app, w, c| {
        let file = app.workspace.root.join("both.md");
        app.open_file(&file, None, w, c);
    });
    command!(merge::OPEN);
    wait_for!(|app: &Workbench, _: &App| app.active_merge().is_some());
    let said = button!("mergeEditor/result/title");
    draw(cx, "every-menu-merge");
    assert_eq!(said, json!(["mergeEditor/result/title"]));
    assert_eq!(button!("editor/title")[1], "file:both.md");

    // A suggestion in the text.
    set!("editor.inlineSuggest.showToolbar", "always");
    with!(|app, w, c| {
        let file = app.workspace.root.join("notes.txt");
        app.open_file(&file, None, w, c);
        app.focus_editor(w, c);
    });
    key(cx, "ctrl-end");
    command!("inline.trigger");
    wait_for!(|app: &Workbench, cx: &App| app.inline_toolbar_bounds(cx).is_some());
    draw(cx, "every-menu-suggestion");
    let bar = view.read_with(cx, |app, cx| app.inline_toolbar_bounds(cx).unwrap());
    let more = point(bar.right() - px(14.), bar.center().y);
    let items = menu!("editor/inlineCompletions/actions", click(cx, more));
    has!(items, ["Always Show Toolbar"]);
    assert_eq!(
        chosen!(items, "editor/inlineCompletions/actions"),
        json!(["editor/inlineCompletions/actions"])
    );

    // A report about the extension itself.
    let said = hears!(with!(|app, _w, _c| assert!(
        app.runs_reporter("test.every-menu")
    )));
    assert_eq!(said, json!(["issue/reporter"]));
    println!(
        "Verified an entry of an extension in every menu around the window, Source Control, ports, comparisons, merges and suggestions, and what its command gets."
    );
}
