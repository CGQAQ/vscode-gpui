//! Views and containers of the app that go to other parts: a tab beside
//! another one, the terminal in a side bar, Explorer in the panel, whole parts,
//! and the places in the profile.
use super::*;
use crate::workbench::{
    parts::PanelTab,
    view_locations::{self, Builtin, PaneAction, Side},
};
use gpui::{AsyncApp, Bounds, Pixels};

const WIDE: &str = "workbench.view.extension.wide";
const EXPLORER: &str = "workbench.view.explorer";
const PROBLEMS: &str = "workbench.panel.markers.view";
const OUTPUT: &str = "workbench.panel.output";

pub(super) async fn exercise(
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
        draw(cx, "");
    };
    let titles = |cx: &mut AsyncApp| -> Vec<String> {
        view.read_with(cx, |app, _| {
            let titles = app.choices.iter().map(|choice| choice.title.to_string());
            titles.collect()
        })
    };
    let choose = |cx: &mut AsyncApp, title: &str| {
        let row = titles(cx).iter().position(|other| other == title);
        for _ in 0..row.expect(title) {
            press(cx, "down");
        }
        press(cx, "enter");
        draw(cx, "");
    };
    let tabs = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let tabs = app.panel_containers().into_iter();
            let names = tabs.map(|tab| app.panel_tab_name(&tab));
            names.collect::<Vec<_>>().join(", ")
        })
    };
    let bounds = |cx: &mut AsyncApp, id: &str| -> Bounds<Pixels> {
        draw(cx, "");
        view.read_with(cx, |app, _| app.view_locations.panes.bounds.borrow()[id])
    };
    let has_keyboard = |cx: &mut AsyncApp, side: Side| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.side_focus(side).contains_focused(w, cx)
            })
            .unwrap()
    };

    wait_for!(|app: &Workbench, _: &App| app.stack_named(WIDE).is_some());
    // A terminal without a process.
    let terminal = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            for event in [
                json!({"op":"open", "id":1, "name":"Layout", "cwd":app.workspace.root,
                "args":[], "env":{}, "strict":true, "custom":true}),
                json!({"op":"data", "id":1, "text":"retained"}),
                json!({"op":"show", "id":1, "preserveFocus":false}),
            ] {
                app.terminal_event(serde_json::from_value(event).unwrap(), w, cx)
                    .unwrap();
            }
            app.active_terminal().unwrap().clone()
        })
        .unwrap();
    draw(cx, "");
    let all = "Problems, Output, Debug Console, Terminal, Ports, Tasks, Wide, Page Box";
    assert_eq!(tabs(cx), all);

    // The list names every view and where it is. Problems goes beside the
    // terminal, and both are on the screen.
    run(cx, view_locations::MOVE);
    let first = titles(cx);
    assert_eq!(first[0], "Explorer");
    assert!(first.contains(&"Problems".into()) && first.contains(&"Left".into()));
    draw(cx, "move-containers-views");
    choose(cx, "Problems");
    let places = titles(cx);
    assert_eq!(
        places[..4],
        [
            "New Side Bar Entry",
            "New Secondary Side Bar Entry",
            "Explorer",
            "Search"
        ],
        "{places:?}"
    );
    draw(cx, "move-containers-places");
    choose(cx, "Terminal");
    assert_eq!(
        tabs(cx),
        "Output, Debug Console, Terminal, Ports, Tasks, Wide, Page Box"
    );
    view.read_with(cx, |app, _| {
        assert_eq!(app.open_views(Side::Panel), ["terminal", PROBLEMS]);
        assert_eq!(app.shown_panel_tab(), PanelTab::Views("terminal".into()));
        assert!(app.tab_open(Bottom::Terminal) && app.tab_open(Bottom::Problems));
    });
    let (left, right) = (bounds(cx, "terminal"), bounds(cx, PROBLEMS));
    assert!(left.top() == right.top() && left.right() <= right.left());
    draw(cx, "move-containers-beside");
    // The keys of both still work.
    run(cx, "workbench.action.terminal.focus");
    let focused = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let terminal = app.active_terminal().unwrap().read(cx);
                terminal.owns_focus(w, cx)
            })
            .unwrap()
    };
    assert!(focused(cx));
    run(cx, "problems");
    assert!(!focused(cx) && has_keyboard(cx, Side::Panel));

    // The terminal takes its guest along to the side bar.
    menu(cx, PaneAction::Place("terminal".into(), Side::Primary));
    assert_eq!(
        tabs(cx),
        "Output, Debug Console, Ports, Tasks, Wide, Page Box"
    );
    view.read_with(cx, |app, cx| {
        assert_eq!(app.open_views(Side::Primary), ["terminal", PROBLEMS]);
        assert!(app.sidebar == Sidebar::Views && app.bottom == Bottom::Output);
        assert_eq!(app.place_name("terminal"), "Terminal");
        let same = app.active_terminal().unwrap();
        assert_eq!(same.entity_id(), terminal.entity_id());
        assert!(same.read(cx).contents().contains("retained"));
    });
    let (above, below) = (bounds(cx, "terminal"), bounds(cx, PROBLEMS));
    assert!(above.left() == below.left() && above.bottom() <= below.top());
    draw(cx, "move-containers-side");
    // Its command opens it there after another container.
    run(cx, "explorer");
    view.read_with(cx, |app, _| assert!(!app.tab_open(Bottom::Terminal)));
    run(cx, "workbench.action.terminal.focus");
    assert!(focused(cx) && has_keyboard(cx, Side::Primary));
    run(cx, "terminal");
    view.read_with(cx, |app, _| assert!(!app.tab_open(Bottom::Terminal)));
    run(cx, "terminal");
    assert!(focused(cx));

    // Explorer is a tab of the panel, with the same key.
    menu(cx, PaneAction::Place(EXPLORER.into(), Side::Panel));
    assert_eq!(
        tabs(cx),
        "Explorer, Output, Debug Console, Ports, Tasks, Wide, Page Box"
    );
    view.read_with(cx, |app, _| {
        assert!(app.bottom == Bottom::Views && app.bottom_visible);
        assert_eq!(app.shown_builtin(Side::Panel), Some(Builtin::Explorer));
    });
    assert!(has_keyboard(cx, Side::Panel));
    draw(cx, "move-containers-explorer");
    run(cx, "output");
    view.read_with(cx, |app, _| assert_eq!(app.bottom, Bottom::Output));
    press(cx, "cmd-shift-e");
    assert!(has_keyboard(cx, Side::Panel));
    view.read_with(cx, |app, _| {
        assert_eq!(app.shown_place(Side::Panel).as_deref(), Some(EXPLORER));
    });

    // The whole panel can go to the secondary side bar and back.
    run(cx, view_locations::PANEL_TO_SECONDARY);
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert!(!app.bottom_visible && app.secondary.visible);
        assert!(app.places(Side::Panel).is_empty());
        assert!(app.places(Side::Secondary).contains(&OUTPUT.into()));
    });
    draw(cx, "move-containers-secondary");
    // An empty panel opens, and says that it has nothing.
    run(cx, "panel");
    draw(cx, "move-containers-empty");
    run(cx, "panel");
    run(cx, "output");
    view.read_with(cx, |app, _| {
        assert_eq!(app.open_views(Side::Secondary), [OUTPUT]);
        assert!(!app.bottom_visible);
    });
    draw(cx, "move-containers-output");
    run(cx, view_locations::SECONDARY_TO_PANEL);
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert!(!app.secondary.visible && app.bottom_visible);
        assert!(app.places(Side::Secondary).is_empty());
        assert_eq!(app.bottom, Bottom::Output);
    });

    // Another window of the profile, and the next start, read the same places.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let places = app.places(Side::Panel);
            app.reload_places(w, cx);
            assert_eq!(app.places(Side::Panel), places);
        })
        .unwrap();

    // Reset Location is about one container. The command is about all.
    view.read_with(cx, |app, _| {
        assert!(app.can_reset("terminal") && app.can_reset(EXPLORER));
        assert!(!app.can_reset(OUTPUT));
    });
    menu(cx, PaneAction::ResetPlace(EXPLORER.into()));
    view.read_with(cx, |app, _| assert_eq!(app.sidebar, Sidebar::Explorer));
    run(cx, view_locations::RESET);
    assert_eq!(tabs(cx), all);
    view.read_with(cx, |app, _| {
        assert!(!app.view_locations.moved_away(PROBLEMS));
        assert!(!app.can_reset("terminal"));
    });
    run(cx, "workbench.action.terminal.focus");
    assert!(focused(cx) && has_keyboard(cx, Side::Panel));
    view.read_with(cx, |app, _| assert_eq!(app.bottom, Bottom::Terminal));
    draw(cx, "move-containers-reset");
    println!(
        "Verified tabs of the panel beside each other and in the side bars, Explorer in the panel, whole parts that move and return, the keys of moved views and their places in the profile."
    );
}
