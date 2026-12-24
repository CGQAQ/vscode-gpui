//! Icons, names and headers of views that go elsewhere with the mouse, the
//! order of the bars, and containers without an icon or a number.
use super::*;
use crate::workbench::{
    parts::PanelTab,
    view_locations::{self, PaneAction, Side},
};
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};

const EXPLORER: &str = "workbench.view.explorer";
const SEARCH: &str = "workbench.view.search";
const PROBLEMS: &str = "workbench.panel.markers";
const PROBLEM_LIST: &str = "workbench.panel.markers.view";
const OUTPUT: &str = "workbench.panel.output";
const TASKS: &str = "workbench.panel.tasks";
const WIDE: &str = "workbench.view.extension.wide";
const PAGE: &str = "workbench.view.extension.page";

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
    let menu = |cx: &mut AsyncApp, action: PaneAction| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.pane_action(&action, w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let names = |cx: &mut AsyncApp, side: Side| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let bar = app.bar(side).into_iter();
            let names = bar.map(|id| app.place_name(&id));
            names.collect::<Vec<_>>().join(", ")
        })
    };
    // A point of something on the screen, from 0 to 1 in both directions.
    let at = |cx: &mut AsyncApp, id: &str, [x, y]: [f32; 2]| -> Point<Pixels> {
        view.read_with(cx, |app, _| {
            app.view_locations.panes.bounds.borrow_mut().clear();
        });
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let all = app.view_locations.panes.bounds.borrow();
            let area = all.get(id).or_else(|| all.get(&format!("alone-{id}")));
            let area = area.unwrap_or_else(|| panic!("{id} is not there"));
            area.origin + point(area.size.width * x, area.size.height * y)
        })
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(event, cx);
            })
            .unwrap();
    };
    let to = |cx: &mut AsyncApp, position: Point<Pixels>| {
        let event = MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        };
        send(cx, PlatformInput::MouseMove(event));
    };
    let take = |cx: &mut AsyncApp, position: Point<Pixels>| {
        let event = MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseDown(event));
        to(cx, position + point(px(5.), px(3.)));
    };
    let release = |cx: &mut AsyncApp, position: Point<Pixels>| {
        let event = MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseUp(event));
        draw(cx, "");
        draw(cx, "");
    };
    let middle = [0.5, 0.5];
    let drag = |cx: &mut AsyncApp, from: &str, place: &str, spot: [f32; 2], picture: &str| {
        let start = at(cx, from, middle);
        take(cx, start);
        // Some targets are there only during a drag.
        let end = at(cx, place, spot);
        to(cx, end);
        draw(cx, picture);
        release(cx, end);
    };
    let has_keyboard = |cx: &mut AsyncApp, side: Side| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.side_focus(side).contains_focused(w, cx)
            })
            .unwrap()
    };

    wait_for!(|app: &Workbench, _: &App| app.stack_named(WIDE).is_some());
    run(cx, "output");
    let all = "Problems, Output, Debug Console, Terminal, Ports, Tasks, Wide, Page Box";
    assert_eq!(names(cx, Side::Panel), all);
    let icons = "Explorer, Search, Source Control, Run and Debug, Extensions, Testing";
    assert_eq!(names(cx, Side::Primary), icons);

    // A tab goes before another one, and behind the last.
    let (wide, output) = (format!("bar-{WIDE}"), format!("bar-{OUTPUT}"));
    drag(cx, &wide, &output, [0.2, 0.5], "drag-containers-line");
    assert_eq!(
        names(cx, Side::Panel),
        "Problems, Wide, Output, Debug Console, Terminal, Ports, Tasks, Page Box"
    );
    view.read_with(cx, |app, _| {
        assert_eq!(app.shown_panel_tab(), PanelTab::Views(WIDE.into()));
    });
    drag(cx, &wide, "bar-rest-Panel", middle, "");
    assert_eq!(
        names(cx, Side::Panel),
        "Problems, Output, Debug Console, Terminal, Ports, Tasks, Page Box, Wide"
    );
    // A drag that ends beside a target changes nothing.
    let before = names(cx, Side::Panel);
    let start = at(cx, &wide, middle);
    take(cx, start);
    view.read_with(cx, |app, cx| assert!(app.carried(cx).is_some()));
    let status = point(start.x, handle_bottom(handle, cx) - px(4.));
    to(cx, status);
    release(cx, status);
    assert_eq!(names(cx, Side::Panel), before);
    view.read_with(cx, |app, cx| assert!(app.carried(cx).is_none()));

    // To the activity bar, behind the first icon, and an icon to the end.
    let (problems, files) = (format!("bar-{PROBLEMS}"), format!("bar-{EXPLORER}"));
    drag(cx, &problems, &files, [0.5, 0.8], "drag-containers-icon");
    assert_eq!(
        names(cx, Side::Primary),
        "Explorer, Problems, Search, Source Control, Run and Debug, Extensions, Testing"
    );
    assert!(has_keyboard(cx, Side::Primary));
    let search = format!("bar-{SEARCH}");
    drag(cx, &search, "bar-rest-Primary", middle, "");
    let moved = "Explorer, Problems, Source Control, Run and Debug, Extensions, Testing, Search";
    assert_eq!(names(cx, Side::Primary), moved);

    // Someone waits above an icon with a view. What is behind it opens, and
    // the view goes there.
    run(cx, "explorer");
    let start = at(cx, "bar-workbench.panel.output", middle);
    let icon = at(cx, &problems, middle);
    take(cx, start);
    to(cx, icon);
    wait_for!(|app: &Workbench, _: &App| app.tab_open(Bottom::Problems));
    let end = at(cx, PROBLEM_LIST, [0.5, 0.7]);
    to(cx, end);
    draw(cx, "drag-containers-below");
    release(cx, end);
    let open = |cx: &mut AsyncApp, side: Side| view.read_with(cx, |app, _| app.open_views(side));
    assert_eq!(open(cx, Side::Primary), [PROBLEM_LIST, OUTPUT]);
    assert!(has_keyboard(cx, Side::Primary));

    // The header of a view takes it above the other one, and so do the keys.
    let head = format!("head-{OUTPUT}");
    drag(cx, &head, PROBLEM_LIST, [0.5, 0.2], "drag-containers-above");
    assert_eq!(open(cx, Side::Primary), [OUTPUT, PROBLEM_LIST]);
    key(cx, "cmd-k");
    key(cx, "down");
    draw(cx, "");
    assert_eq!(open(cx, Side::Primary), [PROBLEM_LIST, OUTPUT]);
    key(cx, "cmd-k");
    key(cx, "up");
    draw(cx, "");
    assert_eq!(open(cx, Side::Primary), [OUTPUT, PROBLEM_LIST]);
    key(cx, "cmd-k");
    key(cx, "up");
    draw(cx, "");
    assert_eq!(open(cx, Side::Primary), [OUTPUT, PROBLEM_LIST]);
    // Its header takes a view out, to a place of its own.
    drag(cx, &head, "bar-rest-Panel", middle, "");
    assert_eq!(open(cx, Side::Panel), [OUTPUT]);
    assert_eq!(
        names(cx, Side::Panel),
        "Debug Console, Terminal, Ports, Tasks, Page Box, Wide, Output"
    );
    // A container that joins another one brings all of its views.
    let left = at(cx, &wide, middle);
    let page = at(cx, OUTPUT, [0.8, 0.5]);
    take(cx, left);
    to(cx, page);
    draw(cx, "drag-containers-beside");
    release(cx, page);
    view.read_with(cx, |app, _| {
        let views = app.stack_of(OUTPUT).views;
        assert_eq!(views[..3], [OUTPUT, "wide.left", "wide.right"]);
        assert!(app.stack_named(WIDE).is_none());
    });

    // A container without an icon is there as long as it is open.
    menu(cx, PaneAction::Hide(SEARCH.into()));
    let hidden = "Explorer, Problems, Source Control, Run and Debug, Extensions, Testing";
    assert_eq!(names(cx, Side::Primary), hidden);
    run(cx, "search");
    assert_eq!(names(cx, Side::Primary), moved);
    draw(cx, "drag-containers-hidden");
    // The keys leave out what is hidden.
    run(cx, "explorer");
    run(cx, "workbench.action.previousSideBarView");
    view.read_with(cx, |app, _| assert_eq!(app.sidebar, Sidebar::Testing));
    // Explorer comes next if the open one leaves.
    menu(cx, PaneAction::Hide("workbench.view.extension.test".into()));
    view.read_with(cx, |app, _| {
        assert!(app.sidebar == Sidebar::Explorer && app.sidebar_visible);
        assert!(!app.view_locations.pinned(SEARCH) && app.can_unpin(EXPLORER));
    });
    menu(cx, PaneAction::List(SEARCH.into()));
    assert!(has_keyboard(cx, Side::Primary));
    view.read_with(cx, |app, _| {
        assert!(app.view_locations.pinned(SEARCH));
        assert_eq!(app.sidebar, Sidebar::Search);
    });

    // A number that nobody wants to see.
    view.read_with(cx, |app, _| app.execute(PAGE));
    wait_for!(|app: &Workbench, _: &App| {
        app.on_screen("page.view") && app.view_page("page.view").is_some()
    });
    view.read_with(cx, |app, _| app.execute("wide.count"));
    let badge = |app: &Workbench| app.panel_tab_badge(&PanelTab::Views(PAGE.into()));
    wait_for!(|app: &Workbench, _: &App| badge(app) == Some(1));
    menu(cx, PaneAction::Count(PAGE.into()));
    view.read_with(cx, |app, _| assert_eq!(badge(app), None));

    // A panel without tabs says what it is for.
    run(cx, view_locations::PANEL_TO_SECONDARY);
    run(cx, "panel");
    let full = names(cx, Side::Secondary);
    assert!(full.contains("Terminal") && names(cx, Side::Panel).is_empty());
    let tasks = at(cx, &format!("bar-{TASKS}"), middle);
    let empty = at(cx, "part-Panel", middle);
    take(cx, tasks);
    to(cx, empty);
    draw(cx, "drag-containers-empty");
    release(cx, empty);
    assert_eq!(names(cx, Side::Panel), "Tasks");
    view.read_with(cx, |app, _| {
        assert!(app.tab_open(Bottom::Tasks));
        // The last tab stays.
        assert!(!app.can_unpin(TASKS));
    });

    // Another window of the profile, and the next start, have the same bars.
    let bars = Side::ALL.map(|side| names(cx, side));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.reload_places(w, cx))
        .unwrap();
    assert_eq!(Side::ALL.map(|side| names(cx, side)), bars);
    // What returns to its place is where it was at first.
    run(cx, view_locations::RESET);
    assert_eq!(
        names(cx, Side::Panel),
        "Problems, Output, Debug Console, Terminal, Ports, Tasks, Wide, Page Box"
    );
    view.read_with(cx, |app, _| {
        assert!(!app.view_locations.pinned("workbench.view.extension.test"));
        assert_eq!(badge(app), None);
    });
    draw(cx, "drag-containers-reset");
    println!(
        "Verified icons, names and headers of views that go to other bars, views and an empty panel with the mouse, a container that opens under them, their order with the keys, and containers without an icon or a number."
    );
}

fn handle_bottom(handle: AnyWindowHandle, cx: &mut AsyncApp) -> Pixels {
    handle
        .update(cx, |_, w, _| w.viewport_size().height)
        .unwrap()
}
