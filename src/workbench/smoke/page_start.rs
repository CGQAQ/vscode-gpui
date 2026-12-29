//! Pages that start with a click, while timers and tasks go on.
use super::*;
use gpui::AsyncApp;
use std::{cell::Cell, rc::Rc};

/// GPUI runs its tasks one after the other, and this check is one of them. A
/// click comes from outside, and so does news of the displays.
#[cfg(windows)]
mod outside {
    use std::{
        cell::Cell,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, WPARAM},
            System::Threading::GetCurrentThreadId,
            UI::WindowsAndMessaging::{
                EnumThreadWindows, KillTimer, SendNotifyMessageW, SetTimer, WM_DISPLAYCHANGE,
            },
        },
        core::BOOL,
    };

    /// Tells the app's own windows again and again that the displays changed.
    pub struct Displays(Arc<AtomicBool>);

    impl Drop for Displays {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    unsafe extern "system" fn add(window: HWND, all: LPARAM) -> BOOL {
        // SAFETY: `change_displays` lends its list until this is done.
        let all = unsafe { &mut *(all.0 as *mut Vec<isize>) };
        all.push(window.0 as isize);
        true.into()
    }

    pub fn change_displays() -> Displays {
        let mut windows: Vec<isize> = vec![];
        let all = LPARAM(&raw mut windows as isize);
        // SAFETY: the list lives longer than the call.
        let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(add), all) };
        assert!(windows.len() > 1, "{windows:?}");
        let over = Arc::new(AtomicBool::new(false));
        let ends = over.clone();
        std::thread::spawn(move || {
            while !ends.load(Ordering::Relaxed) {
                for window in &windows {
                    let window = HWND(*window as _);
                    // SAFETY: a window that is gone by now is only an error.
                    let _ = unsafe {
                        SendNotifyMessageW(window, WM_DISPLAYCHANGE, WPARAM(32), LPARAM(0))
                    };
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        Displays(over)
    }

    type Run = Box<dyn FnOnce()>;

    thread_local! {
        static RUN: Cell<Option<Run>> = const { Cell::new(None) };
    }

    pub fn soon(run: Run) {
        RUN.set(Some(run));
        // SAFETY: the timer belongs to this thread, and `begin` ends it.
        let timer = unsafe { SetTimer(None, 0, 0, Some(begin)) };
        assert_ne!(timer, 0);
    }

    unsafe extern "system" fn begin(_: HWND, _: u32, timer: usize, _: u32) {
        // SAFETY: Windows tells the number of the timer.
        let _ = unsafe { KillTimer(None, timer) };
        if let Some(run) = RUN.take() {
            run();
        }
    }
}

#[cfg(not(windows))]
mod outside {
    pub fn soon(run: Box<dyn FnOnce()>) {
        run();
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let ticks = Rc::new(Cell::new(0));
    let clocks = [(); 8].map(|()| {
        let ticks = ticks.clone();
        cx.spawn(async move |cx| {
            loop {
                let pause = Duration::from_millis(1);
                cx.background_executor().timer(pause).await;
                cx.update(|_| ticks.set(ticks.get() + 1));
            }
        })
    });
    let started = |app: &Workbench| {
        let pages = app.tabs.iter().filter_map(|tab| match tab {
            Tab::Browser(page) => Some(page),
            _ => None,
        });
        pages.filter(|page| !page.browser.sleeps()).count()
    };
    #[cfg(windows)]
    let displays = outside::change_displays();
    for count in 1..=4 {
        let (app, mut own) = (view.downgrade(), cx.clone());
        outside::soon(Box::new(move || {
            app.update_in(&mut own, |app, w, cx| {
                app.command(&Cmd(browsers::NEW), w, cx);
            })
            .unwrap();
        }));
        wait_until!(view, cx, |app: &Workbench, _: &App| started(app) == count);
        draw(cx, "");
    }
    #[cfg(windows)]
    drop(displays);
    // What had to wait goes on.
    let before = ticks.get();
    wait_until!(view, cx, |_: &Workbench, _: &App| ticks.get() > before + 20);
    drop(clocks);
    println!(
        "Verified pages that start with a click while timers and tasks go on and displays change."
    );
}
