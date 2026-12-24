//! The keyboard and the mouse of the person at the computer stay out of
//! workflows. Their windows are visible, so Windows gives them the pointer when
//! another window opens or closes. And whenever a program brings a window to
//! the front, an Alt key goes to the window that is there now.
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        CallNextHookEx, MSG, SetWindowsHookExW, WH_GETMESSAGE, WM_KEYFIRST, WM_KEYLAST,
        WM_MOUSEFIRST, WM_MOUSELAST, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_NCXBUTTONDBLCLK, WM_NULL,
    },
};

/// `WM_MOUSELEAVE`, which the bindings have among the controls.
const WM_MOUSELEAVE: u32 = 0x02A3;

fn is_input(message: u32) -> bool {
    matches!(
        message,
        WM_KEYFIRST..=WM_KEYLAST
            | WM_MOUSEFIRST..=WM_MOUSELAST
            | WM_NCMOUSEMOVE..=WM_NCXBUTTONDBLCLK
            | WM_MOUSELEAVE
            | WM_NCMOUSELEAVE
    )
}

/// Call this in the thread of the windows. The events of workflows do not come
/// through its queue.
pub(super) fn ignore() {
    // SAFETY: The hook is for this thread only, and lasts as long as it.
    let hook = unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(quiet), None, GetCurrentThreadId()) };
    hook.expect("no hook for the messages of this thread");
}

unsafe extern "system" fn quiet(code: i32, taken: WPARAM, message: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: Windows passes the message that the queue is about to give.
        let message = unsafe { &mut *(message.0 as *mut MSG) };
        if is_input(message.message) {
            message.message = WM_NULL;
        }
    }
    // SAFETY: These are the arguments of this call.
    unsafe { CallNextHookEx(None, code, taken, message) }
}
