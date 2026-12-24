//! The names of the panel, headers, buttons and links of empty views without
//! a mouse.
use super::*;
use crate::workbench::{
    parts::PanelTab,
    view_locations::{self, Side},
};
use gpui::{AnyWindowHandle, AsyncApp, KeyUpEvent, PlatformInput};

const OUTPUT: &str = "workbench.panel.output";
const PROBLEMS: &str = "workbench.panel.markers";
const WIDE: &str = "workbench.view.extension.wide";
const FILL: &str = "empty-view-wide.right-1";

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test");
    let extension = |name: &str| fixtures.join(name).into_os_string();
    Launch::from_args([
        root.to_owned().into_os_string(),
        file.to_owned().into_os_string(),
        "--extension".into(),
        extension("panel-containers-fixture"),
        "--extension".into(),
        extension("views-welcome-fixture"),
    ])
    .unwrap()
}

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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        let keystroke = view.read_with(cx, |_, cx| keystroke(name, cx));
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let bar = |cx: &mut AsyncApp, side: Side| {
        view.downgrade()
            .update_in(cx, |app, w, _| app.bar_at(side).focus.is_focused(w))
            .unwrap()
    };
    let place = |cx: &mut AsyncApp, side: Side| view.read_with(cx, |app, _| app.bar_place(side));
    let reached =
        |cx: &mut AsyncApp, id: &'static str| view.read_with(cx, |app, _| app.reached(&id.into()));
    let head =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.view_locations.panes.head.clone());
    let within = |cx: &mut AsyncApp, id: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let focus = app.view_locations.panes.focus(id).unwrap();
                focus.body.contains_focused(w, cx)
            })
            .unwrap()
    };
    // One menu, below what it is about.
    let menu = |cx: &mut AsyncApp, name: &'static str, about: &str| {
        press(cx, name);
        let [(id, at)] = &menu_key_probe::opened()[..] else {
            panic!("{name} opens one menu for {about}");
        };
        assert_eq!(id, about);
        (f32::from(at.x), f32::from(at.y))
    };
    let rows = |app: &Workbench, id: &str| app.visible_tree(id).map(|tree| tree.rows.len());

    // Shift+Tab goes from a view to the names of the panel.
    wait_for!(|app: &Workbench, _: &App| app.stack_named(WIDE).is_some());
    run(cx, "output");
    for _ in 0..20 {
        press(cx, "shift-tab");
        if bar(cx, Side::Panel) {
            break;
        }
    }
    assert!(bar(cx, Side::Panel));
    assert_eq!(place(cx, Side::Panel).as_deref(), Some(OUTPUT));
    press(cx, "right");
    assert_eq!(
        place(cx, Side::Panel).as_deref(),
        Some("workbench.panel.repl")
    );
    draw(cx, "view-keys-tabs");
    let (console, top) = menu(cx, "shift-f10", "workbench.panel.repl");
    press(cx, "home");
    // The name stays at the first and the last one.
    press(cx, "left");
    assert_eq!(place(cx, Side::Panel).as_deref(), Some(PROBLEMS));
    let (first, same) = menu(cx, "menu", PROBLEMS);
    assert!(first + 100. < console && same == top, "{first} {console}");
    press(cx, "enter");
    view.read_with(cx, |app, _| {
        assert_eq!(app.shown_panel_tab(), PanelTab::Own(Bottom::Problems));
    });
    assert!(!bar(cx, Side::Panel));

    // Names without room are behind the last button. Its menu opens below it.
    let width = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_bottom(Bottom::Output, w, cx);
            w.focus(&app.bar_at(Side::Panel).focus.clone(), cx);
            std::mem::replace(&mut app.sidebar_width, 380.)
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "");
    press(cx, "end");
    draw(cx, "view-keys-more");
    view.read_with(cx, |app, _| {
        let at = app.bar_at(Side::Panel).at.as_deref();
        assert_eq!(at, Some("panel-more-tabs"));
        assert!(!app.strip_tabs()[1].is_empty() && app.bar_place(Side::Panel).is_none());
    });
    let (more, same) = menu(cx, "enter", "panel-more-tabs");
    assert!(more > console && same == top, "{more} {console}");
    view.update(cx, |app, _| app.sidebar_width = width);
    draw(cx, "");

    // Tab goes through the views that stand side by side, and to a button.
    view.read_with(cx, |app, _| app.execute(WIDE));
    wait_for!(|app: &Workbench, _: &App| rows(app, "wide.left") == Some(3)
        && rows(app, "wide.right") == Some(0));
    draw(cx, "");
    assert!(within(cx, "wide.left"));
    press(cx, "tab");
    assert_eq!(head(cx).as_deref(), Some("wide.right"));
    let (_, below) = menu(cx, "shift-f10", "wide.right");
    assert!(below > top);
    // The buttons of the header come before the content.
    for _ in 0..5 {
        press(cx, "tab");
        if within(cx, "wide.right") {
            break;
        }
        assert!(!reached(cx, FILL));
    }
    assert!(within(cx, "wide.right") && !reached(cx, FILL));
    press(cx, "tab");
    assert!(reached(cx, FILL));
    draw(cx, "view-keys-button");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| rows(app, "wide.right").is_some_and(|rows| rows > 0));
    draw(cx, "");
    draw(cx, "");
    // The button is gone, and the view keeps the keyboard.
    assert!(within(cx, "wide.right"));
    press(cx, "down");
    draw(cx, "view-keys-filled");

    // The arrow keys go from header to header.
    for _ in 0..5 {
        press(cx, "shift-tab");
        if head(cx).is_some() {
            break;
        }
    }
    assert_eq!(head(cx).as_deref(), Some("wide.right"));
    press(cx, "up");
    assert_eq!(head(cx).as_deref(), Some("wide.left"));
    press(cx, "enter");
    view.read_with(cx, |app, _| {
        assert_eq!(app.open_views(Side::Panel), ["wide.right"]);
    });
    press(cx, "right");
    view.read_with(cx, |app, _| {
        assert_eq!(app.open_views(Side::Panel), ["wide.left", "wide.right"]);
    });

    // Tab stops once at a link, however many words it has.
    view.read_with(cx, |app, _| app.execute("welcome.tasks.focus"));
    wait_for!(|app: &Workbench, _: &App| rows(app, "welcome.tasks") == Some(0));
    draw(cx, "");
    draw(cx, "");
    let mut stops = vec![];
    for _ in 0..3 {
        press(cx, "tab");
        let all = [
            "empty-view-welcome.tasks-1",
            "empty-view-welcome.tasks-2-1",
            "empty-view-welcome.tasks-2-3",
        ];
        stops.extend(all.into_iter().position(|id| reached(cx, id)));
    }
    assert_eq!(stops, [0, 1, 2]);
    draw(cx, "view-keys-link");
    press(cx, "space");
    wait_for!(|app: &Workbench, _: &App| rows(app, "welcome.tasks") == Some(2));
    draw(cx, "");
    draw(cx, "");
    assert!(within(cx, "welcome.tasks"));

    // The names of the secondary side bar have the same keys.
    run(cx, view_locations::PANEL_TO_SECONDARY);
    for _ in 0..20 {
        press(cx, "shift-tab");
        if bar(cx, Side::Secondary) {
            break;
        }
    }
    assert!(bar(cx, Side::Secondary));
    press(cx, "home");
    draw(cx, "view-keys-secondary");
    assert_eq!(place(cx, Side::Secondary).as_deref(), Some(PROBLEMS));
    press(cx, "right");
    let (_, above) = menu(cx, "shift-f10", OUTPUT);
    assert!(above < top);
    press(cx, "enter");
    view.read_with(cx, |app, _| assert!(app.tab_open(Bottom::Output)));
    assert!(!bar(cx, Side::Secondary));
    // An icon in the activity bar has its menu, too.
    run(cx, "workbench.action.focusActivityBar");
    let (_, icon) = menu(cx, "shift-f10", "workbench.view.explorer");
    assert!(icon > above, "{icon} {above}");
    println!(
        "Verified the names of the panel and of the secondary side bar, headers, buttons and links of empty views with the keyboard."
    );
}
