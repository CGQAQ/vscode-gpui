//! WebView2 has a message loop of its own while it starts a page. The timers
//! and tasks of GPUI are messages, too. One that comes in the middle of other
//! work finds the app busy, and that would end it. So they wait here.
use std::cell::RefCell;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        CallNextHookEx, GetClassNameW, HC_ACTION, HHOOK, MSG, PM_REMOVE, PostMessageW,
        SetWindowsHookExW, UnhookWindowsHookEx, WH_GETMESSAGE, WM_KEYFIRST, WM_KEYLAST, WM_NULL,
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
        // SAFETY: the hook belongs to this thread.
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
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
        if waits(taken) {
            WAITING.with_borrow_mut(|all| all.push(*taken));
            taken.hwnd = HWND::default();
            taken.message = WM_NULL;
        }
    }
    // SAFETY: these are the values that Windows has given.
    unsafe { CallNextHookEx(None, code, taken, message) }
}

/// Keys, too, because letters would get lost. A window finds the app busy for
/// all others and leaves them out.
fn waits(message: &MSG) -> bool {
    if message.hwnd.is_invalid() {
        return false;
    }
    let mut name = [0; 32];
    // SAFETY: this only reads.
    let length = unsafe { GetClassNameW(message.hwnd, &mut name) };
    let name = String::from_utf16_lossy(&name[..length.max(0) as usize]);
    let is_key = (WM_KEYFIRST..=WM_KEYLAST).contains(&message.message);
    name == TASKS || name == SHOWN && is_key
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_MESSAGE,
            PeekMessageW, RegisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_KEYDOWN, WM_MOUSEMOVE,
            WM_USER, WNDCLASSW,
        },
        core::HSTRING,
    };

    thread_local! {
        static SEEN: RefCell<Vec<(u32, usize)>> = const { RefCell::new(vec![]) };
    }

    unsafe extern "system" fn see(at: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message >= WM_USER || [WM_KEYDOWN, WM_MOUSEMOVE].contains(&message) {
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
            let (style, more) = (WINDOW_STYLE(0), WINDOW_EX_STYLE(0));
            let parent = Some(HWND_MESSAGE);
            CreateWindowExW(
                more, &class, None, style, 0, 0, 0, 0, parent, None, None, None,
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
    fn tasks_and_keys_wait_until_the_page_has_started() {
        let (tasks, shown, page) = (window(TASKS), window(SHOWN), window("A page"));
        let post = |at, message, value| {
            unsafe { PostMessageW(Some(at), message, WPARAM(value), LPARAM(0)) }.unwrap();
        };
        let result = calmly(|| {
            post(tasks, WM_USER + 2, 1);
            post(shown, WM_KEYDOWN, 65);
            post(page, WM_USER + 7, 2);
            post(shown, WM_MOUSEMOVE, 3);
            post(tasks, WM_USER + 7, 4);
            assert_eq!(pump(), [(WM_USER + 7, 2), (WM_MOUSEMOVE, 3)]);
            // One page can start another.
            calmly(|| post(tasks, WM_USER + 2, 5));
            "done"
        });
        assert_eq!(result, "done");
        let late = [
            (WM_USER + 2, 1),
            (WM_KEYDOWN, 65),
            (WM_USER + 7, 4),
            (WM_USER + 2, 5),
        ];
        assert_eq!(pump(), late);
        post(tasks, WM_USER + 2, 6);
        assert_eq!(pump(), [(WM_USER + 2, 6)]);
        for window in [tasks, shown, page] {
            unsafe { DestroyWindow(window) }.unwrap();
        }
    }
}
