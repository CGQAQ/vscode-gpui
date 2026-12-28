//! Keeps a window above those of other programs. GPUI cannot do this for a
//! window that is open, so the app asks Windows and macOS itself.
use gpui::{App, Window};

pub(in crate::workbench) const TOGGLE: &str = "workbench.action.toggleWindowAlwaysOnTop";
pub(in crate::workbench) const ON: &str = "workbench.action.enableWindowAlwaysOnTop";
pub(in crate::workbench) const OFF: &str = "workbench.action.disableWindowAlwaysOnTop";

/// Where windows can stay on top.
pub(in crate::workbench) const HERE: bool = cfg!(any(target_os = "macos", windows));

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, TOGGLE | ON | OFF)
}

/// The buttons run the other two.
pub(in crate::workbench) fn hidden(id: &str) -> bool {
    matches!(id, ON | OFF) || (id == TOGGLE && !HERE)
}

fn wanted(id: &str, now: bool) -> bool {
    match id {
        TOGGLE => !now,
        _ => id == ON,
    }
}

/// Whether the window is above others.
pub(in crate::workbench) fn now(_w: &Window) -> bool {
    #[cfg(any(target_os = "macos", windows))]
    return native::now(_w);
    #[cfg(not(any(target_os = "macos", windows)))]
    false
}

/// Returns why it does not work here. `done` runs after the change.
pub(in crate::workbench) fn command(
    id: &str,
    w: &Window,
    cx: &mut App,
    done: impl FnOnce(&mut Window, &mut App) + 'static,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        HERE,
        "This system does not let the app keep its window on top."
    );
    set(wanted(id, now(w)), w, cx, done);
    Ok(())
}

pub(in crate::workbench) fn set(
    _on: bool,
    _w: &Window,
    _cx: &mut App,
    _done: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    #[cfg(any(target_os = "macos", windows))]
    if let Some(change) = native::change(_w, _on) {
        let window = _w.window_handle();
        // The system tells GPUI about it, which must not be updating then.
        _cx.spawn(async move |cx| {
            change();
            let _ = window.update(cx, |_, w, cx| _done(w, cx));
        })
        .detach();
    }
}

#[cfg(windows)]
mod native {
    use ::windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WS_EX_TOPMOST,
    };
    use gpui::Window;

    pub fn now(w: &Window) -> bool {
        // SAFETY: reads a number of this live window.
        crate::webview::handle(w).is_some_and(|window| unsafe {
            GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize != 0
        })
    }

    pub fn change(w: &Window, on: bool) -> Option<impl FnOnce() + 'static> {
        let window = crate::webview::handle(w)?;
        Some(move || {
            // Now and then Windows leaves a window that has just opened where
            // it is, but not if it is above the usual ones already.
            let steps = match on {
                true => [HWND_TOP, HWND_TOPMOST].as_slice(),
                false => &[HWND_NOTOPMOST],
            };
            let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            for step in steps {
                // SAFETY: this runs on the window's thread. A closed window
                // gives an error.
                let _ = unsafe { SetWindowPos(window, Some(*step), 0, 0, 0, 0, keep) };
            }
        })
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::super::cocoa::window;
    use gpui::Window;
    use objc2_app_kit::{NSFloatingWindowLevel, NSNormalWindowLevel, NSWindowCollectionBehavior};

    pub fn now(w: &Window) -> bool {
        window(w).is_some_and(|window| window.level() > NSNormalWindowLevel)
    }

    pub fn change(w: &Window, on: bool) -> Option<impl FnOnce() + 'static> {
        let window = window(w)?;
        Some(move || {
            window.setLevel(match on {
                true => NSFloatingWindowLevel,
                false => NSNormalWindowLevel,
            });
            // macOS takes a window above others for a palette: Mission Control
            // and Cmd+` leave it out, and it can't fill the screen. These are
            // the usual ways of a window with a document.
            let usual = NSWindowCollectionBehavior::Managed
                | NSWindowCollectionBehavior::ParticipatesInCycle
                | NSWindowCollectionBehavior::FullScreenPrimary;
            window.setCollectionBehavior(window.collectionBehavior() | usual);
        })
    }
}

#[test]
fn the_toggle_turns_around_and_the_buttons_say_what_they_do() {
    for now in [false, true] {
        assert_eq!(wanted(TOGGLE, now), !now);
        assert!(wanted(ON, now) && !wanted(OFF, now));
    }
    assert!(hidden(ON) && hidden(OFF) && hidden(TOGGLE) != HERE);
    assert!(handles(TOGGLE) && !handles("close"));
}
