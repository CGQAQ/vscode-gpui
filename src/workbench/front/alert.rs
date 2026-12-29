//! Notifications of the system. They tell somebody who uses another program that
//! something is done here, and what the sites in browser tabs have to say.
use crate::workbench::services;
use gpui::{App, Global, SystemNotification, Window};
use std::collections::HashMap;

/// The same as in `main.rs` and in the installer.
const PROGRAM: (&str, &str) = ("CodeGPUI.Editor", "Code GPUI");

type Click = Box<dyn FnOnce(&mut App)>;

/// What a click on each notification does, by its name.
#[derive(Default)]
struct Shown(HashMap<String, Click>);

impl Global for Shown {}

/// The window asks for attention, and a click on the notification brings it to
/// the front. Each window has one at most.
pub(in crate::workbench) fn alert(text: String, w: &Window, cx: &mut App) {
    // The checks run while somebody works with other programs.
    if services::smoke_test() {
        return;
    }
    flash(w);
    let window = w.window_handle();
    let tag = format!("window-{}", window.window_id().as_u64());
    let click = move |cx: &mut App| {
        let _ = window.update(cx, |_, w, cx| super::bring(w, cx));
    };
    notify(tag, (text, String::new()), click, cx);
}

/// Show a title and a text. The next notification with the same name takes the
/// place of this one.
pub(in crate::workbench) fn notify(
    tag: String,
    (title, body): (String, String),
    click: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) {
    let before = (cx.default_global::<Shown>().0).insert(tag.clone(), Box::new(click));
    drop(before);
    cx.set_app_identity(PROGRAM.0, PROGRAM.1);
    cx.on_system_notification_response(|answer, cx| {
        let shown = &mut cx.default_global::<Shown>().0;
        if let Some(click) = shown.remove(answer.tag.as_ref()) {
            click(cx);
        }
    });
    cx.show_system_notification(SystemNotification {
        tag: tag.into(),
        title: title.into(),
        body: body.into(),
        actions: vec![],
    });
}

/// Take a notification back.
pub(in crate::workbench) fn hide(tag: &str, cx: &mut App) {
    let click = cx.default_global::<Shown>().0.remove(tag);
    if click.is_some() {
        cx.dismiss_system_notification(tag).detach();
    }
}

#[cfg(windows)]
fn flash(w: &Window) {
    use ::windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{FLASHW_ALL, FLASHWINFO, FlashWindowEx},
    };
    let Some(id) = crate::webview::handle(w) else {
        return;
    };
    let info = FLASHWINFO {
        cbSize: size_of::<FLASHWINFO>() as u32,
        hwnd: HWND(id.0),
        dwFlags: FLASHW_ALL,
        uCount: 4,
        ..Default::default()
    };
    // SAFETY: Windows only reads this and knows whether the window is there.
    let _ = unsafe { FlashWindowEx(&info) };
}

/// The icon in the Dock jumps once.
#[cfg(target_os = "macos")]
fn flash(_: &Window) {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    const INFORMATIONAL: usize = 10;
    // SAFETY: Windows are only used on the main thread, as the application is.
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let _: isize = msg_send![&app, requestUserAttention: INFORMATIONAL];
    }
}

/// GPUI has nothing for this on other systems. The notification is still there.
#[cfg(not(any(windows, target_os = "macos")))]
fn flash(_: &Window) {}
