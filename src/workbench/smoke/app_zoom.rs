//! The zoom that the app puts between GPUI and the system, as macOS and Linux
//! need it. Windows has it in this workflow alone, which can send a window the
//! messages of a mouse there.
use super::*;
use crate::system::zoomed;
use gpui::AsyncApp;
#[cfg(windows)]
use gpui_kit::component::RopeExt;

pub(super) fn prepare(root: &Path) {
    let text: String = (1..200).map(|line| format!("line {line}\n")).collect();
    fs::write(root.join("a.txt"), text).unwrap();
}

#[derive(Clone, Debug, PartialEq)]
struct Look {
    /// The size of the contents, in pixels of the display.
    pixels: [f32; 2],
    level: f64,
    zoom: f32,
    /// What the window would be saved with.
    frame: [f32; 4],
}

fn look(view: &Entity<Workbench>, cx: &mut AsyncApp) -> Look {
    let look = view.downgrade().update_in(cx, |app, w, cx| {
        let (size, scale) = (w.viewport_size(), w.scale_factor());
        Look {
            pixels: [size.width, size.height].map(|side| (f32::from(side) * scale).round()),
            level: app.frame.zoom(),
            zoom: zoomed::of(w),
            frame: placement::Placement::capture(w, cx).frame.map(f32::round),
        }
    });
    look.unwrap()
}

#[cfg(windows)]
fn editor(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
}

/// Send what Windows sends for a click, at a place that counts in pixels.
#[cfg(windows)]
fn click(view: &Entity<Workbench>, cx: &mut AsyncApp, at: [f32; 2]) {
    use ::windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{SendMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE},
    };
    let window = view.downgrade().update_in(cx, |_, w, _| {
        let place = at.map(|side| (side * w.scale_factor()).round() as isize);
        (crate::webview::handle(w).unwrap(), place)
    });
    let (window, [x, y]) = window.unwrap();
    for (message, held) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
        // SAFETY: The window is alive, and GPUI isn't updating now.
        unsafe {
            SendMessageW(
                window,
                message,
                Some(WPARAM(held)),
                Some(LPARAM(x | y << 16)),
            );
        }
    }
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
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&root.join("a.txt"), Some(Pos::default()), w, cx));
            app.keep_preview(app.active, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    draw(cx, "app-zoom-none");
    let usual = look(view, cx);
    assert_eq!((usual.level, usual.zoom), (0., 1.));
    // The window stays as it is on the screen, also in what is saved.
    let check = async |cx: &mut AsyncApp, id: &'static str, level: f64| {
        command(cx, id);
        let zoom = 1.2_f32.powf(level as f32);
        for turn in 0.. {
            draw(cx, "");
            let now = look(view, cx);
            let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 2.);
            if now.level == level
                && (now.zoom - zoom).abs() < 0.01
                && near(&now.pixels, &usual.pixels)
                && near(&now.frame, &usual.frame)
            {
                return;
            }
            assert!(turn < 200, "{id}: {now:?} instead of {usual:?}");
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
    };
    check(cx, frame::ZOOM_IN, 1.).await;
    check(cx, frame::ZOOM_IN, 2.).await;
    draw(cx, "app-zoom-in");
    view.update(cx, |app, _| {
        assert_eq!(app.zoom_label().as_deref(), Some("144%"));
    });

    #[cfg(not(windows))]
    let _ = key;
    #[cfg(windows)]
    {
        click(view, cx, [59., 17.]);
        wait_until!(view, cx, |app: &Workbench, _: &App| app.menu_bar.path()
            == "File");
        draw(cx, "app-zoom-menu");
        key(cx, "escape");
        key(cx, "escape");
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .menu_bar
            .path()
            .is_empty());
        // The cursor goes to the line that is under the pointer.
        let line = 9;
        let place = view.downgrade().update_in(cx, |app, _, cx| {
            let editor = editor(app).read(cx);
            let start = editor.text().line_start_offset(line);
            let bounds = editor.range_to_bounds(&(start..start + 1)).unwrap();
            [bounds.center().x.into(), bounds.center().y.into()]
        });
        click(view, cx, place.unwrap());
        view.update(cx, |app, cx| {
            let editor = editor(app).read(cx);
            assert_eq!(editor.cursor_position().line as usize, line);
        });
    }

    // A page of an extension is as large as the editor around it.
    wait_until!(view, cx, |app: &Workbench, _: &App| !app
        .extensions
        .is_empty());
    view.update(cx, |app, _| {
        app.send(json!({"type":"command", "id":"test.panelBeside", "args":[]}));
    });
    for turn in 0.. {
        draw(cx, "");
        let [page, expected] = view
            .downgrade()
            .update_in(cx, |app, w, _| {
                let width = |line: &String| {
                    let size = line.strip_prefix("Beside viewport ")?;
                    size.split_once('x')?.0.parse::<f32>().ok()
                };
                let page = app.output.iter().rev().find_map(width).unwrap_or(0.);
                [page, (f32::from(w.viewport_size().width) - 300.) / 2.]
            })
            .unwrap();
        // Linux has no pages.
        if (page - expected).abs() < 4. || cfg!(target_os = "linux") {
            break;
        }
        assert!(turn < 300, "page {page} instead of {expected}");
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }

    // An editor window has the zoom of the window that it came from.
    command(cx, "workbench.action.moveEditorToNewWindow");
    let zoom_there = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| {
            let there = app.auxiliary_windows().first()?.window?;
            there.update(cx, |_, w, _| zoomed::of(w)).ok()
        })
    };
    for turn in 0.. {
        draw(cx, "");
        let there = zoom_there(cx);
        if there.is_some_and(|zoom| (zoom - 1.44).abs() < 0.01) {
            break;
        }
        assert!(turn < 300, "the other window has {there:?}");
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }

    check(cx, frame::ZOOM_RESET, 0.).await;
    check(cx, frame::ZOOM_OUT, -1.).await;
    check(cx, frame::ZOOM_OUT, -2.).await;
    draw(cx, "app-zoom-out");
    check(cx, frame::ZOOM_RESET, 0.).await;
    println!(
        "Verified the zoom of the app: sizes, clicks, pages, a second window and what is saved."
    );
}
