//! WebView2 is a child HWND. GPUI lays out its placeholder and owns focus,
//! while Wry positions the browser in the parent's client coordinates.
use super::*;
use ::windows::{
    Win32::{
        Foundation::{E_POINTER, HWND},
        Graphics::Gdi::{CombineRgn, CreateRectRgn, RGN_DIFF, RGN_ERROR, SetWindowRgn},
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::GetParent},
    },
    core::{Interface, Owned, PWSTR},
};
use anyhow::Context as _;
use gpui::{Bounds, FocusHandle, Keystroke, Modifiers, Pixels, WindowId, canvas, div, prelude::*};
use std::{
    cell::{Cell, RefCell},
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

pub(super) struct Child {
    surface: Rc<Surface>,
    home: WindowId,
    /// That the page has the keyboard, and keys that it leaves to the window.
    news: async_channel::Receiver<Option<Keystroke>>,
    _blur: gpui::Subscription,
    _keys: gpui::Task<()>,
}

impl Drop for Child {
    fn drop(&mut self) {
        self.surface.blur();
    }
}

struct Surface {
    browser: Weak<WebView>,
    focus: FocusHandle,
    focused: Cell<bool>,
    history: Cell<bool>,
    /// Whether it shows a PDF file, which has other keys to find text.
    pdf: Cell<bool>,
    /// Whether the window had the focus in the page when it was last drawn.
    wanted: Cell<bool>,
    navigation: Cell<bool>,
    // Whether the page can be searched, and whether its find widget shows.
    find: Cell<Option<bool>>,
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
        news: async_channel::Receiver<Option<Keystroke>>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::Subscription, gpui::Task<()>) {
        let surface = self.clone();
        let blur = window.on_focus_out(&self.focus, cx, move |_, _, _| surface.blur());
        let target = Rc::downgrade(self);
        let keys = window.spawn(cx, async move |cx| {
            while let Ok(event) = news.recv().await {
                let Some(surface) = target.upgrade() else {
                    break;
                };
                let heard = cx.update(|window, cx| {
                    if surface.focused.get() && surface.mounted.borrow().strong_count() > 0 {
                        window.focus(&surface.focus, cx);
                        if let Some(key) = event {
                            window.dispatch_keystroke(key, cx);
                        }
                    }
                });
                if heard.is_err() {
                    break;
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
        if self.wanted.get() && !self.focused.get() && window.is_window_active() {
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
            history: Cell::new(false),
            pdf: Cell::new(false),
            wanted: Cell::new(false),
            navigation: Cell::new(false),
            find: Cell::new(None),
            zoom: Cell::new(None),
            overlays: RefCell::default(),
            mounted: RefCell::default(),
        });

        // COM callbacks can run while GPUI is already updating the window.
        // Queue focus and key events for the next turn of the UI executor.
        let (tx, rx) = async_channel::unbounded::<Option<Keystroke>>();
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
                        if surface.pdf.get() && !surface.wanted.get() && !clicks() {
                            surface.blur();
                            return Ok(());
                        }
                        let _ = tx.try_send(None);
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
                        let mut key = 0;
                        args.VirtualKey(&mut key)?;
                        let down = |key: VIRTUAL_KEY| GetKeyState(key.0 as i32) < 0;
                        let modifiers = Modifiers {
                            control: down(VK_CONTROL),
                            alt: down(VK_MENU),
                            shift: down(VK_SHIFT),
                            ..Default::default()
                        };
                        let key = VIRTUAL_KEY(key as u16);
                        if let Some(key) = shortcut(key, modifiers, target.history.get())
                            .or_else(|| find_shortcut(key, modifiers, target.find.get()))
                            .or_else(|| {
                                target
                                    .navigation
                                    .get()
                                    .then(|| browser_shortcut(key, modifiers))
                                    .flatten()
                            })
                            .or_else(|| pdf_shortcut(key, modifiers).filter(|_| target.pdf.get()))
                            && tx.try_send(Some(key)).is_ok()
                        {
                            args.SetHandled(true)?;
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

    pub fn reserve_history(&self) {
        self.surface.history.set(true);
    }

    pub fn reserve_pdf_find(&self) {
        self.surface.pdf.set(true);
    }

    pub fn reserve_browser_navigation(&self) {
        self.surface.navigation.set(true);
    }

    pub fn set_zoom(&self, zoom: f64) {
        self.surface.zoom.set(Some(zoom));
    }

    pub fn reserve_find(&self, open: bool) {
        self.surface.find.set(Some(open));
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
                    move |bounds, _, window, _| {
                        if let Err(error) = surface.paint(bounds, window, scrolling) {
                            eprintln!("WebView2 layout failed: {error}");
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}

/// Whether a link opens behind the page: with Ctrl, but not with Shift too.
pub(super) fn behind() -> bool {
    // SAFETY: This only reads the state of two keys.
    unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 && GetKeyState(VK_SHIFT.0 as i32) >= 0 }
}

// Leave text editing, clipboard shortcuts and page input with the browser.
fn browser_shortcut(key: VIRTUAL_KEY, mut modifiers: Modifiers) -> Option<Keystroke> {
    let held = (modifiers.control, modifiers.alt, modifiers.shift);
    let key = match (held.0, held.1, held.2, key) {
        (true, false, false, VK_L) => "l",
        (true, false, _, VK_R) => "r",
        (true, false, false, VK_T) => "t",
        (true, false, false, VK_H) => "h",
        (true, false, false, VK_D) => "d",
        (true, false, true, VK_A) => "a",
        (true, true, false, VK_OEM_2) => "/",
        (_, false, false, VK_F5) => "f5",
        (false, false, _, VK_F3) => "f3",
        (false, false, false, VK_F12) => "f12",
        (true, false, false, VK_OEM_PLUS | VK_ADD) => "=",
        (true, false, false, VK_OEM_MINUS | VK_SUBTRACT) => "-",
        // GPUI reports a shifted symbol without Shift.
        (true, false, true, VK_OEM_PLUS) => {
            modifiers.shift = false;
            "+"
        }
        (true, false, true, VK_OEM_MINUS) => {
            modifiers.shift = false;
            "_"
        }
        // Only a page can tell this key from the 0 above the letters.
        (true, false, false, VK_NUMPAD0) => "numpad0",
        (false, true, false, VK_LEFT) => "left",
        (false, true, false, VK_RIGHT) => "right",
        _ => return None,
    };
    Some(Keystroke {
        key: key.into(),
        modifiers,
        key_char: None,
    })
}

fn find_shortcut(key: VIRTUAL_KEY, modifiers: Modifiers, open: Option<bool>) -> Option<Keystroke> {
    let open = open?;
    let key = match key {
        VK_F if modifiers == Modifiers::control() => "f",
        VK_ESCAPE if open && !modifiers.modified() => "escape",
        _ => return None,
    };
    Some(Keystroke {
        key: key.into(),
        modifiers,
        key_char: None,
    })
}

fn shortcut(key: VIRTUAL_KEY, modifiers: Modifiers, history: bool) -> Option<Keystroke> {
    let key = match (modifiers.control, modifiers.alt, modifiers.shift, key) {
        (false, false, false, VK_F1) => "f1",
        (true, false, _, VK_TAB) => "tab",
        (true, false, _, VK_P) => "p",
        (true, false, _, VK_S) => "s",
        (true, false, _, VK_Z) if history => "z",
        (true, false, false, VK_Y) if history => "y",
        (true, false, false, VK_W) => "w",
        (true, false, true, VK_T) => "t",
        (true, _, false, VK_B) => "b",
        (true, false, false, VK_J) => "j",
        (true, false, false, VK_1) => "1",
        (true, false, false, VK_2) => "2",
        (true, false, true, VK_X) => "x",
        (true, false, true, VK_E) => "e",
        (true, false, true, VK_F) => "f",
        (true, false, false, VK_OEM_3) => "`",
        // GPUI reports a shifted symbol without Shift.
        (true, false, true, VK_OEM_3) => {
            return Some(Keystroke {
                key: "~".into(),
                modifiers: Modifiers {
                    shift: false,
                    ..modifiers
                },
                key_char: None,
            });
        }
        _ => return None,
    };
    Some(Keystroke {
        key: key.into(),
        modifiers,
        key_char: None,
    })
}

/// Whether a button of the mouse is down, also over a page.
fn clicks() -> bool {
    // SAFETY: Reads the state of the keys.
    let down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) } < 0;
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(down)
}

fn pdf_shortcut(key: VIRTUAL_KEY, modifiers: Modifiers) -> Option<Keystroke> {
    let key = match (modifiers.control, modifiers.alt, modifiers.shift, key) {
        (true, false, false, VK_F) => "f",
        (false, false, _, VK_F3) => "f3",
        _ => return None,
    };
    Some(Keystroke {
        key: key.into(),
        modifiers,
        key_char: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_that_find_text_in_a_pdf_file_are_known() {
        for (key, chord) in [(VK_F, "ctrl-f"), (VK_F3, "f3"), (VK_F3, "shift-f3")] {
            let expected = Keystroke::parse(chord).unwrap();
            assert_eq!(pdf_shortcut(key, expected.modifiers), Some(expected));
        }
        assert_eq!(pdf_shortcut(VK_F, Modifiers::default()), None);
    }

    #[test]
    fn address_and_history_shortcuts_are_limited_to_integrated_browsers() {
        for (key, chord) in [
            (VK_L, "ctrl-l"),
            (VK_R, "ctrl-r"),
            (VK_LEFT, "alt-left"),
            (VK_RIGHT, "alt-right"),
            (VK_R, "ctrl-shift-r"),
            (VK_T, "ctrl-t"),
            (VK_H, "ctrl-h"),
            (VK_D, "ctrl-d"),
            (VK_A, "ctrl-shift-a"),
            (VK_OEM_2, "ctrl-alt-/"),
            (VK_F5, "f5"),
            (VK_F5, "ctrl-f5"),
            (VK_F3, "shift-f3"),
            (VK_F12, "f12"),
            (VK_ADD, "ctrl-="),
            (VK_OEM_MINUS, "ctrl--"),
            (VK_NUMPAD0, "ctrl-numpad0"),
        ] {
            let expected = Keystroke::parse(chord).unwrap();
            assert!(shortcut(key, expected.modifiers, false).is_none());
            assert_eq!(browser_shortcut(key, expected.modifiers), Some(expected));
        }
    }

    #[test]
    fn browser_keeps_input_while_workbench_receives_navigation() {
        for (key, chord) in [
            (VK_F1, "f1"),
            (VK_P, "ctrl-shift-p"),
            (VK_W, "ctrl-w"),
            (VK_T, "ctrl-shift-t"),
            (VK_B, "ctrl-alt-b"),
            (VK_TAB, "ctrl-shift-tab"),
            (VK_2, "ctrl-2"),
        ] {
            let expected = Keystroke::parse(chord).unwrap();
            assert_eq!(shortcut(key, expected.modifiers, false), Some(expected));
        }
        for key in [VK_C, VK_V, VK_X, VK_A, VK_Z, VK_Y] {
            assert!(shortcut(key, Modifiers::control(), false).is_none());
        }
        for key in [VK_P, VK_S, VK_TAB, VK_W, VK_DELETE] {
            assert!(shortcut(key, Modifiers::default(), true).is_none());
        }
    }

    #[test]
    fn a_page_gives_the_keys_of_find_away_while_they_do_something() {
        let find = |key, held, open| find_shortcut(key, held, open).map(|key| key.key);
        let ctrl = Modifiers::control();
        assert_eq!(find(VK_F, ctrl, None), None);
        assert_eq!(find(VK_F, ctrl, Some(false)).as_deref(), Some("f"));
        assert_eq!(find(VK_ESCAPE, Modifiers::default(), Some(false)), None);
        let open = find(VK_ESCAPE, Modifiers::default(), Some(true));
        assert_eq!(open.as_deref(), Some("escape"));
        assert_eq!(find(VK_RETURN, Modifiers::default(), Some(true)), None);
    }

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

    #[test]
    fn custom_editor_reserves_undo_and_redo_only() {
        for (key, chord) in [(VK_Z, "ctrl-z"), (VK_Z, "ctrl-shift-z"), (VK_Y, "ctrl-y")] {
            let expected = Keystroke::parse(chord).unwrap();
            assert!(shortcut(key, expected.modifiers, false).is_none());
            assert_eq!(shortcut(key, expected.modifiers, true), Some(expected));
        }
        assert!(shortcut(VK_V, Modifiers::control(), true).is_none());
    }
}
