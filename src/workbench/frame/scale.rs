//! GPUI takes its scale from the system and has no zoom of its own.
//!
//! On Windows, tell the window that its display has another scale, as Windows
//! does when a window moves between displays. All sizes, texts and pointer
//! positions follow. The other systems have no such message, see `system/zoomed.rs`.
#[cfg(windows)]
use ::windows::Win32::{
    Foundation::{LPARAM, POINT, RECT, WPARAM},
    Graphics::Gdi::ClientToScreen,
    UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, IsIconic, SIZE_RESTORED, SendMessageW, WM_DPICHANGED,
        WM_MOVE, WM_SIZE,
    },
};
use gpui::Window;

/// The scale of a window that draws larger than its display asks for.
#[cfg(windows)]
pub(super) fn wanted(window: &Window, factor: f32) -> Option<f32> {
    let wanted = crate::webview::display_scale(window)? * factor;
    // The message carries whole dots per inch.
    Some((wanted * 96.).round() / 96.)
}

#[cfg(not(windows))]
pub(super) fn wanted(window: &Window, factor: f32) -> Option<f32> {
    Some(window.scale_factor() / crate::system::zoomed::of(window) * factor)
}

/// Returns what changes the scale. Run it when GPUI is not updating.
#[cfg(any(not(windows), feature = "smoke"))]
fn by_app(window: &Window, scale: f32) -> impl FnOnce() + 'static {
    let id = window.window_handle().window_id();
    let zoom = scale / window.scale_factor() * crate::system::zoomed::of(window);
    move || crate::system::zoomed::set(id, zoom)
}

#[cfg(not(windows))]
pub(super) fn change(window: &Window, scale: f32) -> Option<impl FnOnce() + 'static> {
    Some(by_app(window, scale))
}

/// Returns what changes the scale. Run it when GPUI is not updating.
#[cfg(windows)]
pub(super) fn change(window: &Window, scale: f32) -> Option<impl FnOnce() + 'static> {
    #[cfg(feature = "smoke")]
    let by_app = crate::system::zoomed::is_on().then(|| by_app(window, scale));
    let window = crate::webview::handle(window)?;
    Some(move || {
        #[cfg(feature = "smoke")]
        if let Some(change) = by_app {
            return change();
        }
        let dpi = (scale * 96.).round() as usize;
        let mut frame = RECT::default();
        let mut client = RECT::default();
        // SAFETY: this runs on the window's thread. Both messages are sent,
        // so the rectangle outlives its use. A closed window gives an error.
        unsafe {
            // A minimized window has no size. Restoring it applies the zoom.
            if IsIconic(window).as_bool() || GetWindowRect(window, &mut frame).is_err() {
                return;
            }
            SendMessageW(
                window,
                WM_DPICHANGED,
                Some(WPARAM(dpi | dpi << 16)),
                Some(LPARAM(&raw const frame as isize)),
            );
            // The frame stays where it is, so Windows reports no change. Its
            // place and size in GPUI's units are different all the same.
            let mut corner = POINT::default();
            let pack = |x: i32, y: i32| Some(LPARAM(((x & 0xffff) | (y << 16)) as isize));
            if ClientToScreen(window, &mut corner).as_bool() {
                SendMessageW(window, WM_MOVE, None, pack(corner.x, corner.y));
            }
            if GetClientRect(window, &mut client).is_ok() {
                let kind = Some(WPARAM(SIZE_RESTORED as usize));
                SendMessageW(window, WM_SIZE, kind, pack(client.right, client.bottom));
            }
        }
    })
}
