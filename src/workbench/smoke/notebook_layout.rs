//! How notebooks look as a whole: the walkthrough and the commands for a
//! layout, names in the toolbar, the menu of the gear, and pages that start
//! again.
use super::*;
use crate::workbench::{developer::tool::Kind, walkthroughs};
use gpui::{AsyncApp, MouseMoveEvent, PlatformInput, point, px};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-layout");
    fs::create_dir_all(&base).unwrap();
    let page = base64::Engine::encode(&base64::prelude::BASE64_STANDARD, "<p id=text>A page</p>");
    let cells = json!([
        {"language": "markdown", "text": "# Layouts\nThis notebook looks different each time."},
        {"language": "plaintext", "text": "alpha"},
        {"language": "plaintext", "text": "a page",
            "outputs": [[{"mime": "text/html", "base64": page}]]},
    ]);
    let book = json!({ "cells": cells }).to_string();
    fs::write(base.join("layout.gpnb"), book).unwrap();
    fs::write(base.join("plain.txt"), "text").unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/notebook-look-fixture"),
        ],
    }
}

/// Whether a script in the page of the third cell says yes in time.
async fn asks(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
    script: &str,
) -> bool {
    for _ in 0..200 {
        let (tx, rx) = std::sync::mpsc::channel();
        view.read_with(cx, |app, _| {
            if let Some(Tab::Notebook(book)) = app.tabs.get(app.active) {
                book.ask_page(2, script, tx);
            }
        });
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        draw(cx, "");
        if rx.try_recv().is_ok_and(|answer| answer == "true") {
            return true;
        }
    }
    false
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("notebook-layout")).unwrap();
    let path = base.join("layout.gpnb");
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let get = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| app.settings.at(None, name, "").clone())
    };
    let layout = |cx: &mut AsyncApp, name: &str| {
        let arg = json!({"profile": name});
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.native_command(notebook::PROFILE, &arg, w, cx));
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };

    // The first notebook brings the walkthrough with the layouts along.
    let guided = notebook::GUIDED;
    let listed = |app: &Workbench| app.guides.find(walkthroughs::NOTEBOOKS).is_some();
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.notebook-look"));
    assert!(!view.read_with(cx, |app, _| listed(app)));
    set(cx, guided, json!(true));
    view.read_with(cx, |app, _| {
        assert!(listed(app) && app.guides.offers_layouts());
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.tool_page(Kind::Welcome).is_some());
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(app.notebook_index(&path), Some(app.active));
        assert!(app.groups.split() && !app.guides.offers_layouts());
        app.empty_views.links.borrow_mut().clear();
    });
    draw(cx, "notebook-layout-guide");
    let link = "command:notebook.setProfile?%7B%22profile%22%3A%22jupyter%22%7D";
    let at = view.read_with(cx, |app, _| app.empty_views.links.borrow()[link].center());
    click(cx, at.x.into(), at.y.into());
    let insert = "notebook.insertToolbarLocation";
    wait_for!(|app: &Workbench, _: &App| app.settings.get(insert, "") == "notebookToolbar");
    wait_for!(|app: &Workbench, _: &App| {
        let guide = app.guides.find(walkthroughs::NOTEBOOKS).unwrap();
        app.guides.is_done(&guide.steps[0])
    });
    assert_eq!(
        get(cx, "notebook.cellToolbarLocation"),
        json!({"default": "left"})
    );
    // Another notebook does not bring it again.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.notebook_index(&path).unwrap();
            app.activate(ix, w, cx);
        })
        .unwrap();
    run(cx, "workbench.action.closeEditorsInOtherGroups");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.close(app.notebook_index(&path).unwrap(), w, cx);
            app.open_notebook(&path, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    draw(cx, "");
    view.read_with(cx, |app, _| assert!(app.tool_page(Kind::Welcome).is_none()));
    draw(cx, "notebook-layout-jupyter");
    // The command brings it back.
    run(cx, "workbench.notebook.layout.select");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let page = app.tabs.iter().position(|tab| matches!(tab, Tab::Tool(_)));
            app.close(page.unwrap(), w, cx);
        })
        .unwrap();
    set(cx, guided, json!(false));
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));

    layout(cx, "colab");
    draw(cx, "notebook-layout-colab");
    assert_eq!(get(cx, "notebook.globalToolbar"), false);
    layout(cx, "default");
    layout(cx, "unknown");
    assert_eq!(get(cx, "notebook.globalToolbar"), true);
    assert_eq!(get(cx, insert), "both");
    draw(cx, "notebook-layout-default");

    // The names in the toolbar, and the buttons between the cells.
    let labels = "notebook.globalToolbarShowLabel";
    set(cx, labels, json!("never"));
    draw(cx, "notebook-layout-pictures");
    set(cx, labels, json!("dynamic"));
    draw(cx, "notebook-layout-dynamic");
    set(cx, labels, json!("always"));
    let hover = |cx: &mut AsyncApp| {
        let place = view.read_with(cx, |app, _| {
            let Tab::Notebook(book) = &app.tabs[app.active] else {
                panic!("No notebook is in front");
            };
            book.place_of(1).unwrap()
        });
        let position = point(place.center().x, place.bottom() - px(5.));
        handle
            .update(cx, |_, w, cx| {
                let event = MouseMoveEvent {
                    position,
                    ..Default::default()
                };
                w.dispatch_event(PlatformInput::MouseMove(event), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    hover(cx);
    draw(cx, "notebook-layout-between");
    set(
        cx,
        "notebook.experimental.insertToolbarAlignment",
        json!("left"),
    );
    hover(cx);
    draw(cx, "notebook-layout-between-left");

    // The menu of the gear.
    run(cx, "notebook.toggleLineNumbersFromEditorTitle");
    assert_eq!(get(cx, "notebook.lineNumbers"), "on");
    run(cx, "breadcrumbs.toggleFromEditorTitle");
    assert_eq!(get(cx, "breadcrumbs.enabled"), false);
    draw(cx, "notebook-layout-lines");
    run(cx, "breadcrumbs.toggleFromEditorTitle");
    run(cx, "notebook.toggleCellToolbarPositionFromEditorTitle");
    let places = get(cx, "notebook.cellToolbarLocation");
    assert_eq!(places["gpui.text-notebook"], "left");
    view.read_with(cx, |app, _| assert!(app.customize_menu().is_some()));

    // A page starts again, without what it had.
    let shows = |app: &Workbench| {
        let Tab::Notebook(book) = &app.tabs[app.active] else {
            return false;
        };
        book.parts_of(2, app)[0].starts_with("page text/html shown")
    };
    assert!(
        asks(
            view,
            cx,
            &draw,
            "!!document.querySelector('#text') && (window.kept = true)"
        )
        .await
    );
    assert!(asks(view, cx, &draw, "window.kept === true").await);
    run(cx, "workbench.notebook.layout.webview.reset");
    wait_for!(|app: &Workbench, _: &App| shows(app));
    assert!(
        asks(
            view,
            cx,
            &draw,
            "!!document.querySelector('#text') && window.kept === undefined"
        )
        .await
    );

    // All settings for the look in one list, and no gear above other files.
    run(cx, "workbench.notebook.layout.configure");
    draw(cx, "notebook-layout-settings");
    view.read_with(cx, |app, cx| {
        let Some(Tab::Settings(page)) = app.tabs.get(app.active) else {
            panic!("The settings are not in front");
        };
        assert_eq!(page.filter.read(cx).value(), "@tag:notebookLayout");
        assert!(app.customize_menu().is_none());
    });
    println!(
        "Verified layouts of notebooks: the walkthrough, three sets of settings, names in the toolbar, buttons between cells, the menu of the gear, and pages that start again."
    );
}
