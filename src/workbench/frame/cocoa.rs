//! What the app asks AppKit itself about a window.
use gpui::Window;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSApplication, NSEventType, NSView, NSWindow};
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub fn window(w: &Window) -> Option<Retained<NSWindow>> {
    let handle = HasWindowHandle::window_handle(w).ok()?.as_raw();
    let RawWindowHandle::AppKit(handle) = handle else {
        return None;
    };
    // SAFETY: The view belongs to this live window, on the UI thread.
    unsafe { handle.ns_view.cast::<NSView>().as_ref() }.window()
}

/// Whether the hand swiped over the trackpad just now. GPUI tells it like a side
/// button of the mouse, and some mice send it for theirs.
pub fn is_swipe() -> bool {
    let event = MainThreadMarker::new()
        .and_then(|main| NSApplication::sharedApplication(main).currentEvent());
    event.is_some_and(|event| event.r#type() == NSEventType::Swipe)
}

/// Brings all windows of the app before those of others. No window may be
/// updating then.
pub fn all_to_front() {
    if let Some(main) = MainThreadMarker::new() {
        NSApplication::sharedApplication(main).arrangeInFront(None);
    }
}
