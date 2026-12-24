//! Run in a disposable workspace with a local page and two tree providers.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use gpui::AsyncApp;

pub(in crate::workbench) fn launch(root: &Path, file: &Path) -> Launch {
    Launch::from_args([
        root.to_owned().into_os_string(),
        file.to_owned().into_os_string(),
        "--extension".into(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("host/test/move-views-fixture")
            .into_os_string(),
    ])
    .unwrap()
}

async fn wait(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    target: &str,
    condition: impl Fn(&Workbench) -> bool,
) {
    for _ in 0..240 {
        if view.read_with(cx, |app, _| condition(app)) {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    panic!("Timed out waiting for {target}");
}

fn two_trees(app: &Workbench) -> bool {
    app.side_view(Side::Primary) == Some("move.other")
        && app.sidebar_visible
        && app.secondary.visible
        && app.secondary.selected.as_deref() == Some("move.tree")
        && matches!(app.loaded_view("move.tree"), Some(Loaded::Tree(_)))
        && app.trees.len() == 2
        && app.trees.iter().all(|(tree, _)| !tree.rows.is_empty())
}

pub(in crate::workbench) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let open = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let select = |cx: &mut AsyncApp, title: &str| {
        let steps = view.read_with(cx, |app, _| {
            assert!(matches!(app.picker, Some(Picker::ViewLocation(_))));
            app.choices
                .iter()
                .position(|item| item.title == title)
                .expect(title)
        });
        for _ in 0..steps {
            key(cx, "down");
        }
        key(cx, "enter");
    };
    let execute = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    let has = |app: &Workbench, n| {
        app.output
            .iter()
            .any(|line| line.contains(&format!("Page counter {n}")))
    };

    wait(view, cx, "view catalog", |app| {
        app.view_locations.contribution("move.page").is_some()
    })
    .await;
    execute(cx, "move.page.focus");
    wait(view, cx, "ready webview", |app| has(app, 0)).await;
    let handle = view.read_with(cx, |app, _| app.secondary_pane().unwrap().id.clone());
    execute(cx, "move.mutate");
    wait(view, cx, "first message", |app| has(app, 1)).await;

    open(cx, MOVE);
    select(cx, "Live Page");
    key(cx, "escape");
    view.read_with(cx, |app, _| {
        assert!(app.secondary.visible && app.view_locations.places.is_empty())
    });
    open(cx, MOVE);
    select(cx, "Live Page");
    select(cx, "New Side Bar Entry");
    draw(cx, "moved-webview-primary");
    view.downgrade()
        .update_in(cx, |app, _w, _cx| {
            assert_eq!(app.side_view(Side::Primary), Some("move.page"));
            assert!(!app.secondary.visible);
            assert_eq!(app.views.len(), 1);
            assert_eq!(app.views[0].id, handle);
            #[cfg(any(target_os = "macos", windows))]
            assert!(app.views[0].panel.focus_handle(_cx).is_focused(_w));
        })
        .unwrap();
    execute(cx, "move.mutate");
    wait(view, cx, "retained webview state", |app| has(app, 2)).await;
    open(cx, FOCUSED);
    select(cx, "New Secondary Side Bar Entry");
    view.read_with(cx, |app, _| {
        assert_eq!(app.secondary_pane().unwrap().id, handle)
    });
    execute(cx, "move.mutate");
    wait(view, cx, "returned webview state", |app| has(app, 3)).await;

    execute(cx, "move.tree.focus");
    wait(view, cx, "primary tree", |app| {
        app.side_view(Side::Primary) == Some("move.tree")
    })
    .await;
    open(cx, MOVE);
    select(cx, "Files");
    select(cx, "New Secondary Side Bar Entry");
    view.downgrade()
        .update_in(cx, |app, w, _| {
            let focus = app.view_locations.panes.focus("move.tree").unwrap();
            assert!(focus.body.is_focused(w));
            assert_eq!(app.secondary.selected.as_deref(), Some("move.tree"));
        })
        .unwrap();
    execute(cx, "move.other.focus");
    wait(view, cx, "both visible trees", two_trees).await;
    draw(cx, "moved-trees");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let tree = app.visible_tree("move.tree").unwrap();
            let action = menus::TreeCommand {
                target: menus::TreeTarget::new(tree, None),
                id: "move.treeAction".into(),
            };
            app.run_tree_menu(&action, w, cx);
        })
        .unwrap();
    wait(view, cx, "secondary title action", |app| {
        app.output
            .iter()
            .any(|line| line.contains("Tree action true"))
    })
    .await;
    let saved = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let saved = app.snapshot_views();
            assert!(app.view_locations.moved_away("move.tree"));
            assert_eq!(saved.primary, saved.last);
            assert!(app.start_host(w, cx));
            saved
        })
        .unwrap();
    wait(view, cx, "restored providers", two_trees).await;
    view.read_with(cx, |app, _| assert_eq!(app.snapshot_views(), saved));
    open(cx, RESET);
    view.read_with(cx, |app, _| {
        assert!(app.view_locations.places.is_empty());
        // The bar goes on with the page that belongs there.
        assert_eq!(app.secondary.selected.as_deref(), Some("move.page"));
        assert_eq!(app.side_view(Side::Primary), Some("move.other"));
        assert!(app.view_locations.in_primary("move.tree"));
    });
    // A built-in view shares the bar with the installed providers. Its
    // position and tab survive restarting the host that owns the left tree.
    open(cx, MOVE);
    select(cx, "Explorer");
    select(cx, "New Secondary Side Bar Entry");
    draw(cx, "moved-explorer");
    let saved = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.side_view(Side::Primary), Some("move.other"));
            assert!(app.side_visible(Sidebar::Explorer));
            assert!(app.explorer.focus.is_focused(w));
            assert_eq!(app.side_width(Sidebar::Explorer), app.secondary.width);
            let saved = app.snapshot_views();
            assert_eq!(saved.native.secondary, Some(Builtin::Explorer));
            assert!(app.start_host(w, cx));
            saved
        })
        .unwrap();
    wait(view, cx, "restored built-in and tree", |app| {
        app.side_view(Side::Primary) == Some("move.other") && app.side_visible(Sidebar::Explorer)
    })
    .await;
    view.read_with(cx, |app, _| assert_eq!(app.snapshot_views(), saved));

    key(cx, "cmd-shift-f");
    key(cx, "q");
    let query = view.read_with(cx, |app, _| app.search.query.clone());
    open(cx, FOCUSED);
    select(cx, "New Secondary Side Bar Entry");
    draw(cx, "moved-search");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.secondary_builtin(), Some(Sidebar::Search));
            assert!(!app.side_visible(Sidebar::Explorer));
            assert!(app.sidebar_place(app.sidebar) == Side::Primary);
            assert!(app.search.query.focus_handle(cx).is_focused(w));
            assert_eq!(app.search.query, query);
        })
        .unwrap();
    execute(cx, "move.page.focus");
    wait(view, cx, "webview over built-ins", |app| {
        app.secondary_pane().is_some() && !app.side_visible(Sidebar::Search)
    })
    .await;
    key(cx, "cmd-shift-e");
    open(cx, FOCUSED);
    select(cx, "New Side Bar Entry");
    view.read_with(cx, |app, _| {
        assert_eq!(app.sidebar, Sidebar::Explorer);
        assert!(app.side_visible(Sidebar::Explorer));
        assert_eq!(app.sidebar_place(Sidebar::Search), Side::Secondary);
    });
    key(cx, "cmd-shift-f");
    draw(cx, "explorer-with-search");
    view.read_with(cx, |app, _| {
        assert!(app.side_visible(Sidebar::Explorer));
        assert!(app.side_visible(Sidebar::Search));
        assert!(app.secondary_pane().is_none());
    });
    open(cx, RESET);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.sidebar, Sidebar::Search);
            assert!(app.search.query.focus_handle(cx).is_focused(w));
            assert_eq!(app.search.query, query);
            assert_eq!(app.search.query.read(cx).value().as_ref(), "q");
            assert_eq!(app.secondary.selected.as_deref(), Some("move.page"));
            assert!(
                app.places(Side::Secondary)
                    .iter()
                    .all(|id| Builtin::named(id).is_none())
            );
        })
        .unwrap();

    open(cx, MOVE);
    select(cx, "Files");
    select(cx, "New Secondary Side Bar Entry");
    execute(cx, "move.remove");
    wait(view, cx, "disposed secondary tree", |app| {
        // The manifest still names the view. Its place says what is missing.
        let missing = app.view_locations.failed.contains("move.tree");
        app.loaded_view("move.tree").is_none() && app.secondary.visible && missing
    })
    .await;
    draw(cx, "missing-tree");
    println!(
        "Verified keyboard view placement, webview state, simultaneous trees, built-in Explorer and Search, restart, reset and disposal."
    );
}
