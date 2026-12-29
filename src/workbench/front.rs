//! Brings a window to the front.
mod alert;
use crate::workbench::services;
pub(in crate::workbench) use alert::{alert, hide, notify};
use gpui::{App, Window};

/// GPUI presses Alt for this, because Windows then lets every program do it.
/// But the key moves the keyboard to the menu bar, or reaches the program that
/// was in front. So this asks Windows first.
#[cfg(windows)]
pub(in crate::workbench) fn bring(w: &Window, cx: &mut App) {
    use ::windows::Win32::{
        Foundation::HWND,
        UI::{
            Input::KeyboardAndMouse::{SetActiveWindow, SetFocus},
            WindowsAndMessaging::{
                IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
            },
        },
    };
    let window = w.window_handle();
    let Some(id) = crate::webview::handle(w).map(|id| id.0 as isize) else {
        return usual(w);
    };
    // The window hears of these calls at once, so nobody may be using it now.
    cx.spawn(async move |cx| {
        let id = HWND(id as *mut _);
        // SAFETY: Windows knows whether the window is still there.
        let there = unsafe {
            if services::smoke_test() {
                // The checks stay behind all others.
                let _ = SetActiveWindow(id);
                let _ = SetFocus(Some(id));
                return;
            }
            if IsIconic(id).as_bool() {
                let _ = ShowWindow(id, SW_RESTORE);
            }
            IsWindowVisible(id).as_bool() && SetForegroundWindow(id).as_bool()
        };
        if !there {
            let _ = window.update(cx, |_, w, _| usual(w));
        }
    })
    .detach();
}

#[cfg(not(windows))]
pub(in crate::workbench) fn bring(w: &Window, _: &mut App) {
    usual(w);
}

/// The same while the user works in another app, because another start asked for
/// it or a program stopped. On macOS a window alone only comes in front of the
/// others of its app.
pub(in crate::workbench) fn bring_app(w: &Window, cx: &mut App) {
    // The checks stay behind all others.
    if cfg!(target_os = "macos") && !services::smoke_test() {
        cx.activate(true);
    }
    bring(w, cx);
}

#[expect(clippy::disallowed_methods, reason = "This is the place for it")]
fn usual(w: &Window) {
    w.activate_window();
}
