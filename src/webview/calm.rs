//! WebView2 has a message loop of its own while it starts a page. The timers
//! and tasks of GPUI are messages, too. One that comes in the middle of other
//! work finds the app busy, and that would end it. Keys, clicks and frames that
//! find it busy get lost. So all of them wait here, as if the app had no loop.
use std::cell::RefCell;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Gdi::ValidateRect,
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetClassNameW, HC_ACTION, HHOOK, MSG, PM_REMOVE,
        PeekMessageW, PostMessageW, PostQuitMessage, SetWindowsHookExW, TranslateMessage,
        UnhookWindowsHookEx, WH_GETMESSAGE, WM_MOUSEMOVE, WM_NCMOUSEMOVE, WM_NULL, WM_PAINT,
        WM_QUIT, WM_TIMER,
    },
};

/// The classes that GPUI's windows have. The first one is never seen, and gets
/// the tasks.
const TASKS: &str = "Zed::PlatformWindow";
const SHOWN: &str = "Zed::Window";

thread_local! {
    static WAITING: RefCell<Vec<MSG>> = const { RefCell::new(vec![]) };
}

struct Calm(HHOOK);

impl Drop for Calm {
    fn drop(&mut self) {
        // What is still on its way is newer than what waits, so it goes behind.
        let mut message = MSG::default();
        // SAFETY: this is the loop of WebView2 once more. The hook belongs to
        // this thread.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    PostQuitMessage(message.wParam.0 as i32);
                    break;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            let _ = UnhookWindowsHookEx(self.0);
        }
        for message in WAITING.take() {
            let MSG {
                hwnd,
                message,
                wParam,
                lParam,
                ..
            } = message;
            // SAFETY: a window that is gone by now is only an error.
            let _ = unsafe { PostMessageW(Some(hwnd), message, wParam, lParam) };
        }
    }
}

/// Runs something that can take messages from Windows. Those for GPUI come
/// afterwards, in the same order.
pub fn calmly<T>(run: impl FnOnce() -> T) -> T {
    // SAFETY: the hook is only for this thread and goes before `run` returns.
    let hook = unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(hold), None, GetCurrentThreadId()) };
    let _calm = hook.map(Calm);
    run()
}

unsafe extern "system" fn hold(code: i32, taken: WPARAM, message: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && taken.0 as u32 & PM_REMOVE.0 != 0 {
        // SAFETY: Windows gives the message that is taken, and it may be changed.
        let taken = unsafe { &mut *(message.0 as *mut MSG) };
        if is_for_gpui(taken.hwnd) {
            keep(*taken);
            taken.hwnd = HWND::default();
            taken.message = WM_NULL;
        }
    }
    // SAFETY: these are the values that Windows has given.
    unsafe { CallNextHookEx(None, code, taken, message) }
}

fn keep(taken: MSG) {
    let moves = |kind: u32| [WM_MOUSEMOVE, WM_NCMOUSEMOVE].contains(&kind);
    WAITING.with_borrow_mut(|all| match taken.message {
        // GPUI asks for the next frame of each window by itself. Until then,
        // Windows would tell it again and again.
        WM_PAINT => {
            // SAFETY: a window that is gone by now is only an error.
            let _ = unsafe { ValidateRect(Some(taken.hwnd), None) };
        }
        // This one comes back by itself, too.
        WM_TIMER => {}
        // Only the last place of the mouse counts.
        kind if moves(kind) && all.last().is_some_and(|last| moves(last.message)) => {
            *all.last_mut().unwrap() = taken;
        }
        _ => all.push(taken),
    });
}

fn is_for_gpui(window: HWND) -> bool {
    if window.is_invalid() {
        return false;
    }
    let mut name = [0; 32];
    // SAFETY: this only reads.
    let length = unsafe { GetClassNameW(window, &mut name) };
    let name = String::from_utf16_lossy(&name[..length.max(0) as usize]);
    name == TASKS || name == SHOWN
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Win32::{
            Graphics::Gdi::InvalidateRect,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SW_SHOWNOACTIVATE,
                ShowWindow, WM_KEYDOWN, WM_LBUTTONUP, WM_USER, WNDCLASSW, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
        core::HSTRING,
    };

    thread_local! {
        static SEEN: RefCell<Vec<(u32, usize)>> = const { RefCell::new(vec![]) };
    }

    unsafe extern "system" fn see(at: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        let input = [WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT];
        if message >= WM_USER || input.contains(&message) {
            SEEN.with_borrow_mut(|seen| seen.push((message, w.0)));
        }
        unsafe { DefWindowProcW(at, message, w, l) }
    }

    fn window(class: &str) -> HWND {
        let class = HSTRING::from(class);
        let kind = WNDCLASSW {
            lpfnWndProc: Some(see),
            lpszClassName: windows::core::PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&kind);
            // Beside all screens.
            let (at, side) = (-20_000, 9);
            let more = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            CreateWindowExW(
                more, &class, None, WS_POPUP, at, at, side, side, None, None, None, None,
            )
        }
        .unwrap()
    }

    /// What a message loop hands out now.
    fn pump() -> Vec<(u32, usize)> {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&message) };
        }
        SEEN.take()
    }

    #[test]
    fn all_for_the_app_waits_until_the_page_has_started() {
        let (tasks, shown, page) = (window(TASKS), window(SHOWN), window("A page"));
        let post = |at, message, value| {
            unsafe { PostMessageW(Some(at), message, WPARAM(value), LPARAM(0)) }.unwrap();
        };
        let result = calmly(|| {
            post(tasks, WM_USER + 2, 1);
            post(shown, WM_KEYDOWN, 65);
            post(page, WM_USER + 7, 2);
            post(shown, WM_MOUSEMOVE, 3);
            post(shown, WM_MOUSEMOVE, 4);
            post(shown, WM_LBUTTONUP, 0);
            post(tasks, WM_USER + 7, 4);
            assert_eq!(pump(), [(WM_USER + 7, 2)]);
            // One page can start another.
            calmly(|| post(tasks, WM_USER + 2, 5));
            "done"
        });
        assert_eq!(result, "done");
        let late = [
            (WM_USER + 2, 1),
            (WM_KEYDOWN, 65),
            (WM_MOUSEMOVE, 4),
            (WM_LBUTTONUP, 0),
            (WM_USER + 7, 4),
            (WM_USER + 2, 5),
        ];
        assert_eq!(pump(), late);
        post(tasks, WM_USER + 2, 6);
        assert_eq!(pump(), [(WM_USER + 2, 6)]);
        // A frame isn't asked for again and again meanwhile.
        let paint = || unsafe { InvalidateRect(Some(shown), None, false) };
        let _ = unsafe { ShowWindow(shown, SW_SHOWNOACTIVATE) };
        pump();
        assert!(paint().as_bool());
        assert_eq!(pump(), [(WM_PAINT, 0)]);
        assert!(paint().as_bool());
        calmly(|| assert_eq!(pump(), []));
        assert_eq!(pump(), []);
        for window in [tasks, shown, page] {
            unsafe { DestroyWindow(window) }.unwrap();
        }
    }
}
