//! The graph below the changes, in a repository of its own: a merge, a branch
//! that differs from its remote one, an old branch and a tag.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp, MouseButton};
use source_control::{
    git_fixture::run,
    graph::{lanes::Kind, *},
};

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("scm-graph")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    seed(&base);
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
}

/// The rows as text, with a space for each level.
fn shown(app: &Workbench) -> Vec<String> {
    let text = |row: &Row| {
        let text = match &row.place {
            Place::Commit => app.graph.nodes[row.node].commit.subject.clone(),
            Place::Folder(_) => row.names.replace('\\', "/") + "/",
            Place::File(path) => {
                let file = &app.graph.files(row.node)[row.item];
                format!("{} {}", file.status, name(path))
            }
            Place::Note(text) => text.clone(),
            Place::More => "more".into(),
        };
        format!("{}{text}", " ".repeat(row.depth))
    };
    app.graph.rows.iter().map(text).collect()
}

fn selected(app: &Workbench) -> Option<String> {
    Some(shown(app).remove(app.graph.position()?).trim().to_owned())
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    macro_rules! shows {
        ($rows:expr) => {{
            let expected = $rows;
            for _ in 0..100 {
                draw(cx, "");
                if view.read_with(cx, |app, _| shown(app) == expected) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
            }
            view.read_with(cx, |app, _| assert_eq!(shown(app), expected));
            draw(cx, "");
        }};
    }
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let current = |cx: &mut AsyncApp| view.read_with(cx, |app, _| selected(app));
    let hit = |cx: &mut AsyncApp, name: &str| {
        let (x, y) = view.read_with(cx, |app, _| {
            let row = shown(app).iter().position(|row| row.trim() == name);
            let scroll = app.graph.scroll.0.borrow();
            let area = scroll.base_handle.bounds();
            let top = area.top() + scroll.base_handle.offset().y;
            (
                f32::from(area.left()) + 90.,
                f32::from(top) + row.unwrap() as f32 * 22. + 11.,
            )
        });
        click(cx, x, y);
        draw(cx, "");
    };
    let in_list = |cx: &mut AsyncApp| {
        let focus = view.read_with(cx, |app, _| app.graph.focus.clone());
        handle.update(cx, |_, w, _| focus.is_focused(w)).unwrap()
    };
    let title = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Diff(editor, _)) => editor.title.clone(),
        _ => String::new(),
    };
    const ALL: [&str; 8] = [
        "Outgoing Changes",
        "Local work",
        "Remote work",
        "Incoming Changes",
        "Merge topic",
        "Topic",
        "Between",
        "Start",
    ];

    press(cx, "ctrl-shift-g");
    shows!(ALL);
    view.read_with(cx, |app, _| {
        let kinds: Vec<_> = app.graph.nodes.iter().map(|node| node.kind).collect();
        assert_eq!(
            kinds[..4],
            [Kind::Outgoing, Kind::Head, Kind::Commit, Kind::Incoming]
        );
        let columns: Vec<_> = app.graph.nodes.iter().map(|node| node.column()).collect();
        assert_eq!(columns, [0, 0, 1, 1, 0, 1, 0, 0]);
        assert_eq!(
            app.graph.filter().tip(app.graph.refs()),
            "main, origin/main"
        );
    });
    draw(cx, "graph");
    // Rest on a commit to read all of it.
    let over = view.read_with(cx, |app, _| {
        let area = app.graph.scroll.0.borrow().base_handle.bounds();
        gpui::point(area.left() + px(90.), area.top() + px(33.))
    });
    let event = gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
        position: over,
        ..Default::default()
    });
    handle
        .update(cx, |_, w, cx| w.dispatch_event(event, cx))
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(900))
        .await;
    draw(cx, "graph-tip");

    // A click shows the files of a commit, and a comparison of one of them.
    hit(cx, "Local work");
    let files = [" D a.txt", " A one.md", " R rows.rs"];
    let mut open = ALL.map(str::to_owned).to_vec();
    open.splice(2..2, files.map(str::to_owned));
    shows!(open);
    let found = screen_reader_probe::read(view, cx, &draw).await;
    assert_eq!(found.row(), ("Graph", "Local work, Synthetic, main"));
    assert_eq!(found.find("Tree", "Graph")["size_of_set"], 11);
    found.find("TreeItem", "rows.rs, src/view, Renamed");
    found.find("Button", "History Item Reference Picker, Auto");
    hit(cx, "R rows.rs");
    wait_for!(|app: &Workbench, _: &App| title(app).starts_with("list.rs → rows.rs ("));
    assert!(in_list(cx));
    press(cx, "up");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| title(app).starts_with("one.md ("));
    assert!(!in_list(cx));
    command(cx, TREE);
    shows!([
        "Outgoing Changes",
        "Local work",
        " docs/guide/",
        "  A one.md",
        " src/view/",
        "  R rows.rs",
        " D a.txt",
        "Remote work",
        "Incoming Changes",
        "Merge topic",
        "Topic",
        "Between",
        "Start",
    ]);
    set(cx, "scm.graph.badges", json!("all"));
    draw(cx, "graph-files");
    set(cx, "workbench.colorTheme", json!("Default Light Modern"));
    draw(cx, "graph-light");
    set(cx, "workbench.colorTheme", json!("Default Dark Modern"));

    // Keys close folders and commits, and letters go to a commit.
    command(cx, FOCUS);
    assert!(in_list(cx));
    press(cx, "left");
    assert_eq!(current(cx).as_deref(), Some("docs/guide/"));
    press(cx, "left");
    press(cx, "left");
    assert_eq!(current(cx).as_deref(), Some("Local work"));
    press(cx, "left");
    shows!(ALL);
    press(cx, "s");
    assert_eq!(current(cx).as_deref(), Some("Start"));
    press(cx, "right");
    let files = ["Start", " src/view/", "  A list.rs", " A a.txt"];
    wait_for!(|app: &Workbench, _: &App| shown(app).ends_with(&files.map(str::to_owned)));
    press(cx, "right");
    press(cx, "end");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| title(app).starts_with("a.txt ("));
    command(cx, CURRENT);
    assert_eq!(current(cx).as_deref(), Some("Local work"));
    view.read_with(cx, |app, _| {
        let commit = app.graph_commit().unwrap();
        assert_eq!(commit.message, "Local work\n\nWhat it is about");
    });
    command(cx, LIST);

    // What was not pulled or pushed has files of its own.
    hit(cx, "Incoming Changes");
    let files = ["Incoming Changes", " A remote.txt"].map(str::to_owned);
    wait_for!(|app: &Workbench, _: &App| shown(app).windows(2).any(|rows| rows == files));
    view.read_with(cx, |app, _| assert!(app.graph_commit().is_none()));
    hit(cx, "Incoming Changes");
    set(cx, "scm.graph.showIncomingChanges", json!(false));
    set(cx, "scm.graph.showOutgoingChanges", json!(false));
    view.read_with(cx, |app, _| {
        assert!(app.graph.nodes.iter().all(|node| node.real()));
        assert_eq!(app.graph.nodes.len(), 6);
    });

    // The graph can start from other names.
    command(cx, NAMES);
    view.read_with(cx, |app, _| {
        let titles: Vec<_> = app.choices.iter().map(|choice| &choice.title).collect();
        let names = ["All", "Auto", "main", "old", "topic", "origin/main", "v1"];
        assert_eq!(titles, names);
    });
    for _ in 0..3 {
        press(cx, "down");
    }
    press(cx, "space");
    draw(cx, "graph-names");
    press(cx, "enter");
    let files = ["Start", " A a.txt", " A list.rs"];
    shows!(files);
    view.read_with(cx, |app, _| {
        assert_eq!(app.graph.filter().label(app.graph.refs()), "old");
        assert!(!app.graph.has_head());
    });
    command(cx, NAMES);
    press(cx, "space");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.graph.nodes.len() == 6);
    view.read_with(cx, |app, _| {
        assert_eq!(*app.graph.filter(), names::Filter::All)
    });
    command(cx, NAMES);
    press(cx, "down");
    press(cx, "space");
    press(cx, "enter");
    wait_for!(
        |app: &Workbench, _: &App| *app.graph.filter() == names::Filter::Auto
            && !app.graph.loading()
    );

    // Pages come with a click on the last row or by themselves.
    set(cx, "scm.graph.pageSize", json!(2));
    set(cx, "scm.graph.pageOnScroll", json!(false));
    command(cx, REFRESH);
    shows!(["Local work", "Remote work", "more"]);
    draw(cx, "graph-page");
    hit(cx, "more");
    shows!(["Local work", "Remote work", "Merge topic", "Topic", "more"]);
    set(cx, "scm.graph.pageOnScroll", json!(true));
    wait_for!(|app: &Workbench, _: &App| app.graph.nodes.len() == 6 && !app.graph.loading());

    // The upper edge makes the graph as low as three rows.
    let edge = view.read_with(cx, |app, _| {
        let area = app.graph.scroll.0.borrow().base_handle.bounds();
        gpui::point(area.left() + px(40.), area.top() - px(25.))
    });
    for step in 0..3 {
        let to = gpui::point(edge.x, edge.y + px(320. * step.min(1) as f32));
        let event = match step {
            0 => gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                button: MouseButton::Left,
                position: to,
                click_count: 1,
                ..Default::default()
            }),
            1 => gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                position: to,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }),
            _ => gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                button: MouseButton::Left,
                position: to,
                click_count: 1,
                ..Default::default()
            }),
        };
        handle
            .update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
        draw(cx, "");
    }

    // Names that move don't pull the rows away from someone who reads on.
    command(cx, FOCUS);
    press(cx, "end");
    run(&base, &["tag", "v2"]);
    let look = |cx: &mut AsyncApp| view.update(cx, |app, cx| app.look_at_graph(cx));
    look(cx);
    wait_for!(|app: &Workbench, _: &App| app.graph.outdated);
    view.read_with(cx, |app, _| {
        let area = app.graph.scroll.0.borrow().base_handle.bounds();
        // The line above the graph takes a part of it.
        assert!((f32::from(area.size.height) - 66.).abs() <= 1.);
    });
    draw(cx, "graph-outdated");
    // Another branch does start at the top.
    run(&base, &["checkout", "old"]);
    look(cx);
    wait_for!(|app: &Workbench, _: &App| !app.graph.outdated && !app.graph.loading());
    view.read_with(cx, |app, _| {
        // This one has no remote branch, so the usual one shows what is new.
        assert_eq!(app.graph.filter().tip(app.graph.refs()), "old, origin/main");
        assert_eq!(shown(app)[0], "Remote work");
        assert!(app.graph.scroll.0.borrow().base_handle.offset().y >= px(0.));
    });
    draw(cx, "graph-base");

    // The header closes the graph, and a command opens it again.
    let (x, y) = view.read_with(cx, |app, _| {
        let area = app.graph.scroll.0.borrow().base_handle.bounds();
        (f32::from(area.left()) + 40., f32::from(area.top()) - 12.)
    });
    click(cx, x, y);
    draw(cx, "");
    view.read_with(cx, |app, _| assert!(app.graph.memory.closed));
    draw(cx, "graph-closed");
    press(cx, "right");
    view.read_with(cx, |app, _| assert!(!app.graph.memory.closed));
    click(cx, x, y);
    draw(cx, "");
    command(cx, FOCUS);
    view.read_with(cx, |app, _| assert!(!app.graph.memory.closed));
    assert!(in_list(cx));
    println!(
        "Verified the graph of commits with its lines, badges, files and keys, the names it starts from, and its pages."
    );
}
