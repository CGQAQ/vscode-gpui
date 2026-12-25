//! Pages in other windows: pictures and their copies, media that begins again,
//! text fields, recorded keys, Quick Open there, and the next start.
use super::{
    editor_windows_probe::{picture, press, strike},
    *,
};
use crate::workbench::{
    auxiliary::Snapshot,
    groups::MAIN,
    media::{self, player::Player, zoom::View},
};
use gpui::{AnyWindowHandle, AsyncApp};
use image::{Rgba, RgbaImage};

pub(super) fn launch(root: &Path) -> Launch {
    let wide = RgbaImage::from_fn(400, 240, |x, y| {
        Rgba([
            (x / 2) as u8,
            y as u8,
            if (x / 20 + y / 20) % 2 == 0 { 60 } else { 200 },
            255,
        ])
    });
    wide.save(root.join("wide.png")).unwrap();
    fs::write(root.join("song.wav"), players_probe::silence(30)).unwrap();
    Launch::from_args([root.as_os_str().to_owned()]).unwrap()
}

/// Tell a window that it has the keyboard. The one that the user types in
/// keeps it.
#[cfg(windows)]
pub(super) fn pretend_active(w: &Window, active: bool) {
    use ::windows::Win32::{
        Foundation::{HWND, WPARAM},
        UI::WindowsAndMessaging::{SendMessageW, WM_ACTIVATE},
    };
    let window = crate::webview::handle(w).unwrap().0 as isize;
    // The window answers in its own thread, which must not wait here.
    std::thread::spawn(move || unsafe {
        let active = WPARAM(active.into());
        SendMessageW(HWND(window as *mut _), WM_ACTIVATE, Some(active), None);
    });
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let windows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.auxiliary_windows());
    let count = |count: usize| {
        move |app: &Workbench, _: &App| {
            let windows = app.auxiliary_windows();
            windows.len() == count && windows.iter().all(|found| found.window.is_some())
        }
    };
    let tabs = |found: &Snapshot| found.groups.iter().map(Vec::len).collect::<Vec<_>>();
    let dispatch = |cx: &mut AsyncApp, window: AnyWindowHandle, id: &'static str| {
        picture(cx, window, "");
        window
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    let shown = |cx: &mut AsyncApp| -> Option<View> {
        view.read_with(cx, |app, _| match app.tabs.get(app.active)? {
            Tab::Image(page) => Some(page.view()),
            _ => None,
        })
    };
    fn seen(app: &Workbench, cx: &App) -> bool {
        let viewer = app.active_viewer(cx);
        viewer.is_some_and(|viewer| viewer.read(cx).shown().is_some())
    }
    // The active page has the keyboard in this window.
    let typing = |cx: &mut AsyncApp, window: AnyWindowHandle| {
        picture(cx, window, "");
        let view = view.clone();
        window
            .update(cx, |_, w, cx| {
                match &view.read(cx).tabs[view.read(cx).active] {
                    Tab::Image(page) => page.focus(cx).contains_focused(w, cx),
                    Tab::Settings(page) => page.filter.focus_handle(cx).is_focused(w),
                    Tab::Shortcuts(page) => page.query.focus_handle(cx).is_focused(w),
                    _ => false,
                }
            })
            .unwrap()
    };

    // A picture goes to a window and is larger there. A copy looks the same.
    let open = |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
        let root = workspace::canonicalize(root).unwrap();
        assert!(app.open_file(&root.join("wide.png"), None, w, cx));
        app.command(&Cmd(auxiliary::MOVE), w, cx);
    };
    view.downgrade().update_here(cx, open).unwrap();
    wait_for!(count(1));
    let first = windows(cx).remove(0).window.unwrap();
    assert!(typing(cx, first));
    // Its file is read in the background.
    macro_rules! wait_picture {
        ($window:expr) => {
            for _ in 0..300 {
                picture(cx, $window, "");
                if view.read_with(cx, seen) {
                    break;
                }
                let pause = Duration::from_millis(20);
                cx.background_executor().timer(pause).await;
            }
            assert!(view.read_with(cx, seen));
        };
    }
    wait_picture!(first);
    let before = shown(cx).unwrap();
    dispatch(cx, first, media::ZOOM_IN);
    picture(cx, first, "page-windows-picture");
    let larger = shown(cx).unwrap();
    assert_ne!(before.scale, larger.scale);
    view.read_with(cx, |app, _| {
        assert_eq!(app.groups.selected(app.groups.chosen_in(MAIN)), None);
    });
    dispatch(cx, first, auxiliary::COPY);
    wait_for!(count(2));
    let second = windows(cx).remove(1).window.unwrap();
    assert!(typing(cx, second));
    wait_picture!(second);
    assert_eq!(shown(cx).unwrap().scale, larger.scale);
    dispatch(cx, second, media::ZOOM_IN);
    assert_ne!(shown(cx).unwrap().scale, larger.scale);
    strike(cx, second, "cmd-w");
    wait_for!(count(1));
    // Beside the tabs, since a click on a picture makes it larger.
    press(cx, first, 500., 17.);
    assert_eq!(shown(cx).unwrap().scale, larger.scale);

    // Quick Open is where the keys were pressed. The sound opens there too.
    strike(cx, first, "cmd-p");
    for part in ["s", "o", "n", "g"] {
        strike(cx, first, part);
    }
    wait_for!(|app: &Workbench, _: &App| {
        app.picker.is_some() && app.choices.iter().any(|row| row.title.contains("song.wav"))
    });
    picture(cx, first, "page-windows-quick");
    strike(cx, first, "enter");
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));
    assert_eq!(tabs(&windows(cx)[0]), [2]);
    let playing = |app: &Workbench, cx: &App| {
        let player: Option<&Entity<Player>> = app.tabs[app.active].player(cx);
        player.is_some_and(|player| player.read(cx).panel().is_some_and(|page| page.visible()))
    };
    let ready = "document.querySelector('audio').readyState";
    macro_rules! wait_page {
        ($window:expr) => {{
            let mut found = Value::Null;
            for _ in 0..300 {
                picture(cx, $window, "");
                found = players_probe::ask(view, cx, ready).await;
                if found.as_u64() >= Some(1) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
            }
            assert!(found.as_u64() >= Some(1), "{found}");
            assert!(view.read_with(cx, playing));
        }};
    }
    wait_page!(first);
    // It plays on in the next window. Without a sound, so that it may start.
    let play = "(() => { const song = document.querySelector('audio');
        song.muted = true; song.currentTime = 12; song.play(); return true; })()";
    let plays = "(() => { const song = document.querySelector('audio');
        return !song.paused && song.currentTime > 12; })()";
    assert_eq!(players_probe::ask(view, cx, play).await, true);
    dispatch(cx, first, auxiliary::MOVE);
    wait_for!(count(2));
    let third = windows(cx).remove(1).window.unwrap();
    assert_eq!(tabs(&windows(cx)[0]), [1]);
    wait_page!(third);
    let mut found = Value::Null;
    for _ in 0..100 {
        found = players_probe::ask(view, cx, plays).await;
        if found == true {
            break;
        }
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
    }
    assert_eq!(found, true, "The song doesn't play on");
    view.read_with(cx, |app, cx| {
        let player = app.tabs[app.active].player(cx).unwrap();
        assert_eq!(player.read(cx).window(), Some(third.window_id()));
    });

    // The settings open where the keyboard is, and take text there.
    press(cx, first, 500., 17.);
    strike(cx, first, "cmd-,");
    assert_eq!(tabs(&windows(cx)[0]), [2]);
    assert!(typing(cx, first));
    for part in ["t", "a", "b", "s", "i", "z", "e"] {
        strike(cx, first, part);
    }
    fn settings(app: &Workbench) -> &settings::Page {
        match &app.tabs[app.active] {
            Tab::Settings(page) => page,
            _ => panic!("the settings are not in front"),
        }
    }
    wait_for!(|app: &Workbench, cx: &App| {
        let page = settings(app);
        page.filter.read(cx).value() == "tabsize"
            && page.rows.iter().any(|row| row.key == "editor.tabSize")
            && page.rows.len() < 40
    });
    picture(cx, first, "page-windows-settings");

    // The box over the editors opens in the main window, and its page goes
    // from there to a window.
    let boxes = |cx: &mut AsyncApp, value: &str| {
        view.update(cx, |app, cx| {
            app.write_preference(false, "workbench.editor.useModal", json!(value), cx)
                .unwrap();
            app.apply_settings(cx);
        });
    };
    boxes(cx, "some");
    dispatch(cx, first, crate::workbench::profiles::MANAGE);
    wait_for!(|app: &Workbench, _: &App| {
        app.groups.above_focused() && matches!(app.tabs[app.active], Tab::Profiles(_))
    });
    assert_eq!(windows(cx).len(), 2);
    draw(cx, "page-windows-box");
    let run = |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
        app.command(&Cmd(crate::workbench::modal::TO_WINDOW), w, cx);
    };
    view.downgrade().update_here(cx, run).unwrap();
    wait_for!(count(3));
    let own = windows(cx).remove(2);
    assert_eq!((tabs(&own), own.window.is_some()), (vec![1], true));
    view.read_with(cx, |app, _| assert!(app.groups.above().is_none()));
    let own = own.window.unwrap();
    picture(cx, own, "page-windows-profiles");
    strike(cx, own, "cmd-w");
    wait_for!(count(2));
    boxes(cx, "off");
    press(cx, first, 500., 17.);

    // Keys that are recorded for a shortcut end with the focus.
    strike(cx, first, "cmd-k");
    strike(cx, first, "cmd-s");
    assert!(typing(cx, first));
    for part in ["w", "r", "a", "p"] {
        strike(cx, first, part);
    }
    fn shortcuts(app: &Workbench) -> &menus::shortcuts::Page {
        match &app.tabs[app.active] {
            Tab::Shortcuts(page) => page,
            _ => panic!("the shortcuts are not in front"),
        }
    }
    view.read_with(cx, |app, cx| {
        assert_eq!(shortcuts(app).query.read(cx).value(), "wrap");
        assert!(shortcuts(app).shown().contains(&"wrap"));
    });
    strike(cx, first, "down");
    strike(cx, first, "enter");
    strike(cx, first, "cmd-k");
    let records = |app: &Workbench| shortcuts(app).records();
    assert!(view.read_with(cx, |app, _| records(app)));
    picture(cx, first, "page-windows-shortcuts");
    // Nobody hears about the focus of a window behind others.
    #[cfg(windows)]
    {
        first.update(cx, |_, w, _| pretend_active(w, true)).unwrap();
        wait_for!(|app: &Workbench, _: &App| app.auxiliary.active());
        assert!(view.read_with(cx, |app, _| records(app)));
        picture(cx, first, "");
        first.update(cx, |_, w, cx| w.blur(cx)).unwrap();
        picture(cx, first, "");
        wait_for!(|app: &Workbench, _: &App| !records(app));
        let list = view.read_with(cx, |app, _| shortcuts(app).focus.clone());
        first.update(cx, |_, w, cx| w.focus(&list, cx)).unwrap();
        picture(cx, first, "");
        strike(cx, first, "enter");
        assert!(view.read_with(cx, |app, _| records(app)));
        first
            .update(cx, |_, w, _| pretend_active(w, false))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| !app.auxiliary.active());
        assert!(!view.read_with(cx, |app, _| records(app)));

        // A view of the main window keeps the keyboard when that window comes
        // to the front, and files open there.
        let main = bound::main_window(view.entity_id()).unwrap();
        let explores = |cx: &mut AsyncApp| {
            let has = |_, w: &mut Window, cx: &mut App| {
                view.read(cx).parts.primary.contains_focused(w, cx)
            };
            main.update(cx, has).unwrap()
        };
        view.downgrade()
            .update_here(cx, |app, w, cx| {
                app.sidebar_visible = true;
                w.focus(&app.parts.primary, cx);
                cx.notify();
            })
            .unwrap();
        draw(cx, "");
        assert!(explores(cx));
        let front = |app: &Workbench| app.groups.front_window();
        let there = view.read_with(cx, |app, _| front(app));
        assert_ne!(there, MAIN);
        main.update(cx, |_, w, _| pretend_active(w, true)).unwrap();
        wait_for!(|app: &Workbench, _: &App| front(app) == MAIN);
        assert!(explores(cx));
        main.update(cx, |_, w, _| pretend_active(w, false)).unwrap();
        first.update(cx, |_, w, _| pretend_active(w, true)).unwrap();
        wait_for!(|app: &Workbench, _: &App| front(app) == there);
        first
            .update(cx, |_, w, _| pretend_active(w, false))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| !app.auxiliary.active());
    }

    // A group that has a window for itself stays there, one of two goes on.
    dispatch(cx, first, auxiliary::MOVE_GROUP);
    assert_eq!(windows(cx).iter().map(tabs).collect::<Vec<_>>(), [[3], [1]]);
    dispatch(cx, first, "workbench.action.moveEditorToRightGroup");
    assert_eq!(tabs(&windows(cx)[0]), [2, 1]);
    dispatch(cx, first, auxiliary::MOVE_GROUP);
    wait_for!(count(3));
    let all: Vec<_> = windows(cx).iter().map(tabs).collect();
    assert_eq!(all, [[2], [1], [1]]);

    // Pictures and media are there again at the next start.
    let saved = view
        .downgrade()
        .update_here(cx, |app, _, cx| {
            app.finish_session(false).unwrap();
            app.session.take();
            app.auxiliary.release(cx);
            app.workspace.project.clone()
        })
        .unwrap();
    let launch = Launch {
        project: saved,
        files: vec![],
        extensions: vec![],
        disable_extensions: true,
    };
    let options = gpui::WindowOptions {
        show: cfg!(windows),
        focus: false,
        ..Default::default()
    };
    let (last, again) = cx
        .update(|cx| {
            gpui_kit::open_window(options, cx, move |w, cx| {
                cx.new(|cx| Workbench::new(launch, w, cx))
            })
        })
        .await
        .unwrap();
    let view = &again;
    wait_until!(view, cx, count(2));
    let back = view.read_with(cx, |app, _| app.auxiliary_windows());
    let mut names: Vec<_> = back
        .iter()
        .flat_map(|found| found.groups.concat())
        .collect();
    names.sort();
    assert_eq!(names, ["song.wav", "wide.png"]);
    view.read_with(cx, |app, _| {
        let mut views = app.tabs.iter().filter_map(|tab| match tab {
            Tab::Image(page) if page.path.ends_with("wide.png") => Some(page.view()),
            _ => None,
        });
        assert_eq!(views.next().unwrap().scale, larger.scale);
    });
    view.update(cx, |app, cx| {
        app.finish_session(true).unwrap();
        app.session.take();
        app.auxiliary.release(cx);
    });
    last.update(cx, |_, w, _| w.remove_window()).unwrap();

    println!(
        "Verified pictures, sound, settings and shortcuts in windows of their own, copies, Quick Open and recorded keys there, and their return at the next start."
    );
}
