//! Timeline, Open Editors, Graph and the lists of the debugger go to other
//! places with the mouse, menus and commands of extensions, and come back.
use super::*;
use crate::workbench::{
    debug::values::Pane,
    explorer::sections::Section,
    view_locations::{self, Builtin, Inner, PaneAction, Side},
};
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};

const OPEN: &str = "workbench.explorer.openEditorsView";
const TIMELINE: &str = "timeline";
const GRAPH: &str = "workbench.scm.history";
const VARIABLES: &str = "workbench.debug.variablesView";
const WATCH: &str = "workbench.debug.watchExpressionsView";
const EXPLORER: &str = "workbench.view.explorer";

pub(super) fn launch(root: &Path) -> Launch {
    let launch = breakpoints_probe::launch(root);
    let base = root.with_file_name("counting");
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.arg("-C").arg(&base);
        let user = ["user.name=Test", "user.email=test@example.invalid"];
        git.args(["-c", user[0], "-c", user[1]]);
        let output = git.args(args).output().unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    git(&["init", "--template=", "-b", "main"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "Start"]);
    fs::write(base.join("notes.txt"), "one\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "Notes"]);
    launch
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let execute = |cx: &mut AsyncApp, id: &str| view.read_with(cx, |app, _| app.execute(id));
    // What someone chooses in the menu of a view, and then where it goes.
    let relocate = |cx: &mut AsyncApp, id: &str, to: &str| {
        update(cx, &|app, w, cx| {
            app.pane_action(&PaneAction::Move(id.into()), w, cx)
        });
        let row = view.read_with(cx, |app, _| {
            let row = app.choices.iter().position(|choice| choice.title == to);
            row.expect(to)
        });
        for _ in 0..row {
            press(cx, "down");
        }
        press(cx, "enter");
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, side| view.read_with(cx, |app, _| app.open_views(side));
    let away =
        |cx: &mut AsyncApp, inner| view.read_with(cx, |app, _| app.view_locations.away(inner));
    let focused = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.sync_panes(w, cx);
                app.view_locations.panes.focused.clone().unwrap_or_default()
            })
            .unwrap()
    };
    let at = |cx: &mut AsyncApp, id: &str| -> Point<Pixels> {
        view.read_with(cx, |app, _| {
            app.view_locations.panes.bounds.borrow_mut().clear();
        });
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let all = app.view_locations.panes.bounds.borrow();
            let area = all.get(id).unwrap_or_else(|| panic!("{id} is not there"));
            area.center()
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
    let take = |cx: &mut AsyncApp, id: &str| {
        let position = at(cx, id);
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

    wait_for!(|app: &Workbench, _: &App| app.host.is_some());
    update(cx, &|app, w, cx| {
        let path = app.workspace.root.join("demo.counter");
        app.open_file(&path, None, w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.is_some_and(|doc| doc.language() == "counter")
    });

    // The header of Timeline goes to the end of the panel.
    run(cx, "explorer");
    run(cx, "output");
    take(cx, "head-timeline");
    let end = at(cx, "bar-rest-Panel");
    to(cx, end);
    draw(cx, "inner-views-drag");
    release(cx, end);
    assert!(away(cx, Inner::Timeline));
    assert_eq!(open(cx, Side::Panel), [TIMELINE]);
    assert_eq!(focused(cx), TIMELINE);
    wait_for!(|app: &Workbench, _: &App| {
        app.section_open(Section::Timeline) && !app.timeline.rows.is_empty()
    });
    press(cx, "down");
    view.read_with(cx, |app, _| {
        assert_eq!(app.timeline.selection.focus, Some(0));
        let explorer = app.inner_choices(Builtin::Explorer);
        assert_eq!(explorer, [Inner::OpenEditors, Inner::Outline]);
        let keys = app.view_context();
        for (name, value) in [("view.timeline.visible", "true"), ("focusedView", TIMELINE)] {
            assert!(keys.contains(&(name.into(), value.into())), "{name}");
        }
    });
    draw(cx, "inner-views-panel");

    // Open Editors, which was hidden, gets a place of its own.
    relocate(cx, OPEN, "New Secondary Side Bar Entry");
    assert_eq!(open(cx, Side::Secondary), [OPEN]);
    assert_eq!(focused(cx), OPEN);
    press(cx, "down");
    view.read_with(cx, |app, _| {
        assert!(app.open_editors.selected.is_some() && !app.open_editor_rows().is_empty());
    });

    // An extension puts the graph and the watch list beside Timeline.
    update(cx, &|app, w, cx| {
        let place = app.view_locations.place(TIMELINE);
        let arg = json!({"viewIds": [GRAPH, "nobody", WATCH], "destinationId": place});
        assert!(app.native_command("vscode.moveViews", &arg, w, cx));
    });
    assert_eq!(open(cx, Side::Panel), [TIMELINE, GRAPH, WATCH]);
    assert_eq!(focused(cx), GRAPH);
    wait_for!(|app: &Workbench, _: &App| app.graph.rows.len() > 1);
    press(cx, "end");
    view.read_with(cx, |app, _| {
        assert_eq!(app.graph.position(), Some(app.graph.rows.len() - 1));
        assert!(!app.side_visible(Sidebar::Git));
    });
    draw(cx, "inner-views-beside");
    // A tab of the panel has the same commands.
    execute(cx, "workbench.scm.history.toggleVisibility");
    wait_for!(|app: &Workbench, _: &App| app.view_locations.hidden(GRAPH));
    assert_eq!(open(cx, Side::Panel), [TIMELINE, WATCH]);
    execute(cx, "workbench.scm.history.focus");
    wait_for!(|app: &Workbench, _: &App| app.on_screen(GRAPH));
    assert_eq!(focused(cx), GRAPH);

    // The variables of a program that is stopped are above the open editors.
    let place = view.read_with(cx, |app, _| app.place_name(&app.view_locations.place(OPEN)));
    relocate(cx, VARIABLES, &place);
    assert_eq!(open(cx, Side::Secondary), [OPEN, VARIABLES]);
    update(cx, &|app, w, cx| app.focus_editor(w, cx));
    press(cx, "down");
    press(cx, "f9");
    wait_for!(|app: &Workbench, _: &App| app.debug.points.len() == 1);
    press(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| {
        let mut choices = app.choices.iter();
        choices.any(|item| item.title == "Debug Counter")
    });
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        let rows = app.debug.value_rows(Pane::Variables);
        rows.iter().any(|row| row.trail == ["Locals", "count"])
    });
    run(cx, "workbench.debug.action.focusVariablesView");
    assert_eq!(focused(cx), VARIABLES);
    press(cx, "down");
    view.read_with(cx, |app, _| {
        let chosen = app.debug.tree(Pane::Variables).list.chosen.clone();
        assert_eq!(chosen.unwrap(), ["Locals", "count"]);
    });
    run(cx, "debug.view");
    draw(cx, "inner-views-debugger");
    run(cx, "debug.stop");
    wait_for!(|app: &Workbench, _: &App| app.debug.active_session().is_none());
    execute(cx, "workbench.debug.variablesView.resetViewLocation");
    wait_for!(|app: &Workbench, _: &App| !app.view_locations.away(Inner::Variables));
    assert_eq!(focused(cx), VARIABLES);

    // The graph returns to Source Control, which opens under the pointer.
    run(cx, "explorer");
    execute(cx, "workbench.scm.history.focus");
    wait_for!(|app: &Workbench, _: &App| app.on_screen(GRAPH));
    take(cx, "head-workbench.scm.history");
    let icon = at(cx, "bar-workbench.view.scm");
    to(cx, icon);
    wait_for!(|app: &Workbench, _: &App| app.side_visible(Sidebar::Git));
    let list = point(px(200.), px(400.));
    to(cx, list);
    draw(cx, "inner-views-return");
    release(cx, list);
    assert!(!away(cx, Inner::Graph));
    assert_eq!(open(cx, Side::Panel), [TIMELINE, WATCH]);
    assert_eq!(focused(cx), GRAPH);
    wait_for!(|app: &Workbench, _: &App| app.on_screen(GRAPH) && app.graph.rows.len() > 1);
    draw(cx, "inner-views-home");
    // It can be hidden there too. A command that goes there shows it.
    execute(cx, "workbench.scm.history.removeView");
    wait_for!(|app: &Workbench, _: &App| !app.inner_shown(Inner::Graph));
    view.read_with(cx, |app, _| assert!(!app.on_screen(GRAPH)));
    draw(cx, "inner-views-hidden");
    execute(cx, "workbench.scm.history.focus");
    wait_for!(|app: &Workbench, _: &App| app.on_screen(GRAPH));

    // A container takes along what it still has.
    update(cx, &|app, w, cx| {
        app.move_container(EXPLORER, Side::Secondary, w, cx)
    });
    run(cx, "outline.focus");
    view.read_with(cx, |app, _| {
        assert_eq!(app.view_locations.side("outline"), Side::Secondary);
        assert!(app.section_open(Section::Outline));
    });
    execute(cx, "workbench.view.explorer.resetViewContainerLocation");
    wait_for!(|app: &Workbench, _: &App| {
        app.view_locations.side("outline") == Side::Primary && app.side_visible(Sidebar::Explorer)
    });

    // Another window of the profile has the same places.
    update(cx, &|app, w, cx| app.reload_places(w, cx));
    let moved = [Inner::OpenEditors, Inner::Timeline, Inner::Watch];
    for inner in Inner::ALL {
        assert_eq!(away(cx, inner), moved.contains(&inner), "{inner:?}");
    }
    run(cx, view_locations::RESET);
    for inner in Inner::ALL {
        assert!(!away(cx, inner), "{inner:?}");
    }
    view.read_with(cx, |app, _| assert!(!app.secondary.visible));
    draw(cx, "inner-views-reset");
    // A hidden list returns with a command that adds something to it.
    execute(cx, "workbench.debug.watchExpressionsView.removeView");
    wait_for!(|app: &Workbench, _: &App| !app.inner_shown(Inner::Watch));
    run(cx, "debug.watchAdd");
    view.read_with(cx, |app, _| assert!(app.inner_open(Inner::Watch)));
    press(cx, "escape");
    println!(
        "Verified Timeline, Open Editors, Graph, Watch and Variables in the panel and the secondary side bar with the mouse, menus and commands, hidden ones, and their return."
    );
}
