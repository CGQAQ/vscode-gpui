//! Keeps a window above those of other programs. GPUI cannot do this, so it
//! works on Windows only.
use gpui::{App, Window};

pub(in crate::workbench) const TOGGLE: &str = "workbench.action.toggleWindowAlwaysOnTop";
pub(in crate::workbench) const ON: &str = "workbench.action.enableWindowAlwaysOnTop";
pub(in crate::workbench) const OFF: &str = "workbench.action.disableWindowAlwaysOnTop";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, TOGGLE | ON | OFF)
}

/// The buttons run the other two.
pub(in crate::workbench) fn hidden(id: &str) -> bool {
    matches!(id, ON | OFF) || (id == TOGGLE && !cfg!(windows))
}

fn wanted(id: &str, now: bool) -> bool {
    match id {
        TOGGLE => !now,
        _ => id == ON,
    }
}

/// Whether the window is above others.
pub(in crate::workbench) fn now(_w: &Window) -> bool {
    #[cfg(windows)]
    return native::now(_w);
    #[cfg(not(windows))]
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
        cfg!(windows),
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
    #[cfg(windows)]
    if let Some(change) = native::change(_w, _on) {
        let window = _w.window_handle();
        // Windows answers with messages to GPUI, which must not be updating.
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

#[test]
fn the_toggle_turns_around_and_the_buttons_say_what_they_do() {
    for now in [false, true] {
        assert_eq!(wanted(TOGGLE, now), !now);
        assert!(wanted(ON, now) && !wanted(OFF, now));
    }
    assert!(hidden(ON) && hidden(OFF) && hidden(TOGGLE) != cfg!(windows));
    assert!(handles(TOGGLE) && !handles("close"));
}
