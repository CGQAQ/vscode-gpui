//! GPUI takes its scale from Windows and has no zoom of its own. Tell the
//! window that its display has another scale, as Windows does when a window
//! moves between displays. All sizes, texts and pointer positions follow.
use ::windows::Win32::{
    Foundation::{LPARAM, POINT, RECT, WPARAM},
    Graphics::Gdi::ClientToScreen,
    UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, IsIconic, SIZE_RESTORED, SendMessageW, WM_DPICHANGED,
        WM_MOVE, WM_SIZE,
    },
};
use gpui::Window;

/// Returns what changes the scale. Run it when GPUI is not updating.
pub(super) fn change(window: &Window, scale: f32) -> Option<impl FnOnce() + 'static> {
    let window = crate::webview::handle(window)?;
    Some(move || {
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
