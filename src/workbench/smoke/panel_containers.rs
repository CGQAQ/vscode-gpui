//! Containers of extensions in the panel: tabs with badges, lists and a page
//! side by side or one above the other, commands, conditions and a restart.
use super::*;
use crate::workbench::{
    explorer::sections::HEADER,
    panel_position,
    parts::PanelTab,
    view_locations::{self, PaneAction, Side},
};
use gpui::{AsyncApp, Bounds, Pixels};

const WIDE: &str = "workbench.view.extension.wide";
const PAGE: &str = "workbench.view.extension.page";
const LATER: &str = "workbench.view.extension.later";

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    Launch::from_args([
        root.to_owned().into_os_string(),
        file.to_owned().into_os_string(),
        "--extension".into(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("host/test/panel-containers-fixture")
            .into_os_string(),
    ])
    .unwrap()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let menu = |cx: &mut AsyncApp, action: PaneAction| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.pane_action(&action, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.downgrade()
            .update_in(cx, |app, _, cx| {
                app.write_preference(false, name, value, cx).unwrap();
            })
            .unwrap();
        draw(cx, "");
    };
    let execute = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    let choose = |cx: &mut AsyncApp, title: &str| {
        let row = view.read_with(cx, |app, _| {
            let row = app.choices.iter().position(|choice| choice.title == title);
            row.expect(title)
        });
        for _ in 0..row {
            press(cx, "down");
        }
        press(cx, "enter");
    };
    let open = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| app.open_views(Side::Panel).join(" "))
            .replace("wide.", "")
    };
    let bounds = |cx: &mut AsyncApp, id: &str| -> Bounds<Pixels> {
        draw(cx, "");
        view.read_with(cx, |app, _| app.view_locations.panes.bounds.borrow()[id])
    };
    let width = |cx: &mut AsyncApp, id: &str| f32::from(bounds(cx, id).size.width);
    let head = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.sync_panes(w, cx);
                app.view_locations.panes.head.clone().unwrap_or_default()
            })
            .unwrap()
    };
    let panel_focused = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.side_focus(Side::Panel).contains_focused(w, cx)
            })
            .unwrap()
    };
    let rows = |app: &Workbench, id: &str| app.visible_tree(id).is_some_and(|t| !t.rows.is_empty());
    let tabs = |app: &Workbench| {
        let views = app.panel_containers().into_iter();
        let views = views.filter_map(|tab| match tab {
            PanelTab::Views(id) => Some(id.replace("workbench.view.extension.", "")),
            PanelTab::Own(_) => None,
        });
        views.collect::<Vec<_>>().join(" ")
    };

    // The tabs are there before any extension runs, after those of the app.
    wait_for!(|app: &Workbench, _: &App| !tabs(app).is_empty());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_bottom(Bottom::Problems, w, cx))
        .unwrap();
    view.read_with(cx, |app, _| {
        assert_eq!(tabs(app), "wide page");
        assert!(app.stacks(Side::Primary).is_empty());
        assert!(app.trees.is_empty() && app.views.is_empty());
        assert_eq!(
            app.stack_art(&app.stack_named(PAGE).unwrap())
                .unwrap()
                .icon_id
                .as_deref(),
            Some("globe")
        );
    });
    wait_for!(|app: &Workbench, _: &App| {
        let stack = app.stack_named(WIDE).unwrap();
        app.picture(app.stack_art(&stack).unwrap()).is_some()
    });
    draw(cx, "");
    draw(cx, "panel-containers-tabs");
    let rest = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rest = app.strip_tabs()[1].clone().into_iter();
            let names = rest.map(|tab| app.panel_tab_name(&tab));
            names.collect::<Vec<_>>().join(" ")
        })
    };
    assert_eq!(rest(cx), "");
    // The controls of Output need room. A menu has the tabs that lost theirs.
    let before = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_bottom(Bottom::Output, w, cx);
            std::mem::replace(&mut app.sidebar_width, 380.)
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "");
    draw(cx, "panel-containers-more");
    assert!(rest(cx).ends_with("Wide Page Box"), "{}", rest(cx));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.sidebar_width = before;
            app.show_bottom(Bottom::Problems, w, cx)
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "");
    assert_eq!(rest(cx), "");

    // The keys that go through the panel reach them.
    run(cx, "workbench.action.previousPanelView");
    run(cx, "workbench.action.previousPanelView");
    wait_for!(|app: &Workbench, _: &App| rows(app, "wide.left"));
    assert_eq!(open(cx), "left right");
    assert!(panel_focused(cx));
    view.read_with(cx, |app, _| {
        assert_eq!(app.shown_panel_tab(), PanelTab::Views(WIDE.into()));
        assert!(app.loaded_view("wide.more").is_none());
    });

    // Side by side, with the sizes of the manifest. A closed view is narrow.
    wait_for!(|app: &Workbench, _: &App| app.loaded_view("wide.right").is_some());
    let (left, right) = (bounds(cx, "wide.left"), bounds(cx, "wide.right"));
    assert_eq!(left.top(), right.top());
    assert!(left.right() <= right.left());
    let part = f32::from(left.size.width) / f32::from(right.size.width);
    assert!((part - 2.).abs() < 0.02, "{part}");
    draw(cx, "panel-containers-wide");
    let narrow = width(cx, "wide.more");
    assert!((narrow - HEADER).abs() < 2., "{narrow}");

    // The button of an empty view fills it, and a badge counts for the tab.
    let x = f32::from(right.center().x);
    click(cx, x, f32::from(right.top()) + 63.);
    wait_for!(|app: &Workbench, _: &App| rows(app, "wide.right"));
    wait_for!(|app: &Workbench, _: &App| { app.stack_badge(&app.stack_of("wide.left")) == 3 });
    draw(cx, "panel-containers-badge");

    // The edge between two views follows the pointer.
    let (x, y) = (f32::from(right.left()), f32::from(right.center().y));
    drag(cx, x, y, x - 90., y);
    let moved = width(cx, "wide.right");
    let grown = moved - f32::from(right.size.width);
    assert!((grown - 90.).abs() < 2., "{grown}");

    // Headers work with the keyboard.
    let left = bounds(cx, "wide.left");
    click(
        cx,
        f32::from(left.left()) + 60.,
        f32::from(left.top()) + 10.,
    );
    assert_eq!(head(cx), "wide.left");
    assert_eq!(open(cx), "right");
    draw(cx, "panel-containers-closed");
    press(cx, "down");
    press(cx, "down");
    assert_eq!(head(cx), "wide.more");
    press(cx, "right");
    wait_for!(|app: &Workbench, _: &App| rows(app, "wide.more"));
    assert_eq!(open(cx), "right more");
    press(cx, "up");
    press(cx, "up");
    press(cx, "enter");
    assert_eq!(open(cx), "left right more");
    draw(cx, "panel-containers-three");

    // Views hide, show and go to other places.
    menu(cx, PaneAction::Toggle("wide.extra".into()));
    wait_for!(|app: &Workbench, _: &App| rows(app, "wide.extra"));
    assert_eq!(open(cx), "left right more extra");
    menu(cx, PaneAction::Toggle("wide.extra".into()));
    menu(cx, PaneAction::Move("wide.more".into()));
    choose(cx, "New Side Bar Entry");
    assert_eq!(open(cx), "left right");
    view.read_with(cx, |app, _| {
        assert_eq!(app.side_view(Side::Primary), Some("wide.more"));
        assert!(rows(app, "wide.more"));
    });
    draw(cx, "panel-containers-moved");
    execute(cx, "wide.more.resetViewLocation");
    wait_for!(|app: &Workbench, _: &App| app.view_locations.place("wide.more") == WIDE);
    assert_eq!(open(cx), "left right more");
    menu(cx, PaneAction::Toggle("wide.more".into()));

    // Beside the editor the views stand one above the other.
    run(cx, panel_position::RIGHT);
    let (left, right) = (bounds(cx, "wide.left"), bounds(cx, "wide.right"));
    assert_eq!(left.left(), right.left());
    assert!(left.bottom() <= right.top());
    draw(cx, "panel-containers-beside");
    run(cx, panel_position::BOTTOM);

    // The command of a container opens it, and closes the panel again.
    execute(cx, PAGE);
    #[cfg(any(target_os = "macos", windows))]
    {
        wait_for!(|app: &Workbench, _: &App| {
            app.on_screen("page.view") && app.view_page("page.view").is_some()
        });
        draw(cx, "panel-containers-page");
        assert_eq!(open(cx), "page.view");
        assert!(panel_focused(cx));
        execute(cx, "wide.count");
        wait_for!(|app: &Workbench, _: &App| app.stack_badge(&app.stack_of("page.view")) == 1);
        execute(cx, PAGE);
        wait_for!(|app: &Workbench, _: &App| !app.bottom_visible);
        // The page can come back with and without the keyboard.
        execute(cx, "page.showQuietly");
        wait_for!(|app: &Workbench, _: &App| app.on_screen("page.view"));
        draw(cx, "");
        assert!(!panel_focused(cx));
        execute(cx, "page.show");
        for _ in 0..200 {
            if panel_focused(cx) {
                break;
            }
            (cx.background_executor().timer(Duration::from_millis(25))).await;
        }
        assert!(panel_focused(cx));
    }

    // A condition brings a container and takes it away.
    execute(cx, "wide.later");
    wait_for!(|app: &Workbench, _: &App| tabs(app) == "wide page later");
    execute(cx, LATER);
    wait_for!(|app: &Workbench, _: &App| rows(app, "later.list"));
    draw(cx, "panel-containers-later");
    execute(cx, "wide.never");
    wait_for!(|app: &Workbench, _: &App| tabs(app) == "wide page");
    view.read_with(cx, |app, _| {
        assert_eq!(app.shown_panel_tab(), PanelTab::Own(Bottom::Problems));
    });

    // Output waits in the status bar if the user wants that.
    set(
        cx,
        "workbench.view.showQuietly",
        json!({"workbench.panel.output": true}),
    );
    execute(cx, "log.show");
    wait_for!(|app: &Workbench, _: &App| {
        app.quiet_output()
            .is_some_and(|(_, name)| name == "Wide Log")
    });
    assert!(view.read_with(cx, |app, _| app.bottom == Bottom::Problems));
    draw(cx, "panel-containers-quiet");
    let size = view
        .downgrade()
        .update_in(cx, |_, w, _| w.viewport_size())
        .unwrap();
    click(
        cx,
        f32::from(size.width) - 45.,
        f32::from(size.height) - 11.,
    );
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert!(app.bottom == Bottom::Output && app.quiet_output().is_none());
        assert_eq!(app.channels.label(), "Wide Log");
    });
    set(cx, "workbench.view.showQuietly", json!({}));

    // Quick Open finds them, and names in place of icons are the default.
    let targets = view.read_with(cx, |app, _| app.view_names("Panel"));
    assert!(
        targets.ends_with("Test Results, Wide, Page Box"),
        "{targets}"
    );
    set(cx, "workbench.panel.showLabels", json!(false));
    draw(cx, "panel-containers-icons");
    set(cx, "workbench.panel.showLabels", json!(true));

    // Everything is as before after a restart, also in another session.
    execute(cx, WIDE);
    wait_for!(|app: &Workbench, _: &App| rows(app, "wide.left"));
    let shares = width(cx, "wide.left") / width(cx, "wide.right");
    let saved = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let saved = app.snapshot_views();
            assert!(app.start_host(w, cx));
            assert!(app.trees.is_empty());
            saved
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| rows(app, "wide.left"));
    view.read_with(cx, |app, _| assert_eq!(app.snapshot_views(), saved));
    let again = width(cx, "wide.left") / width(cx, "wide.right");
    assert!((again - shares).abs() < 0.02, "{again} {shares}");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            // As a window starts: closed until the views are known.
            app.bottom = Bottom::Problems;
            app.bottom_visible = false;
            app.restore_views(saved.clone());
            assert_eq!(app.snapshot_views(), saved);
            assert!(app.start_host(w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| rows(app, "wide.left"));
    assert_eq!(open(cx), "left right");

    // Without its views the panel goes on with a tab of its own.
    run(cx, view_locations::RESET);
    assert_eq!(open(cx), "left right");
    println!(
        "Verified containers of extensions in the panel: tabs with badges, views side by side that size, close, hide and move, a page, conditions, quiet output and a restart."
    );
}
