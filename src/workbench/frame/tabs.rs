//! The windows of macOS as tabs of one. macOS draws the tabs into its own title
//! bar, so these windows have that one.
use crate::workbench::windows;
use gpui::{AnyWindowHandle, App, Window};
use std::sync::OnceLock;

pub(in crate::workbench) const SETTING: &str = "window.nativeTabs";
pub(in crate::workbench) const NEW: &str = "workbench.action.newWindowTab";
pub(in crate::workbench) const PREVIOUS: &str = "workbench.action.showPreviousWindowTab";
pub(in crate::workbench) const NEXT: &str = "workbench.action.showNextWindowTab";
pub(in crate::workbench) const MOVE: &str = "workbench.action.moveWindowTabToNewWindow";
pub(in crate::workbench) const MERGE: &str = "workbench.action.mergeAllWindowTabs";
pub(in crate::workbench) const BAR: &str = "workbench.action.toggleWindowTabsBar";

/// All windows of the app keep what the setting said when it started.
static ON: OnceLock<bool> = OnceLock::new();

/// Whether windows can be tabs.
pub(in crate::workbench) fn on(cx: &App) -> bool {
    *ON.get_or_init(|| {
        let on = cfg!(target_os = "macos") && windows::preferences(cx)[SETTING] == true;
        #[cfg(target_os = "macos")]
        if on {
            native::prepare(cx);
        }
        on
    })
}

/// Windows with the same name can be tabs of each other.
pub(in crate::workbench) fn group(cx: &App) -> Option<String> {
    on(cx).then(|| super::APP.into())
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, NEW | PREVIOUS | NEXT | MOVE | MERGE | BAR)
}

pub(in crate::workbench) fn hidden(id: &str) -> bool {
    handles(id) && ON.get() != Some(&true)
}

/// Whether macOS makes every new window a tab, as its settings can say.
pub(in crate::workbench) fn always(cx: &App) -> bool {
    #[cfg(target_os = "macos")]
    return on(cx) && native::always();
    #[cfg(not(target_os = "macos"))]
    on(cx)
}

pub(in crate::workbench) fn command(
    id: &str,
    w: &Window,
    plain: bool,
    cx: &mut App,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        on(cx),
        "To have windows as tabs on macOS, set {SETTING} to true and start the app again."
    );
    if id == NEW {
        let front = w.window_handle();
        cx.defer(move |cx| windows::open_tab(front, plain, cx));
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    native::command(id, w, cx);
    Ok(())
}

/// Makes a window that has just opened a tab of another one.
pub(in crate::workbench) fn join(_front: AnyWindowHandle, _w: &Window, _cx: &mut App) {
    #[cfg(target_os = "macos")]
    native::join(_front, _w, _cx);
}

#[cfg(target_os = "macos")]
mod native {
    use super::{super::cocoa::window, *};
    use gpui::AsyncApp;
    use objc2::{
        ClassType, MainThreadMarker,
        ffi::class_addMethod,
        runtime::{AnyClass, AnyObject, Imp, Sel},
        sel,
    };
    use objc2_app_kit::{NSWindow, NSWindowOrderingMode, NSWindowUserTabbingPreference};
    use std::{cell::OnceCell, mem, ptr};

    thread_local! {
        /// The button for a new tab belongs to macOS, which knows no `App`.
        static OWN: OnceCell<AsyncApp> = const { OnceCell::new() };
    }

    /// GPUI hides the bar of the tabs, and goes through them in the order in
    /// which they came. The windows get back what AppKit does.
    pub fn prepare(cx: &App) {
        let _ = OWN.with(|own| own.set(cx.to_async()));
        let Some(class) = AnyClass::get(c"GPUIWindow") else {
            return;
        };
        for way in [
            sel!(addTitlebarAccessoryViewController:),
            sel!(selectNextTab:),
            sel!(selectPreviousTab:),
        ] {
            let usual = NSWindow::class().instance_method(way);
            let (Some(own), Some(usual)) = (class.instance_method(way), usual) else {
                continue;
            };
            if !ptr::eq(own, usual) {
                // SAFETY: Both take the same, and the class is one of windows.
                unsafe { own.set_implementation(usual.implementation()) };
            }
        }
        // The bar has a button for a new tab if the window knows this method.
        // SAFETY: The letters say what the function takes, and nothing.
        unsafe {
            let way = mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject), Imp>(
                new_tab,
            );
            let class = ptr::from_ref(class).cast_mut();
            class_addMethod(class, sel!(newWindowForTab:), way, c"v@:@".as_ptr());
        }
    }

    extern "C-unwind" fn new_tab(_: &AnyObject, _: Sel, _: *mut AnyObject) {
        let Some(app) = OWN.with(|own| own.get().cloned()) else {
            return;
        };
        app.spawn(async |cx: &mut AsyncApp| {
            cx.update(|cx| {
                if let Some(front) = cx.active_window() {
                    windows::open_tab(front, false, cx);
                }
            });
        })
        .detach();
    }

    pub fn always() -> bool {
        MainThreadMarker::new().is_some_and(|main| {
            NSWindow::userTabbingPreference(main) == NSWindowUserTabbingPreference::Always
        })
    }

    /// AppKit tells GPUI about each change, which must not be updating then.
    pub fn command(id: &str, w: &Window, cx: &App) {
        let act: fn(&NSWindow) = match id {
            PREVIOUS => |window| window.selectPreviousTab(None),
            NEXT => |window| window.selectNextTab(None),
            MOVE => |window| window.moveTabToNewWindow(None),
            MERGE => |window| window.mergeAllWindows(None),
            BAR => |window| window.toggleTabBar(None),
            _ => return,
        };
        if let Some(window) = window(w) {
            cx.spawn(async move |_| act(&window)).detach();
        }
    }

    pub fn join(front: AnyWindowHandle, w: &Window, cx: &App) {
        let Some(new) = window(w) else {
            return;
        };
        cx.spawn(async move |cx| {
            let front = front.update(cx, |_, w, _| window(w));
            let Ok(Some(front)) = front else {
                return;
            };
            // macOS may have done so itself.
            let tabs = front.tabbedWindows();
            if !tabs.is_some_and(|tabs| tabs.containsObject(&new)) {
                front.addTabbedWindow_ordered(&new, NSWindowOrderingMode::Above);
            }
            new.makeKeyAndOrderFront(None);
        })
        .detach();
    }
}

#[test]
fn the_commands_show_only_where_windows_can_be_tabs() {
    for id in [NEW, PREVIOUS, NEXT, MOVE, MERGE, BAR] {
        assert!(handles(id) && hidden(id), "{id}");
    }
    assert!(!handles(windows::NEW) && !hidden(windows::NEW));
}
