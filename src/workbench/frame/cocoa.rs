//! What the app asks AppKit itself about a window.
use gpui::Window;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSApplication, NSEvent, NSEventType, NSView, NSWindow};
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// The view in which GPUI draws the window.
pub fn view(w: &Window) -> Option<Retained<NSView>> {
    let handle = HasWindowHandle::window_handle(w).ok()?.as_raw();
    let RawWindowHandle::AppKit(handle) = handle else {
        return None;
    };
    // SAFETY: The view belongs to this live window, on the UI thread.
    unsafe { Retained::retain(handle.ns_view.cast::<NSView>().as_ptr()) }
}

pub fn window(w: &Window) -> Option<Retained<NSWindow>> {
    view(w)?.window()
}

/// The number of the window in front at the mouse, of any program.
pub fn window_below_mouse(main: MainThreadMarker) -> isize {
    let spot = NSEvent::mouseLocation();
    NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(spot, 0, main)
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
