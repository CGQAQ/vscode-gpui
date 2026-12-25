//! Which keys are down while files of another program are over a window. That
//! program has the keyboard then, so the window hears nothing about them.
use crate::workbench::services::smoke_test;
use gpui::{Modifiers, Window};

pub(super) fn held_keys(w: &Window) -> Modifiers {
    match smoke_test() {
        true => w.modifiers(),
        false => now(w),
    }
}

#[cfg(windows)]
fn now(_: &Window) -> Modifiers {
    use ::windows::Win32::UI::Input::KeyboardAndMouse::*;
    // SAFETY: Reads the state of the keys.
    let down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) } < 0;
    Modifiers {
        control: down(VK_CONTROL),
        alt: down(VK_MENU),
        shift: down(VK_SHIFT),
        ..Default::default()
    }
}

#[cfg(target_os = "macos")]
fn now(_: &Window) -> Modifiers {
    use objc2::{class, msg_send};
    // SAFETY: Reads the state of the keys.
    let flags: usize = unsafe { msg_send![class!(NSEvent), modifierFlags] };
    let down = |bit: usize| flags & (1 << bit) != 0;
    Modifiers {
        shift: down(17),
        control: down(18),
        alt: down(19),
        platform: down(20),
        ..Default::default()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn now(w: &Window) -> Modifiers {
    w.modifiers()
}
