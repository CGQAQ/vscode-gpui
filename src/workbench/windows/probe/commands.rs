//! Small commands: a workspace from the button over its file, pages of
//! settings, views, colors, and where the keyboard goes.
use super::*;
use crate::workbench::{settings::filtered, source_control::repositories, syntax, window_focus};
use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};

/// Click into the button in the lower right corner of the editor.
fn click_button(cx: &mut AsyncApp, item: &Item) {
    draw(cx, item, "");
    item.0
        .update(cx, |_, w, cx| {
            let size = w.viewport_size();
            let position = point(size.width - px(75.), size.height - px(54.));
            let button = MouseButton::Left;
            let moved = gpui::MouseMoveEvent {
                position,
                ..Default::default()
            };
            w.dispatch_event(PlatformInput::MouseMove(moved), cx);
            w.draw(cx).clear(cx);
            let down = MouseDownEvent {
                button,
                position,
                click_count: 1,
                ..Default::default()
            };
            w.dispatch_event(PlatformInput::MouseDown(down), cx);
            let up = MouseUpEvent {
                button,
                position,
                click_count: 1,
                ..Default::default()
            };
            w.dispatch_event(PlatformInput::MouseUp(up), cx);
        })
        .unwrap();
}

fn said(cx: &mut AsyncApp, item: &Item) -> String {
    (item.1).read_with(cx, |app, _| {
        app.toast
            .as_ref()
            .map_or(String::new(), |(_, text)| text.to_string())
    })
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    for name in ["api", "web"] {
        fs::create_dir_all(base.join(name)).unwrap();
    }
    crate::workbench::source_control::git_fixture::run(
        &base.join("api"),
        &["init", "--template=", "-b", "main"],
    );
    fs::write(base.join("api/main.rs"), "fn main() {}\n").unwrap();
    let file = base.join("Demo.code-workspace");
    fs::write(
        &file,
        "{\"folders\": [{\"path\": \"api\"}, {\"path\": \"web\"}]}\n",
    )
    .unwrap();
    cx.update(|cx| start(plain(), Default::default(), true, None, cx));
    let first = count(cx, 1, "the first window").await.remove(0);

    // The button opens the workspace here. A second time there is nothing to do.
    let show = |cx: &mut AsyncApp, item: &Item, path: &Path| {
        with(cx, item, |app, w, cx| {
            assert!(app.open_file(path, None, w, cx))
        });
    };
    show(cx, &first, &file);
    draw(cx, &first, "commands-workspace-file");
    click_button(cx, &first);
    let folders = |cx: &App| {
        let list = items(cx);
        let last = list.last().map(|item| item.1.read(cx));
        last.map_or(0, |app| match app.session {
            Some(_) => app.workspace.project.folders.len(),
            None => 0,
        })
    };
    settled(cx, "the workspace", move |cx| folders(cx) == 2).await;
    drop(first);
    let first = count(cx, 1, "the workspace window").await.remove(0);
    show(cx, &first, &file);
    click_button(cx, &first);
    assert_eq!(said(cx, &first), "This workspace is already open.");
    show(cx, &first, &base.join("api/main.rs"));
    command(cx, &first, crate::workbench::projects::from_editor::OPEN);
    assert_eq!(said(cx, &first), "This is no workspace file.");

    // The keyboard leaves the text, and the window still knows its keys.
    with(cx, &first, |app, w, cx| app.focus_editor(w, cx));
    command(cx, &first, window_focus::BLUR);
    with(cx, &first, |app, w, cx| {
        let editor = app.tabs[app.active].editor().unwrap().clone();
        assert!(!editor.focus_handle(cx).is_focused(w) && app.focus.is_focused(w));
    });

    // Colors start anew and end the same.
    let picture = |cx: &mut AsyncApp| {
        draw(cx, &first, "");
        let image = (first.0).update(cx, |_, w, _| w.render_to_image().unwrap());
        // Only the text: marks of Git and notices come and go meanwhile.
        let (image, all) = (
            image.as_ref().unwrap(),
            image.as_ref().unwrap().dimensions(),
        );
        let (x, y) = (all.0 * 3 / 10, all.1 / 10);
        image::imageops::crop_imm(image, x, y, all.0 / 2, all.1 / 2)
            .to_image()
            .into_raw()
    };
    let quiet = async |cx: &mut AsyncApp| {
        let mut last = picture(cx);
        for _ in 0..40 {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let next = picture(cx);
            if next == last {
                break;
            }
            last = next;
        }
        last
    };
    let before = quiet(cx).await;
    command(cx, &first, syntax::AGAIN);
    assert!(quiet(cx).await == before, "the colors changed");

    // One repository has no list until somebody asks for it.
    settled(cx, "the repository", |cx| {
        let app = items(cx).last().unwrap().1.clone();
        app.read(cx).all_repositories().len() == 1
    })
    .await;
    with(cx, &first, |app, _, _| {
        assert!(app.listed_repositories().is_empty());
    });
    command(cx, &first, repositories::FOCUS);
    draw(cx, &first, "commands-repositories");
    with(cx, &first, |app, w, _| {
        assert_eq!(app.listed_repositories().len(), 1);
        assert!(app.repositories.focus.is_focused(w));
    });

    // Three commands open the settings with a search.
    for (id, picture) in [
        (filtered::EDITORS, "commands-editors"),
        (filtered::TABS, "commands-tabs"),
        (filtered::TRUST, "commands-trust"),
    ] {
        command(cx, &first, id);
        draw(cx, &first, picture);
        with(cx, &first, |app, _, _| {
            let Some(Tab::Settings(page)) = app.tabs.get(app.active) else {
                panic!("{id} shows no settings");
            };
            let keys: Vec<_> = page.rows.iter().map(|row| row.key.as_str()).collect();
            let start = match id {
                filtered::TRUST => "security.workspace.trust.",
                _ => "workbench.editor",
            };
            assert!(keys.iter().any(|key| key.starts_with(start)), "{keys:?}");
            let only = keys.iter().all(|key| key.starts_with(start));
            assert!(id != filtered::TRUST || only, "{keys:?}");
        });
    }

    // The question before a window closes comes and goes.
    let asks = |cx: &mut AsyncApp| {
        command(cx, &first, TOGGLE_QUESTION);
        cx.update(|cx| preferences(cx)[QUESTION].as_str().unwrap().to_owned())
    };
    assert_eq!(asks(cx), "keyboardOnly");
    assert_eq!(asks(cx), "never");

    // An editor window knows the way to the main window.
    show(cx, &first, &base.join("api/main.rs"));
    command(cx, &first, detached::MOVE);
    let window = |cx: &App| {
        let app = items(cx).pop()?.1;
        let app = app.read(cx);
        app.detached
            .list(app)
            .into_iter()
            .next()
            .map(|peer| peer.window)
    };
    settled(cx, "the editor window", |cx| window(cx).is_some()).await;
    let editor = cx.update(|cx| window(cx)).unwrap();
    let active = |cx: &mut AsyncApp, window: AnyWindowHandle| {
        window.update(cx, |_, w, _| w.is_window_active()).unwrap()
    };
    let mut had_keyboard = false;
    for id in [window_focus::BLUR, window_focus::FOCUS, window_focus::MAIN] {
        had_keyboard = active(cx, editor);
        editor
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_action(Box::new(Cmd(id)), cx);
            })
            .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
    }
    // Another program can have the keyboard while this runs.
    assert!(!had_keyboard || active(cx, first.0));
    command(cx, &first, detached::RESTORE);
    println!(
        "Verified a workspace that opens from its file, pages of settings, the list of one repository, colors that start anew, and commands for the keyboard and windows."
    );
}
