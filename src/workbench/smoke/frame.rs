//! The menu bar by pointer and by key, its other places, the zoom of the
//! whole window, its title and full screen.
use super::*;
use gpui::{AsyncApp, InputEvent, Modifiers, ModifiersChangedEvent, MouseButton, point, px};
use view::menu_bar::Mode;

fn configure(root: &Path, settings: Value) {
    fs::write(root.join(".vscode/settings.json"), settings.to_string()).unwrap();
}

pub(super) fn prepare(root: &Path) {
    fs::create_dir_all(root.join(".vscode")).unwrap();
    configure(root, json!({}));
    fs::write(root.join("a.txt"), "one\ntwo\n").unwrap();
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let set = |cx: &mut AsyncApp, settings: Value| {
        configure(root, settings);
        view.update(cx, |app, cx| {
            app.settings = settings::Settings::load(&app.workspace.project, true).unwrap();
            app.apply_settings(cx);
        });
    };
    // A folder can't decide about these.
    let own = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
    };
    let send = |cx: &mut AsyncApp, event: gpui::PlatformInput| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
    };
    let alt = |cx: &mut AsyncApp, down: bool| {
        let modifiers = Modifiers {
            alt: down,
            ..Default::default()
        };
        let event = ModifiersChangedEvent {
            modifiers,
            capslock: Default::default(),
        };
        send(cx, event.to_platform_input());
    };
    // Nobody presses it for less than this.
    let tap_alt = async |cx: &mut AsyncApp| {
        alt(cx, true);
        wait_until!(view, cx, |app: &Workbench, _: &App| !app
            .menu_bar
            .alt_is_short());
        alt(cx, false);
    };
    let click = |cx: &mut AsyncApp, x: f32, y: f32| {
        let position = point(px(x), px(y));
        send(
            cx,
            gpui::MouseMoveEvent {
                position,
                ..Default::default()
            }
            .to_platform_input(),
        );
        for down in [true, false] {
            let event = if down {
                gpui::MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input()
            } else {
                gpui::MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    click_count: 1,
                    ..Default::default()
                }
                .to_platform_input()
            };
            send(cx, event);
        }
    };
    macro_rules! trail {
        ($text:expr) => {
            wait_until!(view, cx, |app: &Workbench, _: &App| app.menu_bar.path()
                == $text)
        };
    }

    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&root.join("a.txt"), Some(Pos::default()), w, cx));
            app.keep_preview(app.active, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    // The bar belongs to systems without a menu bar of their own.
    if !cfg!(target_os = "macos") {
        draw(cx, "frame-closed");
        click(cx, 59., 17.);
        trail!("File");
        draw(cx, "frame-file");
        // The first Escape closes the menu, the second leaves the bar.
        key(cx, "escape");
        key(cx, "escape");
        trail!("");

        // Alt alone selects the bar. The arrows open and walk through it.
        tap_alt(cx).await;
        trail!("File");
        draw(cx, "frame-letters");
        key(cx, "right");
        trail!("Edit");
        key(cx, "down");
        trail!("Edit > Undo");
        key(cx, "up");
        key(cx, "right");
        trail!("Selection > Select All");
        key(cx, "escape");
        key(cx, "escape");
        trail!("");
        // Alt with a letter opens a menu, and a letter picks an item.
        key(cx, "alt-v");
        trail!("View > Command Palette…");
        key(cx, "a");
        trail!("View > Appearance > Full Screen");
        draw(cx, "frame-submenu");
        key(cx, "left");
        trail!("View > Appearance");
        key(cx, "escape");
        key(cx, "escape");
        trail!("");
        // A menu runs its command in the editor that had the focus.
        key(cx, "alt-s");
        trail!("Selection > Select All");
        key(cx, "enter");
        trail!("");
        wait_until!(view, cx, |app: &Workbench, cx: &App| app.tabs[app.active]
            .editor()
            .is_some_and(
                |state| document::selections(state.read(cx)).0 != (Pos::default(), Pos::default())
            ));

        set(cx, json!({"window.menuBarVisibility": "hidden"}));
        draw(cx, "");
        view.update(cx, |app, _| assert_ne!(app.menu_bar.mode, Mode::Hidden));
        own(cx, "window.menuBarVisibility", json!("compact"));
        draw(cx, "frame-compact");
        key(cx, "alt-g");
        view.update(cx, |app, _| {
            assert_eq!(app.menu_bar.mode, Mode::Compact);
            assert!(app.menu_bar.path().contains("Go > "));
        });
        draw(cx, "frame-compact-open");
        key(cx, "escape");
        key(cx, "escape");
        key(cx, "escape");
        trail!("");
        own(cx, "window.menuBarVisibility", json!("toggle"));
        draw(cx, "frame-toggle");
        tap_alt(cx).await;
        trail!("File");
        tap_alt(cx).await;
        trail!("");
        // A window that comes to the front gets an Alt key that nobody presses.
        alt(cx, true);
        alt(cx, false);
        draw(cx, "");
        trail!("");
        own(cx, "window.menuBarVisibility", json!("hidden"));
        tap_alt(cx).await;
        key(cx, "alt-f");
        trail!("");
        own(cx, "window.menuBarVisibility", json!("classic"));
    }

    // The title follows the editor and its template.
    let title = |cx: &mut AsyncApp| view.update(cx, |app, _| app.frame.title().to_owned());
    set(
        cx,
        json!({"window.title": "${dirty}${activeEditorShort}${separator}${none}${separator}${rootName}",
            "window.titleSeparator": " | ", "window.commandCenter": false}),
    );
    draw(cx, "frame-title");
    let name = view.update(cx, |app, _| app.workspace.project.name());
    assert_eq!(title(cx), format!("a.txt | {name}"));
    key(cx, "x");
    draw(cx, "frame-title-dirty");
    assert_eq!(title(cx), format!("● a.txt | {name}"));

    if cfg!(windows) {
        set(cx, json!({}));
        draw(cx, "frame-zoom-none");
        let measure = |cx: &mut AsyncApp| {
            view.downgrade()
                .update_in(cx, |app, w, _| {
                    let size = w.viewport_size();
                    let scale = w.scale_factor();
                    let pixels = f32::from(size.width) * scale;
                    (scale, pixels.round(), app.frame.zoom())
                })
                .unwrap()
        };
        let (scale, pixels, _) = measure(cx);
        let check = async |cx: &mut AsyncApp, id: &'static str, level: f64| {
            command(cx, id);
            let wanted = scale * 1.2_f32.powf(level as f32);
            for _ in 0..200 {
                draw(cx, "frame-zoom");
                let (scale, now, at) = measure(cx);
                // The window keeps its size on the screen.
                if (scale - wanted).abs() < 0.01 && (now - pixels).abs() <= 2. && at == level {
                    return;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(20))
                    .await;
            }
            panic!("{id}: {:?} instead of {wanted}, {pixels}", measure(cx));
        };
        check(cx, frame::ZOOM_IN, 1.).await;
        check(cx, frame::ZOOM_IN, 2.).await;
        draw(cx, "frame-zoomed");
        view.update(cx, |app, _| {
            assert_eq!(app.zoom_label().as_deref(), Some("144%"));
        });
        // Pointer positions follow the scale.
        click(cx, 59., 17.);
        trail!("File");
        draw(cx, "frame-zoomed-menu");
        key(cx, "escape");
        key(cx, "escape");
        trail!("");
        // A page in an editor keeps the size it has on the workbench's scale.
        wait_until!(view, cx, |app: &Workbench, _: &App| !app
            .extensions
            .is_empty());
        view.update(cx, |app, _| {
            app.send(json!({"type":"command", "id":"test.panelBeside", "args":[]}));
        });
        let mut page = 0.;
        for turn in 0.. {
            draw(cx, "");
            let expected = view
                .downgrade()
                .update_in(cx, |app, w, _| {
                    let width = |line: &String| {
                        let size = line.strip_prefix("Beside viewport ")?;
                        size.split_once('x')?.0.parse::<f32>().ok()
                    };
                    page = app.output.iter().rev().find_map(width).unwrap_or(0.);
                    (f32::from(w.viewport_size().width) - 300.) / 2.
                })
                .unwrap();
            if (page - expected).abs() < 4. {
                break;
            }
            assert!(turn < 300, "page {page} instead of {expected}");
            cx.background_executor()
                .timer(std::time::Duration::from_millis(20))
                .await;
        }
        check(cx, frame::ZOOM_RESET, 0.).await;
        check(cx, frame::ZOOM_OUT, -1.).await;
        draw(cx, "frame-small");
        check(cx, frame::ZOOM_RESET, 0.).await;
        // A setting applies to every window and removes its own level.
        set(cx, json!({"window.zoomLevel": 1}));
        view.update(cx, |app, _| {
            assert_eq!((app.frame.zoom(), app.zoom_label()), (1., None));
        });
        set(cx, json!({}));
        check(cx, frame::ZOOM_RESET, 0.).await;
    }

    own(cx, "window.customTitleBarVisibility", json!("windowed"));
    for full in [true, false] {
        if cfg!(target_os = "macos") {
            command(cx, frame::FULL_SCREEN);
        } else {
            key(cx, "f11");
        }
        for turn in 0.. {
            draw(cx, "");
            let now = view
                .downgrade()
                .update_in(cx, |_, w, _| w.is_fullscreen())
                .unwrap();
            if now == full {
                break;
            }
            assert!(turn < 200, "full screen: {now}");
            cx.background_executor()
                .timer(std::time::Duration::from_millis(20))
                .await;
        }
        draw(cx, if full { "frame-full" } else { "frame-window" });
    }
    println!(
        "Verified the menu bar by pointer and key, its compact, toggled and hidden forms, window titles, zoom and full screen."
    );
}
