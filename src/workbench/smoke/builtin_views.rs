//! Views of extensions below the content of Explorer, Source Control, Run and
//! Debug and Testing: they open, share the room, hide, move and come back.
use super::*;
use crate::workbench::{
    parts::Container,
    view_locations::{Builtin, FOCUSED, PaneAction, Side},
};
use gpui::{AsyncApp, Bounds, Pixels};

const EXPLORER: &str = "workbench.explorer.fileView";
const CHANGES: &str = "workbench.scm";

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    Launch::from_args([
        root.to_owned().into_os_string(),
        file.to_owned().into_os_string(),
        "--extension".into(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("host/test/builtin-views-fixture")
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
    let open = |cx: &mut AsyncApp, side| {
        view.read_with(cx, |app, _| app.open_views(side).join(" "))
            .replace("guest.", "")
    };
    let bounds = |cx: &mut AsyncApp, id: &str| -> Bounds<Pixels> {
        draw(cx, "");
        view.read_with(cx, |app, _| app.view_locations.panes.bounds.borrow()[id])
    };
    let height = |cx: &mut AsyncApp, id: &str| f32::from(bounds(cx, id).size.height);
    let head = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.sync_panes(w, cx);
                app.view_locations.panes.head.clone().unwrap_or_default()
            })
            .unwrap()
    };
    // A click on a header gives it the keyboard.
    let press_header = |cx: &mut AsyncApp, id: &str| {
        let bounds = bounds(cx, id);
        let (x, y) = (f32::from(bounds.left()), f32::from(bounds.top()));
        click(cx, x + 60., y + 10.);
        draw(cx, "");
    };
    let rows = |app: &Workbench, id: &str| app.visible_tree(id).is_some_and(|t| !t.rows.is_empty());
    let icons = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let views = app.containers().into_iter();
            let views = views.filter_map(|container| match container {
                Container::Views(id) => Some(id),
                Container::Side(_) => None,
            });
            views.collect::<Vec<_>>().join(" ")
        })
    };

    // The headers are there before the extension runs, below Timeline.
    wait_for!(|app: &Workbench, _: &App| {
        !(app.view_locations.guests(Builtin::Explorer).views).is_empty()
    });
    press(cx, "cmd-shift-e");
    view.read_with(cx, |app, _| {
        assert!(app.trees.is_empty() && app.views.is_empty());
        let shown = app
            .view_locations
            .shown(&app.view_locations.guests(Builtin::Explorer));
        assert_eq!(shown, ["guest.scripts", "guest.page", "guest.lost"]);
    });
    assert_eq!(icons(cx), "");
    assert_eq!(open(cx, Side::Primary), "");
    draw(cx, "builtin-closed");
    let files = height(cx, EXPLORER);

    // The files keep most of the room. The edge between them can be moved.
    press_header(cx, "guest.scripts");
    wait_for!(|app: &Workbench, _: &App| rows(app, "guest.scripts"));
    assert_eq!(head(cx), "guest.scripts");
    assert_eq!(open(cx, Side::Primary), "scripts");
    let (above, below) = (height(cx, EXPLORER), height(cx, "guest.scripts"));
    assert!(
        above < files && (above - 4. * below).abs() < 5.,
        "{above} {below}"
    );
    let edge = bounds(cx, "guest.scripts");
    let (x, y) = (f32::from(edge.left()) + 60., f32::from(edge.top()));
    drag(cx, x, y, x, y - 120.);
    let moved = height(cx, "guest.scripts");
    assert!((moved - below - 120.).abs() < 2., "{below} {moved}");
    execute(cx, "guest.label");
    wait_for!(|app: &Workbench, _: &App| app.side_badge(Sidebar::Explorer) == Some(5));
    draw(cx, "builtin-scripts");

    // The arrow keys go from header to header.
    press(cx, "down");
    assert_eq!(head(cx), "guest.page");
    press(cx, "right");
    #[cfg(any(target_os = "macos", windows))]
    wait_for!(|app: &Workbench, _: &App| app.view_page("guest.page").is_some());
    assert_eq!(open(cx, Side::Primary), "scripts page");
    press(cx, "left");
    assert_eq!(open(cx, Side::Primary), "scripts");

    // Explorer needs only its headers while the files are closed.
    view.update(cx, |app, cx| {
        app.expanded = false;
        cx.notify();
    });
    let headers = height(cx, EXPLORER);
    assert!(headers < 100., "{headers}");
    assert!(height(cx, "guest.scripts") > moved);
    draw(cx, "builtin-headers");
    view.update(cx, |app, _| app.expanded = true);

    // Each view can hide, also when it has the keyboard.
    press_header(cx, "guest.lost");
    wait_for!(|app: &Workbench, _: &App| rows(app, "guest.lost"));
    execute(cx, "guest.lost.removeView");
    wait_for!(|app: &Workbench, _: &App| app.view_locations.hidden("guest.lost"));
    view.downgrade()
        .update_in(cx, |app, w, _| assert!(app.explorer.focus.is_focused(w)))
        .unwrap();
    execute(cx, "guest.extra.focus");
    wait_for!(|app: &Workbench, _: &App| rows(app, "guest.extra"));
    assert_eq!(open(cx, Side::Primary), "scripts extra");
    let choices = view.read_with(cx, |app, _| {
        ["guest.page", "guest.lost"].map(|id| app.can_hide(id))
    });
    assert_eq!(choices, [true, true]);

    // A view opens its container, whatever was shown.
    run(cx, "workbench.view.search");
    assert_eq!(open(cx, Side::Primary), "");
    execute(cx, "guest.branches.focus");
    wait_for!(|app: &Workbench, _: &App| rows(app, "guest.branches"));
    view.read_with(cx, |app, _| assert!(app.side_visible(Sidebar::Git)));
    draw(cx, "builtin-changes");
    let (above, below) = (height(cx, CHANGES), height(cx, "guest.branches"));
    assert!((above - 2. * below).abs() < 3., "{above} {below}");
    press_header(cx, CHANGES);
    assert_eq!(head(cx), CHANGES);
    assert!(height(cx, CHANGES) < 30.);
    draw(cx, "builtin-changes-closed");
    press(cx, "down");
    assert_eq!(head(cx), "guest.branches");
    press(cx, "up");
    press(cx, "enter");
    assert!((height(cx, CHANGES) - above).abs() < 2.);
    execute(cx, "guest.points.focus");
    wait_for!(|app: &Workbench, _: &App| rows(app, "guest.points"));
    view.read_with(cx, |app, _| assert!(app.side_visible(Sidebar::Debug)));
    draw(cx, "builtin-debug");
    run(cx, "workbench.view.testing");
    wait_for!(|app: &Workbench, _: &App| rows(app, "guest.results"));
    assert_eq!(open(cx, Side::Primary), "results");
    draw(cx, "builtin-testing");

    // The view with the keyboard moves. The others follow their container.
    execute(cx, "guest.scripts.focus");
    wait_for!(|app: &Workbench, _: &App| rows(app, "guest.scripts"));
    draw(cx, "");
    run(cx, FOCUSED);
    choose(cx, "New Secondary Side Bar Entry");
    assert_eq!(open(cx, Side::Secondary), "scripts");
    assert_eq!(open(cx, Side::Primary), "extra");
    view.read_with(cx, |app, _| {
        let stack = app.shown_stack(Side::Secondary).unwrap();
        assert_eq!(app.stack_heading(&stack), "Explorer: Scripts");
        assert!(app.view_locations.moved_away("guest.scripts"));
    });
    draw(cx, "builtin-moved");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.move_container(Builtin::Explorer.container(), Side::Secondary, w, cx)
        })
        .unwrap();
    draw(cx, "");
    assert_eq!(open(cx, Side::Secondary), "extra");
    draw(cx, "builtin-secondary");
    menu(cx, PaneAction::Move("guest.scripts".into()));
    choose(cx, "New Side Bar Entry");
    assert_eq!(icons(cx), "workbench.views.service.sidebar.1");
    assert_eq!(open(cx, Side::Primary), "scripts");
    draw(cx, "builtin-icon");
    execute(cx, "guest.scripts.resetViewLocation");
    wait_for!(|app: &Workbench, _: &App| {
        app.view_locations.within("guest.scripts") == Some(Builtin::Explorer)
    });
    // Which part has the keyboard is known once they are drawn.
    draw(cx, "");
    assert_eq!(
        (icons(cx).as_str(), open(cx, Side::Secondary).as_str()),
        ("", "scripts extra")
    );
    run(cx, view_locations::RESET);
    assert_eq!(open(cx, Side::Primary), "scripts extra");
    view.read_with(cx, |app, _| assert!(!app.secondary.visible));

    // Quick Open lists them with the built-in views.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("workbench.action.openView"), w, cx);
            let query = app.query.clone();
            query.update(cx, |query, cx| query.replace_all("view explorer", w, cx));
        })
        .unwrap();
    draw(cx, "");
    let found = view.read_with(cx, |app, _| {
        let titles = app.choices.iter().map(|choice| choice.title.to_string());
        titles.collect::<Vec<_>>().join(", ")
    });
    assert_eq!(
        found,
        "Explorer, Folders, Open Editors, Outline, Timeline, Scripts, Page, Extra, Lost"
    );
    press(cx, "escape");

    // A restart brings back what was open, how large it was and what was hidden.
    let saved = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let saved = app.snapshot_views();
            assert!(app.start_host(w, cx));
            assert!(app.trees.is_empty());
            saved
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| rows(app, "guest.scripts") && rows(app, "guest.extra"));
    view.read_with(cx, |app, _| {
        assert_eq!(app.snapshot_views(), saved);
        assert!(app.view_locations.hidden("guest.lost"));
    });
    draw(cx, "builtin-restored");
    println!(
        "Verified views of extensions in Explorer, Source Control, Run and Debug and Testing that open, share the room, hide, move alone or with their container, and return after a restart."
    );
}
