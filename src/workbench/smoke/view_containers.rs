//! Containers of extensions with an icon from the start, and several views
//! in one bar that open, close, hide and move.
use super::*;
use crate::workbench::{
    parts::Container,
    view_locations::{PaneAction, Side},
};
use gpui::{AsyncApp, Bounds, Pixels};

const BOX: &str = "workbench.view.extension.tool-box";
const SINGLE: &str = "workbench.view.extension.tool-single";
const ASIDE: &str = "workbench.view.extension.tool-aside";

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    Launch::from_args([
        root.to_owned().into_os_string(),
        file.to_owned().into_os_string(),
        "--extension".into(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("host/test/view-containers-fixture")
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
            .replace("box.", "")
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
    let heading = |cx: &mut AsyncApp, side| {
        view.read_with(cx, |app, _| {
            app.stack_heading(&app.shown_stack(side).unwrap())
        })
    };
    let rows = |app: &Workbench, id: &str| app.visible_tree(id).is_some_and(|t| !t.rows.is_empty());
    let icons = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let views = app.containers().into_iter();
            views
                .filter_map(|container| match container {
                    Container::Views(id) => Some(id),
                    Container::Side(_) => None,
                })
                .collect::<Vec<_>>()
        })
    };

    // Icons are there before any extension runs. One without views is not.
    wait_for!(|app: &Workbench, _: &App| !app.stacks(Side::Primary).is_empty());
    assert_eq!(icons(cx), [BOX, SINGLE]);
    view.read_with(cx, |app, _| {
        assert!(app.trees.is_empty() && app.views.is_empty());
    });
    wait_for!(|app: &Workbench, _: &App| {
        let art = app.stack_art(&app.stack_named(BOX).unwrap()).unwrap();
        matches!(app.picture(art), Some(menus::TitleArt::Glyph(_)))
    });
    draw(cx, "containers-start");

    // The icon opens the container. Closed and hidden views do not start.
    run(cx, "workbench.action.focusActivityBar");
    press(cx, "end");
    press(cx, "up");
    press(cx, "up");
    press(cx, "up");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| rows(app, "box.files"));
    assert_eq!(heading(cx, Side::Primary), "Tool Box");
    assert_eq!(open(cx, Side::Primary), "files");
    view.read_with(cx, |app, _| {
        assert_eq!(app.trees.len(), 1);
        assert!(app.views.is_empty() && app.view_locations.pending.is_empty());
    });
    let focused = |cx: &mut AsyncApp, id: &str| {
        view.downgrade()
            .update_in(cx, |app, w, _| {
                app.view_locations
                    .panes
                    .focus(id)
                    .unwrap()
                    .body
                    .is_focused(w)
            })
            .unwrap()
    };
    assert!(focused(cx, "box.files"));
    draw(cx, "containers-box");

    // The keys of a header. The first opening starts the page.
    let files = bounds(cx, "box.files");
    let x = f32::from(files.left()) + 60.;
    click(cx, x, f32::from(files.top()) + 8.);
    assert_eq!(
        (head(cx).as_str(), open(cx, Side::Primary).as_str()),
        ("box.files", "")
    );
    press(cx, "right");
    assert_eq!(open(cx, Side::Primary), "files");
    press(cx, "down");
    assert_eq!(head(cx), "box.page");
    press(cx, "right");
    #[cfg(any(target_os = "macos", windows))]
    wait_for!(|app: &Workbench, _: &App| app.view_page("box.page").is_some());
    assert_eq!(open(cx, Side::Primary), "files page");
    assert_eq!(head(cx), "box.page");
    press(cx, "left");
    assert_eq!(open(cx, Side::Primary), "files");
    #[cfg(any(target_os = "macos", windows))]
    wait_for!(|app: &Workbench, _: &App| {
        app.view_page("box.page")
            .is_some_and(|page| !page.panel.visible())
    });
    press(cx, "space");
    assert_eq!(open(cx, Side::Primary), "files page");
    press(cx, "up");
    assert_eq!(head(cx), "box.files");
    press(cx, "down");

    // The files have twice the room. The edge below them follows the pointer.
    let (above, below) = (height(cx, "box.files"), height(cx, "box.page"));
    assert!((above - 2. * below).abs() < 2., "{above} {below}");
    draw(cx, "containers-two");
    let edge = f32::from(bounds(cx, "box.page").top());
    drag(cx, x, edge, x, edge - 100.);
    let moved = height(cx, "box.files");
    assert!((moved - (above - 100.)).abs() < 2., "{moved}");
    let both = moved + height(cx, "box.page");
    assert!((both - above - below).abs() < 1., "{both}");

    // Nothing serves this view until its extension says so.
    press(cx, "down");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.view_locations.failed.contains("box.late"));
    draw(cx, "containers-missing");
    execute(cx, "box.register");
    wait_for!(|app: &Workbench, _: &App| rows(app, "box.late"));
    assert_eq!(head(cx), "box.late");

    // Descriptions and badges stand in the header and at the icon.
    execute(cx, "box.label");
    wait_for!(|app: &Workbench, _: &App| app.view_badge("box.files").is_some());
    view.read_with(cx, |app, _| {
        assert_eq!(app.view_description("box.files").unwrap(), "on disk");
        assert_eq!(app.stack_badge(&app.stack_of("box.files")), 4);
    });
    draw(cx, "containers-labels");

    // Any window keeps what was hidden. One view always stays.
    for id in ["box.page", "box.late"] {
        menu(cx, PaneAction::Toggle(id.into()));
    }
    assert_eq!(open(cx, Side::Primary), "files");
    assert_eq!(heading(cx, Side::Primary), "Tool Box: Files");
    menu(cx, PaneAction::Toggle("box.files".into()));
    view.read_with(cx, |app, _| {
        assert!(!app.view_locations.hidden("box.files") && !app.can_hide("box.files"));
        let other = view_locations::Locations::load();
        assert!(other.hidden("box.page") && !other.hidden("box.files"));
    });
    draw(cx, "containers-alone");
    menu(cx, PaneAction::Toggle("box.extra".into()));
    wait_for!(|app: &Workbench, _: &App| rows(app, "box.extra"));
    assert_eq!(open(cx, Side::Primary), "files extra");
    execute(cx, "box.extra.removeView");
    wait_for!(|app: &Workbench, _: &App| app.view_locations.hidden("box.extra"));
    execute(cx, "box.page.toggleVisibility");
    wait_for!(|app: &Workbench, _: &App| app.on_screen("box.page"));

    // A view that moves away has its own name and picture.
    menu(cx, PaneAction::Move("box.page".into()));
    choose(cx, "New Secondary Side Bar Entry");
    assert_eq!(open(cx, Side::Primary), "files");
    assert_eq!(open(cx, Side::Secondary), "page");
    assert_eq!(heading(cx, Side::Secondary), "Web Tools: Page");
    view.read_with(cx, |app, _| {
        let art = app.stack_art(&app.stack_of("box.page")).unwrap();
        assert_eq!(art.icon_id.as_deref(), Some("globe"));
    });
    draw(cx, "containers-moved");
    execute(cx, "box.page.resetViewLocation");
    wait_for!(|app: &Workbench, _: &App| app.view_locations.place("box.page") == BOX);
    assert_eq!(open(cx, Side::Primary), "files page");

    // Quick Open finds a hidden view under the name of its container.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("workbench.action.openView"), w, cx);
            let query = app.query.clone();
            query.update(cx, |query, cx| query.replace_all("view tool box", w, cx));
        })
        .unwrap();
    draw(cx, "containers-quick");
    let found = view.read_with(cx, |app, _| {
        let titles = app.choices.iter().map(|choice| choice.title.to_string());
        titles.collect::<Vec<_>>().join(", ")
    });
    assert_eq!(found, "Tool Box, Files, Page, Late, Extra");
    press(cx, "escape");

    // Both bars show several views. Their commands are in the list.
    let listed = view.read_with(cx, |app, cx| {
        ["View: Show Aside", "View: Show Nothing here"].map(|title| {
            app.palette_entries(cx)
                .any(|(command, _)| command.title == title)
        })
    });
    assert_eq!(listed, [true, false]);
    execute(cx, ASIDE);
    wait_for!(|app: &Workbench, _: &App| rows(app, "aside.first") && rows(app, "aside.second"));
    assert_eq!(heading(cx, Side::Secondary), "Aside");
    draw(cx, "containers-both");

    // A closed bar tells its views, and a restart brings everything back.
    execute(cx, "box.report");
    // The first answer must not count as the second one.
    wait_for!(|app: &Workbench, _: &App| {
        let text = app.toast.as_ref().map(|(_, text)| text.as_str());
        text.is_some_and(|text| text.contains(r#"["aside.second",true]"#))
    });
    run(cx, "sidebar");
    view.update(cx, |app, _| app.toast = None);
    execute(cx, "box.report");
    wait_for!(|app: &Workbench, _: &App| {
        let text = app.toast.as_ref().map(|(_, text)| text.as_str());
        text.is_some_and(|text| text.contains(r#"["box.files",false]"#))
    });
    let saved = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let saved = app.snapshot_views();
            assert!(app.start_host(w, cx));
            assert!(app.trees.is_empty());
            saved
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| rows(app, "aside.first") && rows(app, "aside.second"));
    view.read_with(cx, |app, _| {
        assert_eq!(app.snapshot_views(), saved);
        assert!(app.loaded_view("box.files").is_none());
    });
    run(cx, "sidebar");
    wait_for!(|app: &Workbench, _: &App| rows(app, "box.files"));
    assert_eq!(open(cx, Side::Primary), "files page");
    let again = height(cx, "box.files");
    let part = again / (again + height(cx, "box.page"));
    assert!((part - moved / both).abs() < 0.01, "{part} {moved} {both}");

    println!(
        "Verified the icons of extension containers before they start, views that open, close, share the room, hide, move and come back, missing providers and a restart."
    );
}
