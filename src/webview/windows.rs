//! WebView2 is a child HWND. GPUI lays out its placeholder and owns focus,
//! while Wry positions the browser in the parent's client coordinates.
use super::*;
use ::windows::{
    Win32::{
        Foundation::{E_POINTER, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{CombineRgn, CreateRectRgn, RGN_DIFF, RGN_ERROR, SetWindowRgn},
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::{
                CallWindowProcW, GWLP_WNDPROC, GetParent, SC_KEYMENU, SetWindowLongPtrW,
                WM_NCDESTROY, WM_SYSCOMMAND, WNDPROC,
            },
        },
    },
    core::{Interface, Owned, PWSTR},
};
use anyhow::Context as _;
use gpui::{
    Bounds, FocusHandle, FutureExt as _, Keystroke, Pixels, WindowId, canvas, div, prelude::*,
};
use keys::{Kept, Way};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, FocusChangedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
        COREWEBVIEW2_PDF_TOOLBAR_ITEMS_FULL_SCREEN, COREWEBVIEW2_PDF_TOOLBAR_ITEMS_MORE_SETTINGS,
        COREWEBVIEW2_PDF_TOOLBAR_ITEMS_PRINT, COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SAVE,
        COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SAVE_AS, COREWEBVIEW2_PERMISSION_KIND,
        COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY, COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
        COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS,
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS,
        COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION, COREWEBVIEW2_PERMISSION_STATE,
        COREWEBVIEW2_PERMISSION_STATE_ALLOW, COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
        COREWEBVIEW2_PERMISSION_STATE_DENY, ICoreWebView2Settings7,
    },
    PermissionRequestedEventHandler, WebMessageReceivedEventHandler, take_pwstr,
};
use wry::{
    Rect, WebView, WebViewExtWindows,
    dpi::{PhysicalPosition, PhysicalSize},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
};

#[path = "edge/keys.rs"]
mod pressed;

thread_local! {
    /// What answered the messages of a window before.
    static ANSWERED: RefCell<HashMap<isize, WNDPROC>> = RefCell::default();
}

/// F10 and Alt alone open the menu of a window, even from a page of another
/// process. Ours has no such menu, but it would get all keys until a click.
fn leave_menu(window: HWND) {
    ANSWERED.with_borrow_mut(|answered| {
        answered.entry(window.0 as isize).or_insert_with(|| {
            // SAFETY: The window lives on this thread, and Windows gives back
            // the function that it had.
            unsafe {
                let before =
                    SetWindowLongPtrW(window, GWLP_WNDPROC, answer_window as *const () as isize);
                std::mem::transmute::<isize, WNDPROC>(before)
            }
        });
    });
}

unsafe extern "system" fn answer_window(
    window: HWND,
    message: u32,
    wide: WPARAM,
    long: LPARAM,
) -> LRESULT {
    // Alt+Space has its sign in the last part, and that menu exists.
    if message == WM_SYSCOMMAND && wide.0 & 0xfff0 == SC_KEYMENU as usize && long.0 == 0 {
        return LRESULT(0);
    }
    let id = window.0 as isize;
    let before = ANSWERED.with_borrow_mut(|answered| match message {
        WM_NCDESTROY => answered.remove(&id),
        _ => answered.get(&id).copied(),
    });
    // SAFETY: This passes the message on as it came.
    unsafe { CallWindowProcW(before.flatten(), window, message, wide, long) }
}

pub fn handle(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// The scale the window's display has, whatever the window itself uses.
pub fn display_scale(window: &Window) -> Option<f32> {
    // SAFETY: the handle belongs to this live window.
    let dpi = unsafe { GetDpiForWindow(handle(window)?) };
    (dpi > 0).then_some(dpi as f32 / 96.)
}

/// How much larger this window draws than its display asks for.
pub fn zoom(window: &Window) -> f64 {
    let zoom = display_scale(window).map_or(1., |display| window.scale_factor() / display);
    // The scale of a window is a whole number of dots per inch.
    if (zoom - 1.).abs() < 0.001 {
        1.
    } else {
        zoom.into()
    }
}

/// Every address goes to a proxy that does not exist. Wry's own arguments have
/// to be repeated.
pub(super) const OFFLINE: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
    --autoplay-policy=no-user-gesture-required --host-resolver-rules=\"MAP * ~NOTFOUND\" \
    --proxy-server=127.0.0.1:1 --proxy-bypass-list=<-loopback>";

/// Leave out what the workbench does itself, or what a file must not start.
pub(super) fn simplify(browser: &WebView) -> Result<()> {
    // SAFETY: Called on the UI thread with a live browser.
    unsafe {
        let settings = browser.webview().Settings()?;
        // Older browsers show all of the toolbar.
        if let Ok(settings) = settings.cast::<ICoreWebView2Settings7>() {
            settings.SetHiddenPdfToolbarItems(
                COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SAVE
                    | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_SAVE_AS
                    | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_PRINT
                    | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_FULL_SCREEN
                    | COREWEBVIEW2_PDF_TOOLBAR_ITEMS_MORE_SETTINGS,
            )?;
        }
    }
    Ok(())
}

/// What a page gets when it asks. `allowedPermissionsInWebview` in `app.ts` of
/// VS Code has the same list for extensions. A file from anywhere gets nothing.
fn answer(kind: COREWEBVIEW2_PERMISSION_KIND, offline: bool) -> COREWEBVIEW2_PERMISSION_STATE {
    match kind {
        COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ
        | COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS
            if !offline =>
        {
            COREWEBVIEW2_PERMISSION_STATE_ALLOW
        }
        // VS Code asks where to save each file. Here WebView2 asks once.
        COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS if !offline => {
            COREWEBVIEW2_PERMISSION_STATE_DEFAULT
        }
        _ => COREWEBVIEW2_PERMISSION_STATE_DENY,
    }
}

/// Passes on what a page says, and the address that it has at that moment. A
/// page can make its address longer than Wry can take without a crash.
pub(super) fn listen(browser: &WebView, hear: impl Fn(&str, &str) + 'static) -> Result<()> {
    let said = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
        let args = args.ok_or(E_POINTER)?;
        let (mut from, mut text) = (PWSTR::null(), PWSTR::null());
        // SAFETY: The arguments are valid while the handler runs, and both texts
        // belong to us.
        unsafe {
            args.Source(&mut from)?;
            let from = take_pwstr(from);
            args.TryGetWebMessageAsString(&mut text)?;
            hear(&from, &take_pwstr(text));
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: Called on the UI thread with a live browser, which owns the
    // handler.
    unsafe {
        browser
            .webview()
            .add_WebMessageReceived(&said, &mut token)?;
    }
    Ok(())
}

/// Without this, WebView2 asks the user in a dialog of its own, also about the
/// camera and the microphone. Browser tabs have questions of ours.
pub(super) fn guard(browser: &WebView, offline: bool) -> Result<()> {
    let asked = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
        let args = args.ok_or(E_POINTER)?;
        let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
        // SAFETY: The arguments are valid while the handler runs.
        unsafe {
            args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
            args.PermissionKind(&mut kind)?;
            args.SetState(answer(kind, offline))
        }
    }));
    let mut token = 0;
    // SAFETY: Called on the UI thread with a live browser, which owns the
    // handler.
    unsafe {
        browser
            .webview()
            .add_PermissionRequested(&asked, &mut token)?;
    }
    Ok(())
}

// InPrivate views can share storage when backed by the same data folder.
// Keep one temporary directory per panel, under a single application directory.
thread_local! {
    static PROFILES: RefCell<Option<tempfile::TempDir>> = const { RefCell::new(None) };
}

pub(super) fn profile(cx: &App) -> Result<(wry::WebContext, async_channel::Sender<()>)> {
    let (folder, open) = private_folder(cx)?;
    Ok((wry::WebContext::new(Some(folder)), open))
}

/// A folder that goes away after the last sender.
pub(super) fn private_folder(cx: &App) -> Result<(PathBuf, async_channel::Sender<()>)> {
    let directory = PROFILES.with_borrow_mut(|root| -> std::io::Result<_> {
        if root.is_none() {
            *root = Some(tempfile::TempDir::with_prefix("code-gpui-webview-")?);
        }
        tempfile::tempdir_in(root.as_ref().unwrap())
    })?;
    let folder = directory.path().to_owned();
    let (open, closed) = async_channel::bounded(1);
    let executor = cx.background_executor().clone();
    cx.background_spawn(async move {
        let _ = closed.recv().await;
        // Give WebView2 time to release file handles after controller.Close().
        executor.timer(std::time::Duration::from_millis(500)).await;
        drop(directory);
    })
    .detach();
    Ok((folder, open))
}

// GPUI's executor can stop before the last browser exits. Only wait after
// the event loop has returned, and only for this launch's temporary files.
pub fn cleanup_profiles() {
    if let Some(root) = PROFILES.take() {
        for millis in [0, 25, 50, 100, 200, 400] {
            std::thread::sleep(std::time::Duration::from_millis(millis));
            if std::fs::remove_dir_all(root.path()).is_ok() {
                let _ = root.keep();
                return;
            }
        }
    }
}

pub struct Child {
    surface: Rc<Surface>,
    home: WindowId,
    news: async_channel::Receiver<News>,
    _blur: gpui::Subscription,
    _keys: gpui::Task<()>,
}

impl Drop for Child {
    fn drop(&mut self) {
        self.surface.blur();
    }
}

/// What WebView2 says while it has the keyboard.
enum News {
    /// Now the page has it.
    Focused,
    /// The page doesn't get this key.
    Key(Keystroke),
    /// The page has this key first. It knows it by its number.
    Offered(Keystroke, u32),
}

struct Surface {
    browser: Weak<WebView>,
    focus: FocusHandle,
    focused: Cell<bool>,
    kept: Cell<Kept>,
    /// Whether the window had the focus in the page when it was last drawn.
    wanted: Cell<bool>,
    /// Browser tabs have a size of their own. Others follow the window.
    zoom: Cell<Option<f64>>,
    overlays: RefCell<Option<Vec<Bounds<Pixels>>>>,
    mounted: RefCell<Weak<Mounted>>,
}

// The element state disappears when its tab or sidebar is no longer rendered.
// Sharing the mount across a move between groups avoids hiding the new view
// when GPUI releases the previous frame's state.
struct Mounted {
    surface: Rc<Surface>,
    bounds: Cell<Option<Rect>>,
    zoom: Cell<f64>,
    holes: RefCell<Vec<[i32; 4]>>,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        if let Some(browser) = self.surface.browser.upgrade() {
            self.surface.blur();
            let _ = browser.set_visible(false);
        }
    }
}

impl Surface {
    fn blur(&self) {
        if self.focused.replace(false)
            && let Some(browser) = self.browser.upgrade()
        {
            let _ = focus_window(&browser);
        }
    }

    /// Follow the keyboard of a window, and hand it the keys of the page.
    fn listen(
        self: &Rc<Self>,
        news: async_channel::Receiver<News>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::Subscription, gpui::Task<()>) {
        if let Some(window) = handle(window) {
            leave_menu(window);
        }
        let surface = self.clone();
        let blur = window.on_focus_out(&self.focus, cx, move |_, _, _| surface.blur());
        let target = Rc::downgrade(self);
        let keys = window.spawn(cx, async move |cx| {
            while let Ok(news) = news.recv().await {
                let key = match news {
                    News::Focused => None,
                    News::Key(key) => Some(key),
                    News::Offered(key, code) => {
                        let facts = target.upgrade().and_then(|surface| {
                            let view = surface.browser.upgrade()?.webview();
                            Some((view, surface.kept.get().tab))
                        });
                        let Some((view, tab)) = facts else {
                            break;
                        };
                        let uses = pressed::uses(&view, code, tab)
                            .with_timeout(keys::PATIENCE, cx.background_executor());
                        if matches!(uses.await, Ok(Ok(true))) {
                            continue;
                        }
                        Some(key)
                    }
                };
                let Some(surface) = target.upgrade() else {
                    break;
                };
                let heard = cx.update(|window, cx| {
                    if !surface.focused.get() || surface.mounted.borrow().strong_count() == 0 {
                        return false;
                    }
                    window.focus(&surface.focus, cx);
                    let Some(key) = key else {
                        return false;
                    };
                    keys::pass(key, window, cx);
                    let chord = keys::in_chord(window, cx);
                    if chord {
                        // The rest of the shortcut can be a plain key, which
                        // WebView2 tells nobody.
                        surface.blur();
                    }
                    chord
                });
                drop(surface);
                match heard {
                    Ok(false) => {}
                    Ok(true) => {
                        // The page gets the keyboard back when it is drawn.
                        let mut waits = true;
                        while waits {
                            cx.background_executor().timer(CHORD).await;
                            let on = cx.update(|window, cx| {
                                let on = keys::in_chord(window, cx);
                                if !on {
                                    window.refresh();
                                }
                                on
                            });
                            waits = on.unwrap_or_default();
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        (blur, keys)
    }

    fn paint(
        self: &Rc<Self>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        scrolling: bool,
        cx: &App,
    ) -> Result<()> {
        let Some(browser) = self.browser.upgrade() else {
            return Ok(());
        };
        let visible = bounds.intersect(&window.content_mask().bounds);
        if visible.is_empty() {
            return Ok(());
        }
        // A partially scrolled editor inset keeps its original page geometry.
        // Clip the child window rather than reflowing content at the top edge.
        let bounds = if scrolling { bounds } else { visible };
        let scale = window.scale_factor();
        let physical = |px: Pixels| (f32::from(px) * scale).round() as i32;
        let x = physical(bounds.left());
        let y = physical(bounds.top());
        let width = physical(bounds.right()) - x;
        let height = physical(bounds.bottom()) - y;
        let rect = Rect {
            position: PhysicalPosition::new(x, y).into(),
            size: PhysicalSize::new(width, height).into(),
        };
        let id = gpui::SharedString::from(format!("webview-{}", browser.id()));
        let mounted = window.with_global_id(id.into(), |id, window| {
            window.with_element_state(id, |previous: Option<Rc<Mounted>>, _| {
                let mount = previous
                    .or_else(|| self.mounted.borrow().upgrade())
                    .unwrap_or_else(|| {
                        let mount = Rc::new(Mounted {
                            surface: self.clone(),
                            bounds: Cell::new(None),
                            zoom: Cell::new(1.),
                            holes: RefCell::default(),
                        });
                        *self.mounted.borrow_mut() = Rc::downgrade(&mount);
                        mount
                    });
                (mount.clone(), mount)
            })
        });
        let zoom = self.zoom.get().unwrap_or_else(|| zoom(window));
        if mounted.zoom.replace(zoom) != zoom {
            browser.zoom(zoom)?;
        }
        let moved = mounted.bounds.get() != Some(rect);
        if moved {
            browser.set_bounds(rect)?;
        }
        let mut holes = self
            .overlays
            .take()
            .unwrap_or_default()
            .iter()
            .filter(|overlay| bounds.intersects(overlay))
            .map(|overlay| {
                [
                    physical(overlay.left()) - x,
                    physical(overlay.top()) - y,
                    physical(overlay.right()) - x,
                    physical(overlay.bottom()) - y,
                ]
            })
            .collect::<Vec<_>>();
        if scrolling {
            let top = physical(visible.top()) - y;
            let bottom = physical(visible.bottom()) - y;
            let left = physical(visible.left()) - x;
            let right = physical(visible.right()) - x;
            if top > 0 {
                holes.push([0, 0, width, top]);
            }
            if bottom < height {
                holes.push([0, bottom, width, height]);
            }
            if left > 0 {
                holes.push([0, 0, left, height]);
            }
            if right < width {
                holes.push([right, 0, width, height]);
            }
        }
        if mounted.bounds.get().is_none()
            || *mounted.holes.borrow() != holes
            || (moved && !holes.is_empty())
        {
            clip_overlays(&browser, width, height, &holes)?;
            mounted.holes.replace(holes);
        }
        if moved {
            if mounted.bounds.get().is_none() {
                browser.set_visible(true)?;
            }
            mounted.bounds.set(Some(rect));
        }
        self.wanted.set(self.focus.is_focused(window));
        if self.wanted.get()
            && !self.focused.get()
            && window.is_window_active()
            && !keys::in_chord(window, cx)
        {
            browser.focus()?;
        }
        Ok(())
    }
}

/// Give the keyboard to the window with the page. Wry only knows the first one.
fn focus_window(browser: &WebView) -> Result<()> {
    // SAFETY: This runs on the thread of the window and the live browser.
    unsafe {
        let mut own = HWND::default();
        browser.controller().ParentWindow(&mut own)?;
        SetFocus(Some(GetParent(own)?))?;
    }
    Ok(())
}

// Child windows are always above the GPUI swap chain. Cut out the portions
// occupied by workbench overlays so they receive both paint and mouse input.
fn clip_overlays(browser: &WebView, width: i32, height: i32, holes: &[[i32; 4]]) -> Result<()> {
    let mut hwnd = Default::default();
    // SAFETY: Wry owns the container HWND on this thread. Each region is
    // released here unless a successful SetWindowRgn transfers it to Windows.
    unsafe {
        browser.controller().ParentWindow(&mut hwnd)?;
        if holes.is_empty() {
            anyhow::ensure!(
                SetWindowRgn(hwnd, None, true) != 0,
                "Cannot clear webview clipping"
            );
            return Ok(());
        }
        let region = Owned::new(CreateRectRgn(0, 0, width, height));
        for &[left, top, right, bottom] in holes {
            let cut = Owned::new(CreateRectRgn(left, top, right, bottom));
            anyhow::ensure!(
                CombineRgn(Some(*region), Some(*region), Some(*cut), RGN_DIFF) != RGN_ERROR,
                "Cannot compute webview clipping"
            );
        }
        anyhow::ensure!(
            SetWindowRgn(hwnd, Some(*region), true) != 0,
            "Cannot clip webview"
        );
        std::mem::forget(region);
    }
    Ok(())
}

impl Child {
    pub fn new(browser: &Rc<WebView>, window: &mut Window, cx: &mut App) -> Result<Self> {
        let surface = Rc::new(Surface {
            browser: Rc::downgrade(browser),
            focus: cx.focus_handle(),
            focused: Cell::new(false),
            kept: Cell::default(),
            wanted: Cell::new(false),
            zoom: Cell::new(None),
            overlays: RefCell::default(),
            mounted: RefCell::default(),
        });

        // COM callbacks can run while GPUI is already updating the window.
        // Queue focus and key events for the next turn of the UI executor.
        let (tx, rx) = async_channel::unbounded();
        pressed::attach(&browser.webview())?;
        let controller = browser.controller();
        let mut token = 0;
        // SAFETY: the controller and all handlers live on the window thread.
        // No handler retains the controller or the WebView.
        unsafe {
            controller.add_GotFocus(
                &FocusChangedEventHandler::create(Box::new({
                    let tx = tx.clone();
                    let surface = surface.clone();
                    move |_, _| {
                        surface.focused.set(true);
                        // Each new search moves the focus into the page. The
                        // input for its text would lose what someone types.
                        if surface.kept.get().still && !surface.wanted.get() && !clicks() {
                            surface.blur();
                            return Ok(());
                        }
                        let _ = tx.try_send(News::Focused);
                        Ok(())
                    }
                })),
                &mut token,
            )?;
            controller.add_LostFocus(
                &FocusChangedEventHandler::create(Box::new({
                    let surface = surface.clone();
                    move |_, _| {
                        surface.focused.set(false);
                        Ok(())
                    }
                })),
                &mut token,
            )?;
            let target = surface.clone();
            controller.add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = Default::default();
                    args.KeyEventKind(&mut kind)?;
                    if matches!(
                        kind,
                        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                            | COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                    ) {
                        let (mut key, mut state) = (0, Default::default());
                        args.VirtualKey(&mut key)?;
                        args.PhysicalKeyStatus(&mut state)?;
                        let kept = target.kept.get();
                        let known = VIRTUAL_KEY(key as u16);
                        let held = pressed::held();
                        let Some(stroke) = pressed::stroke(known, state.ScanCode, held, kept.tab)
                        else {
                            return Ok(());
                        };
                        match kept.way(&stroke, false) {
                            Way::Page => {}
                            Way::Offered => {
                                let _ = tx.try_send(News::Offered(stroke, key));
                            }
                            Way::Workbench => {
                                if tx.try_send(News::Key(stroke)).is_ok() {
                                    args.SetHandled(true)?;
                                }
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        let (blur, keys) = surface.listen(rx.clone(), window, cx);
        Ok(Self {
            surface,
            home: Window::window_handle(window).window_id(),
            news: rx,
            _blur: blur,
            _keys: keys,
        })
    }

    /// Show the page in a window. It tells whether that is another one.
    pub fn enter(
        &mut self,
        browser: &Rc<WebView>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<bool> {
        let home = Window::window_handle(window).window_id();
        if self.home == home {
            return Ok(false);
        }
        self.home = home;
        let native = handle(window).context("The page can't go to this window")?;
        // It appears when the window knows its place.
        browser.set_visible(false)?;
        browser.reparent(native.0 as isize)?;
        self.surface.blur();
        if let Some(mounted) = self.surface.mounted.borrow().upgrade() {
            mounted.bounds.set(None);
        }
        (self._blur, self._keys) = self.surface.listen(self.news.clone(), window, cx);
        Ok(true)
    }

    pub fn focus_handle(&self, _: &App) -> FocusHandle {
        self.surface.focus.clone()
    }

    /// Give the page the keyboard, also if its window is not in front. It says
    /// a moment later that it has it.
    #[cfg(feature = "smoke")]
    #[allow(dead_code)] // The standalone example has no checks.
    pub fn take_keyboard(&self) -> bool {
        let has = self.surface.focused.get();
        if let Some(browser) = self.surface.browser.upgrade().filter(|_| !has) {
            let _ = browser.focus();
        }
        has
    }

    /// A key as Windows sends it. It can't have Ctrl or another one with it,
    /// because Windows asks the real keyboard for those.
    #[cfg(feature = "smoke")]
    #[allow(dead_code)]
    pub fn press(&self, key: u16) -> Result<()> {
        use ::windows::Win32::{
            System::Threading::GetCurrentThreadId,
            UI::WindowsAndMessaging::{
                GUITHREADINFO, GetGUIThreadInfo, PostMessageW, WM_KEYDOWN, WM_KEYUP,
            },
        };
        anyhow::ensure!(self.surface.focused.get(), "The page has no keyboard");
        // SAFETY: The structure is live, and the messages have no pointers.
        unsafe {
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            GetGUIThreadInfo(GetCurrentThreadId(), &mut info)?;
            let scan = (MapVirtualKeyW(key.into(), MAPVK_VK_TO_VSC) as isize) << 16;
            let page = Some(info.hwndFocus);
            let key = WPARAM(key.into());
            PostMessageW(page, WM_KEYDOWN, key, LPARAM(scan | 1))?;
            PostMessageW(
                page,
                WM_KEYUP,
                key,
                LPARAM(scan | 0xc000_0001_u32 as i32 as isize),
            )?;
        }
        Ok(())
    }

    pub(super) fn keeps(&self, change: impl FnOnce(&mut Kept)) {
        let mut kept = self.surface.kept.get();
        change(&mut kept);
        self.surface.kept.set(kept);
    }

    pub fn set_zoom(&self, zoom: f64) {
        self.surface.zoom.set(Some(zoom));
    }

    pub fn exclude_overlay(&self, bounds: Bounds<Pixels>) {
        if let Some(overlays) = self.surface.overlays.borrow_mut().as_mut() {
            overlays.push(bounds);
        }
    }

    pub fn element(&self, scrolling: bool) -> AnyElement {
        let surface = self.surface.clone();
        surface.overlays.replace(Some(Vec::new()));
        div()
            .size_full()
            .track_focus(&surface.focus)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        if let Err(error) = surface.paint(bounds, window, scrolling, cx) {
                            eprintln!("WebView2 layout failed: {error}");
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}

/// A page gets the keyboard back so long after a shortcut of several keys.
const CHORD: std::time::Duration = std::time::Duration::from_millis(100);

/// Whether a link opens behind the page: with Ctrl, but not with Shift too.
pub(super) fn behind() -> bool {
    // SAFETY: This only reads the state of two keys.
    unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 && GetKeyState(VK_SHIFT.0 as i32) >= 0 }
}

/// Whether a button of the mouse is down, also over a page.
fn clicks() -> bool {
    // SAFETY: Reads the state of the keys.
    let down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) } < 0;
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(down)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_get_only_what_vs_code_gives_them() {
        use webview2_com::Microsoft::Web::WebView2::Win32::*;
        for kind in [
            COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION,
            COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
            COREWEBVIEW2_PERMISSION_KIND_CAMERA,
            COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION,
            COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS,
            COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE,
            COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS,
            COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES,
            COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT,
        ] {
            for offline in [false, true] {
                assert_eq!(answer(kind, offline), COREWEBVIEW2_PERMISSION_STATE_DENY);
            }
        }
        for kind in [
            COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
            COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS,
        ] {
            assert_eq!(answer(kind, false), COREWEBVIEW2_PERMISSION_STATE_ALLOW);
            assert_eq!(answer(kind, true), COREWEBVIEW2_PERMISSION_STATE_DENY);
        }
    }
}
