//! Windows on top, their border and icon, the question about folders that no
//! file keeps together, and what a second start does.
use super::*;
use crate::workbench::{frame::on_top, shell_command};
use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, point};
use untitled::QUESTION;

/// Click several times. Negative positions count from the right edge.
fn click(cx: &mut AsyncApp, window: AnyWindowHandle, x: f32, times: usize) {
    window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let right = if x < 0. {
                w.viewport_size().width
            } else {
                Pixels::ZERO
            };
            let position = point(right + px(x), px(17.));
            let button = MouseButton::Left;
            let moved = gpui::MouseMoveEvent {
                position,
                ..Default::default()
            };
            w.dispatch_event(PlatformInput::MouseMove(moved), cx);
            for click_count in 1..=times {
                w.draw(cx).clear(cx);
                let down = MouseDownEvent {
                    button,
                    position,
                    click_count,
                    ..Default::default()
                };
                w.dispatch_event(PlatformInput::MouseDown(down), cx);
                let up = MouseUpEvent {
                    button,
                    position,
                    click_count,
                    ..Default::default()
                };
                w.dispatch_event(PlatformInput::MouseUp(up), cx);
            }
        })
        .unwrap();
}

/// The program has the icon, and the title bar shows it.
async fn has_an_icon(cx: &mut AsyncApp, window: AnyWindowHandle) {
    #[cfg(windows)]
    {
        use ::windows::Win32::UI::WindowsAndMessaging::{GCLP_HICON, GetClassLongPtrW};
        let handle = window
            .update(cx, |_, w, _| crate::webview::handle(w).unwrap())
            .unwrap();
        // SAFETY: This only reads a number of a window that is open.
        assert_ne!(unsafe { GetClassLongPtrW(handle, GCLP_HICON) }, 0);
    }
    // The picture is drawn in the background.
    let mut seen = false;
    for _ in 0..100 {
        let picture = window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.render_to_image().unwrap()
            })
            .unwrap();
        // The text cursor in it is yellow.
        seen = picture.enumerate_pixels().any(|(x, y, pixel)| {
            let [red, green, blue, _] = pixel.0;
            x < 80 && y < 80 && red > 0xe0 && (0xa0..0xe0).contains(&green) && blue < 0x90
        });
        if seen {
            picture.save("target/smoke/window-icon.png").unwrap();
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    assert!(seen, "the icon in the title bar");
}

fn above(cx: &mut AsyncApp, window: AnyWindowHandle) -> bool {
    window.update(cx, |_, w, _| on_top::now(w)).unwrap()
}

/// Whether the list has this window as one that stays on top.
fn listed(cx: &App, window: AnyWindowHandle) -> bool {
    let open = &cx.global::<Windows>().open;
    let open = open.iter().find(|open| open.handle == window).unwrap();
    open.saved.placement.as_ref().unwrap().on_top
}

/// The windows read the user's settings again.
pub(super) fn set(cx: &mut AsyncApp, settings: Value) {
    configure(cx, settings);
    for item in cx.update(|cx| items(cx)) {
        with(cx, &item, |app, _, cx| {
            app.settings = settings::Settings::load(&app.workspace.project, true).unwrap();
            app.apply_settings(cx);
            app.refresh_color_themes(None, cx);
        });
        draw(cx, &item, "");
    }
}

/// The window that shows this many folders.
async fn holding(cx: &mut AsyncApp, folders: usize) -> Item {
    let has = move |cx: &App, item: &Item| {
        let app = item.1.read(cx);
        app.workspace.project.folders.len() == folders && app.session.is_some()
    };
    settled(cx, "the folders", move |cx| {
        items(cx).iter().any(|item| has(cx, item))
    })
    .await;
    let list = cx.update(|cx| items(cx));
    let item = list
        .into_iter()
        .find(|item| cx.update(|cx| has(cx, item)))
        .unwrap();
    draw(cx, &item, "");
    item
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let folders = ["api", "web"].map(|name| base.join(name));
    for folder in &folders {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join("a.txt"), "one\n").unwrap();
    }
    cx.update(|cx| {
        start(
            plain(),
            crate::workbench::profiles::Ask::Usual,
            true,
            None,
            cx,
        )
    });
    let mut first = count(cx, 1, "the first window").await.remove(0);

    // The question about PATH says what happens. Cancel changes nothing.
    for (id, question) in [
        (
            shell_command::INSTALL,
            "Install the 'code-gpui' command in PATH?",
        ),
        (
            shell_command::UNINSTALL,
            "Uninstall the 'code-gpui' command from PATH?",
        ),
    ] {
        expect(cx, &[(question, "Cancel")]);
        command(cx, &first, id);
        settled(cx, "the question about PATH", asked).await;
    }
    let data = cx.update(|cx| recent::profile(cx).unwrap());
    assert!(!data.join("bin").exists());
    command(cx, &first, file_commands::REVEAL_DATA);
    first.1.read_with(cx, |app, _| {
        assert_eq!(app.explorer.shown, std::slice::from_ref(&data))
    });

    // The icon is part of the title bar. Two clicks do nothing at first.
    draw(cx, &first, "window-options-icon");
    if !cfg!(target_os = "macos") {
        has_an_icon(cx, first.0).await;
    }
    if cfg!(windows) {
        stays_on_top(cx, &first).await;
        first = editor_window_on_top(cx, first).await;
        has_a_border(cx, &first);
    }
    if !cfg!(target_os = "macos") {
        command(cx, &first, NEW);
        count(cx, 2, "a window to close").await;
        click(cx, first.0, 17., 2);
        count(cx, 2, "both windows").await;
        set(cx, json!({"window.doubleClickIconToClose": true}));
        click(cx, first.0, 17., 1);
        count(cx, 2, "both windows after one click").await;
        click(cx, first.0, 17., 2);
        count(cx, 1, "the window without its icon").await;
    }
    drop(first);
    set(cx, json!({"files.simpleDialog.enable": true}));
    keeps_folders(cx, &base, &folders).await;

    // A second start finds the process, brings its window to the front and
    // ends without one of its own.
    set(cx, json!({"window.openWithoutArgumentsInNewWindow": "off"}));
    let mut second = std::process::Command::new(std::env::current_exe().unwrap())
        .stdin(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut ended = None;
    for _ in 0..200 {
        ended = second.try_wait().unwrap();
        if ended.is_some() {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    if ended.is_none() {
        second.kill().unwrap();
    }
    assert!(ended.is_some_and(|status| status.success()));
    let last = count(cx, 1, "the same window").await.remove(0);

    // The next start remembers a window on top.
    if cfg!(windows) {
        command(cx, &last, on_top::ON);
        settled(cx, "the window on top", |cx| listed(cx, last.0)).await;
    }
    command(cx, &last, QUIT);
    drop(last);
    restart(cx, true, plain()).await;
    let last = count(cx, 1, "the restored window").await.remove(0);
    if cfg!(windows) {
        settled(cx, "the restored place", |cx| listed(cx, last.0)).await;
        assert!(above(cx, last.0));
    }
    command(cx, &last, QUIT);
    drop(last);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    expect(cx, &[]);
    println!(
        "Verified windows that stay on top, their border and icon, saving folders as a workspace before they go, a second start that shows an open window, and questions about PATH."
    );
}

async fn stays_on_top(cx: &mut AsyncApp, first: &Item) {
    assert!(!above(cx, first.0));
    command(cx, first, on_top::TOGGLE);
    settled(cx, "the window on top", |cx| listed(cx, first.0)).await;
    assert!(above(cx, first.0));
    draw(cx, first, "window-options-on-top");

    // A new window has the same size, but does not stay on top.
    set(cx, json!({"window.newWindowDimensions": "inherit"}));
    command(cx, first, NEW);
    let list = count(cx, 2, "a second window").await;
    let second = list.into_iter().find(|item| item.0 != first.0).unwrap();
    assert!(!above(cx, second.0) && !cx.update(|cx| listed(cx, second.0)));
    command(cx, &second, CLOSE);
    drop(second);
    count(cx, 1, "the first window again").await;

    // The pin beside the buttons for the layout ends it.
    click(cx, first.0, -260., 1);
    settled(cx, "the window below others", |cx| !listed(cx, first.0)).await;
    assert!(!above(cx, first.0));
}

/// The only editor window, once it is on top or not.
async fn editor_window(cx: &mut AsyncApp, on: bool) -> AnyWindowHandle {
    for _ in 0..400 {
        let list = cx.update(|cx| {
            let list = items(cx).into_iter().flat_map(|item| {
                let app = item.1.read(cx);
                app.auxiliary_windows()
            });
            list.filter_map(|peer| peer.window).collect::<Vec<_>>()
        });
        if let [window] = list[..]
            && above(cx, window) == on
        {
            return window;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    panic!("No editor window that is on top: {on}");
}

/// The pin in the title bar of an editor window: left of the button for the
/// compact mode and the three buttons of the window.
const PIN: f32 = -181.;

/// It has a pin of its own, and comes back on top.
async fn editor_window_on_top(cx: &mut AsyncApp, first: Item) -> Item {
    command(cx, &first, "new");
    write_text(cx, &first, "a draft");
    command(cx, &first, auxiliary::MOVE);
    let editor = editor_window(cx, false).await;
    click(cx, editor, PIN, 1);
    editor_window(cx, true).await;
    editor
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let image = w.render_to_image().unwrap();
            image
                .save("target/smoke/window-options-editor.png")
                .unwrap();
        })
        .unwrap();
    assert!(!above(cx, first.0));
    let old = first.1.downgrade();
    command(cx, &first, RELOAD);
    drop(first);
    settled(cx, "the reload", |_| old.upgrade().is_none()).await;
    let first = count(cx, 1, "the reloaded window").await.remove(0);
    let editor = editor_window(cx, true).await;
    click(cx, editor, PIN, 1);
    editor_window(cx, false).await;
    command(cx, &first, auxiliary::RESTORE);
    with(cx, &first, |app, w, cx| {
        let editor = app.tabs[0].editor().unwrap().clone();
        editor.update(cx, |editor, cx| editor.replace_all("", w, cx));
        app.changed(0, w, cx);
        app.remove(0, w, cx);
    });
    first
}

fn has_a_border(cx: &mut AsyncApp, first: &Item) {
    let border = |cx: &mut AsyncApp, settings: Value| {
        set(cx, settings);
        let active = with(cx, first, |_, w, _| w.is_window_active());
        let applied = first.1.read_with(cx, |app, _| app.frame.edge.applied);
        (active, applied)
    };
    assert_eq!(border(cx, json!({})).1, None);
    let orange = json!({"window.border": "#ff8800"});
    assert_eq!(border(cx, orange).1, Some(0x0088ff));
    assert_eq!(
        border(cx, json!({"window.border": "off"})).1,
        Some(u32::MAX - 1)
    );
    let colors = json!({"window.activeBorder": "#112233", "window.inactiveBorder": "#445566"});
    let (active, applied) = border(cx, json!({"workbench.colorCustomizations": colors}));
    assert_eq!(applied, Some(if active { 0x332211 } else { 0x665544 }));
    let system = json!({"window.border": "system", "workbench.colorCustomizations": colors});
    assert_eq!(border(cx, system).1, Some(u32::MAX));
}

async fn keeps_folders(cx: &mut AsyncApp, base: &Path, folders: &[PathBuf; 2]) {
    let open_both = async |cx: &mut AsyncApp| {
        let item = cx.update(|cx| items(cx)).pop().unwrap();
        let project = workspace::Project::open(folders.to_vec());
        with(cx, &item, |app, w, cx| {
            app.open_project(project, Place::Same, w, cx)
        });
        drop(item);
        holding(cx, 2).await
    };
    let both = open_both(cx).await;
    with(cx, &both, |app, w, cx| {
        assert_eq!(app.window_name(), "Untitled (Workspace)");
        app.open_file(&folders[0].join("a.txt"), None, w, cx);
    });
    write_text(cx, &both, "one and a half\n");

    // Cancel keeps the folders, in the question and in the dialog after it.
    expect(cx, &[(QUESTION, "Cancel")]);
    command(cx, &both, CLOSE_FOLDER);
    settled(cx, "the first question", asked).await;
    expect(cx, &[(QUESTION, "Save")]);
    command(cx, &both, CLOSE_FOLDER);
    let dialog = |cx: &App| matches!(both.1.read(cx).picker, Some(Picker::Path(_)));
    settled(cx, "the dialog", |cx| asked(cx) && dialog(cx)).await;
    draw(cx, &both, "window-options-save");
    with(cx, &both, |app, w, cx| app.dismiss(w, cx));
    let both = holding(cx, 2).await;

    // Save writes the file. The editors and their text go along.
    expect(cx, &[(QUESTION, "Save"), (KEEP, "Keep and Continue")]);
    command(cx, &both, CLOSE_FOLDER);
    let dialog = |cx: &App| matches!(both.1.read(cx).picker, Some(Picker::Path(_)));
    settled(cx, "the second dialog", dialog).await;
    let file = base.join("Shop.code-workspace");
    with(cx, &both, |app, w, cx| {
        let text = file.to_string_lossy().into_owned();
        app.query
            .update(cx, |query, cx| query.set_value(text, w, cx));
    });
    draw(cx, &both, "");
    both.0
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx);
        })
        .unwrap();
    drop(both);
    let empty = holding(cx, 0).await;
    assert!(cx.update(|cx| asked(cx)) && file.is_file());
    empty.1.read_with(cx, |_, cx| {
        let entries = &cx.global::<recent::List>().0;
        let here = |entry: &recent::Entry| matches!(entry.paths(), [path] if *path == file);
        assert!(entries.iter().any(here), "{entries:?}");
    });
    let saved = workspace::Project::open(vec![file.clone()]);
    with(cx, &empty, |app, w, cx| {
        app.open_project(saved, Place::Same, w, cx)
    });
    drop(empty);
    let shop = holding(cx, 2).await;
    settled(cx, "the text in the workspace", |cx| {
        texts(shop.1.read(cx)) == ["one and a half\n"]
    })
    .await;
    draw(cx, &shop, "window-options-workspace");

    // A workspace with a file needs no question.
    expect(cx, &[(KEEP, "Discard Changes")]);
    command(cx, &shop, CLOSE_FOLDER);
    drop(shop);
    holding(cx, 0).await;

    // One of several windows asks when it closes, by its button as well.
    let both = open_both(cx).await;
    settled(cx, "the file without the edit", |cx| {
        texts(both.1.read(cx)) == ["one\n"]
    })
    .await;
    command(cx, &both, NEW);
    count(cx, 2, "another window").await;
    expect(cx, &[(QUESTION, "Cancel")]);
    let closes = with(cx, &both, |app, w, cx| app.should_close(w, cx));
    assert!(!closes);
    settled(cx, "the question of the button", asked).await;
    count(cx, 2, "both windows").await;
    expect(cx, &[(QUESTION, "Don't Save")]);
    command(cx, &both, CLOSE);
    drop(both);
    count(cx, 1, "the empty window").await;

    // The last answer is a setting.
    let both = open_both(cx).await;
    expect(cx, &[(QUESTION, "Always Discard")]);
    command(cx, &both, CLOSE_FOLDER);
    drop(both);
    holding(cx, 0).await;
    let settings = cx.update(|cx| preferences(cx));
    assert_eq!(settings["window.confirmSaveUntitledWorkspace"], false);
    let both = open_both(cx).await;
    command(cx, &both, CLOSE_FOLDER);
    drop(both);
    holding(cx, 0).await;
}
