//! Windows calls the source and the target of a drag on the main thread, while
//! it waits in a loop of its own. That one starts from a timer: a task of the
//! app would hold up all others until the button is up.
use super::*;
use crate::webview::handle;
use ::windows::{
    Win32::{
        Foundation::{
            DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, GlobalFree, HGLOBAL,
            HWND, LPARAM, POINT, POINTL, RECT, S_OK,
        },
        Graphics::Gdi::{ClientToScreen, ScreenToClient},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, DVASPECT_CONTENT, FORMATETC,
                IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
            },
            DataExchange::RegisterClipboardFormatW,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{
                CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK,
                DROPEFFECT_NONE, IDropSource, IDropSource_Impl, IDropTarget, IDropTarget_Impl,
                RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON, MODIFIERKEYS_FLAGS},
            Threading::{GetCurrentProcessId, GetCurrentThreadId},
        },
        UI::{
            Input::KeyboardAndMouse::{GetKeyState, SetCapture, VK_LBUTTON},
            Shell::{
                BHID_DataObject, CLSID_DragDropHelper, Common::ITEMIDLIST, DragQueryFileW, HDROP,
                IDropTargetHelper, SHCreateDataObject, SHCreateShellItemArrayFromIDLists,
                SHDoDragDrop, SHParseDisplayName,
            },
            WindowsAndMessaging::{
                EnumThreadWindows, GA_ROOT, GetAncestor, GetClassNameW, GetCursorPos,
                GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, KillTimer, SetTimer,
                WindowFromPoint,
            },
        },
    },
    core::{BOOL, HRESULT, HSTRING, PCWSTR, Ref, implement, w},
};
use anyhow::{Result, ensure};
use gpui::{
    AnyWindowHandle, AsyncApp, ExternalPaths, FileDropEvent, MouseButton, MouseUpEvent,
    PlatformInput, point, px,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use view::pointer;

/// No editor takes a larger text.
const LARGEST: usize = 64 * 1024 * 1024;

fn kind(format: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: format,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn named(name: PCWSTR) -> u16 {
    // SAFETY: the name ends with a zero. Numbers of formats have 16 bits.
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

fn has(data: &IDataObject, format: u16) -> bool {
    // SAFETY: the description lives as long as the call.
    unsafe { data.QueryGetData(&kind(format)) == S_OK }
}

/// Look at what a drag has in this format.
fn with<T>(data: &IDataObject, format: u16, read: impl FnOnce(HGLOBAL) -> Option<T>) -> Option<T> {
    // SAFETY: the memory belongs to the medium, which is released after the
    // last look at it.
    unsafe {
        let mut medium = data.GetData(&kind(format)).ok()?;
        let found = match medium.tymed == TYMED_HGLOBAL.0 as u32 {
            true => read(medium.u.hGlobal),
            false => None,
        };
        ReleaseStgMedium(&mut medium);
        found
    }
}

fn bytes(data: &IDataObject, format: u16) -> Option<Vec<u8>> {
    with(data, format, |memory| {
        // SAFETY: the memory has this size, and is locked for the copy.
        unsafe {
            let size = GlobalSize(memory);
            let start = GlobalLock(memory).cast::<u8>();
            if start.is_null() {
                return None;
            }
            let copy = (size <= LARGEST).then(|| std::slice::from_raw_parts(start, size).to_vec());
            let _ = GlobalUnlock(memory);
            copy
        }
    })
}

/// Text of Windows ends at a zero.
fn wide(bytes: &[u8]) -> String {
    let (pairs, _) = bytes.as_chunks::<2>();
    let letters = pairs.iter().map(|pair| u16::from_le_bytes(*pair));
    let letters: Vec<_> = letters.take_while(|letter| *letter != 0).collect();
    String::from_utf16_lossy(&letters)
}

/// The part of a page that was selected. The lines in front of it say where
/// that is.
fn selected(page: &[u8]) -> Option<String> {
    let place = |name: &str| {
        let from = page
            .windows(name.len())
            .position(|at| at == name.as_bytes())?
            + name.len();
        let digits = page[from..].iter().take_while(|at| at.is_ascii_digit());
        let digits: String = digits.map(|at| char::from(*at)).collect();
        digits.parse::<usize>().ok()
    };
    let part = page.get(place("StartFragment:")?..place("EndFragment:")?)?;
    Some(String::from_utf8_lossy(part).into_owned()).filter(|part| !part.is_empty())
}

fn files(data: &IDataObject) -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt as _;
    let found = with(data, CF_HDROP.0, |memory| {
        let list = HDROP(memory.0);
        // SAFETY: the list stays until its medium is released, and Windows says
        // how long each name is.
        let count = unsafe { DragQueryFileW(list, u32::MAX, None) };
        let names = (0..count).map(|ix| {
            let length = unsafe { DragQueryFileW(list, ix, None) } as usize;
            let mut name = vec![0; length + 1];
            let length = unsafe { DragQueryFileW(list, ix, Some(&mut name)) } as usize;
            PathBuf::from(std::ffi::OsString::from_wide(&name[..length]))
        });
        Some(names.collect())
    });
    found.unwrap_or_default()
}

fn texts(data: &IDataObject) -> Option<Texts> {
    let plain = wide(&bytes(data, CF_UNICODETEXT.0)?);
    let page = bytes(data, named(w!("HTML Format")));
    let link = bytes(data, named(w!("UniformResourceLocatorW")));
    Some(Texts {
        plain: plain.replace("\r\n", "\n"),
        page: page.and_then(|page| selected(&page)),
        link: link.map(|link| wide(&link)).filter(|link| !link.is_empty()),
    })
}

/// The names that the shell has for some files.
struct Items(Vec<*const ITEMIDLIST>);

impl Items {
    fn of(paths: &[PathBuf]) -> Self {
        let find = |path: &PathBuf| {
            let name = HSTRING::from(dunce::simplified(path));
            let mut item = std::ptr::null_mut();
            // SAFETY: the name lives as long as the call, which writes one
            // address. This type frees it.
            unsafe { SHParseDisplayName(&name, None, &mut item, 0, None) }.ok()?;
            Some(item.cast_const())
        };
        Self(paths.iter().filter_map(find).collect())
    }
}

impl Drop for Items {
    fn drop(&mut self) {
        for item in &self.0 {
            // SAFETY: the shell gave us each of them once.
            unsafe { CoTaskMemFree(Some(item.cast())) };
        }
    }
}

fn data_of(load: &Load) -> Result<IDataObject> {
    match load {
        Load::Files(paths) => {
            let items = Items::of(paths);
            ensure!(!items.0.is_empty(), "Windows doesn't find these files.");
            // SAFETY: the names live until the end of this block.
            unsafe {
                let files = SHCreateShellItemArrayFromIDLists(&items.0)?;
                Ok(files.BindToHandler(None, &BHID_DataObject)?)
            }
        }
        Load::Text(text) => {
            let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
            let text = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes);
            let text: Vec<_> = text.collect();
            // SAFETY: the shell keeps formats that it doesn't know as they are.
            let data: IDataObject = unsafe { SHCreateDataObject(None, None, None) }?;
            put(&data, CF_UNICODETEXT.0, &text)?;
            Ok(data)
        }
    }
}

fn put(data: &IDataObject, format: u16, bytes: &[u8]) -> Result<()> {
    // SAFETY: the memory is as large as what is copied to it, and belongs to
    // the data as soon as that took it.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let place = GlobalLock(memory).cast::<u8>();
        if place.is_null() {
            let _ = GlobalFree(Some(memory));
            anyhow::bail!("There is no memory for the text.");
        }
        place.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        let _ = GlobalUnlock(memory);
        let medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: memory },
            pUnkForRelease: Default::default(),
        };
        if let Err(error) = data.SetData(&kind(format), &medium, true) {
            let _ = GlobalFree(Some(memory));
            return Err(error.into());
        }
    }
    Ok(())
}

/// The window below a place of the screen, with all that is in it.
fn window_at(spot: POINT) -> HWND {
    // SAFETY: both calls only read, and take any place and window.
    unsafe { GetAncestor(WindowFromPoint(spot), GA_ROOT) }
}

fn is_ours(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: the call writes one number, and takes any window.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    // SAFETY: this only reads.
    process == unsafe { GetCurrentProcessId() }
}

/// Whether a window of the app has this place, even if another one covers it.
fn is_above_ours(at: Point<Pixels>, w: &Window) -> bool {
    unsafe extern "system" fn look(window: HWND, place: LPARAM) -> BOOL {
        // SAFETY: `is_above_ours` lends its place until all windows are seen.
        let place = unsafe { &mut *(place.0 as *mut (POINT, bool)) };
        let mut area = RECT::default();
        // SAFETY: both calls only read, and take any window.
        let shows = unsafe {
            IsWindowVisible(window).as_bool() && GetWindowRect(window, &mut area).is_ok()
        };
        let POINT { x, y } = place.0;
        let inside = (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y);
        place.1 |= shows && inside;
        true.into()
    }
    let Some(id) = handle(w) else { return false };
    let scale = w.scale_factor();
    let [x, y] = [at.x, at.y].map(|side| (f32::from(side) * scale) as i32);
    let mut place = (POINT { x, y }, false);
    // SAFETY: the window is alive, and the place outlives both calls.
    unsafe {
        let _ = ClientToScreen(id, &mut place.0);
        let all = LPARAM(&raw mut place as isize);
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(look), all);
    }
    place.1
}

/// The desktop, which takes files but no text.
fn is_desktop(window: HWND) -> bool {
    let mut name = [0; 16];
    // SAFETY: Windows gets the length of the buffer.
    let length = unsafe { GetClassNameW(window, &mut name) } as usize;
    let name = String::from_utf16_lossy(&name[..length]);
    matches!(&*name, "Progman" | "WorkerW")
}

fn pointer() -> POINT {
    let mut spot = POINT::default();
    // SAFETY: the call writes one place.
    let _ = unsafe { GetCursorPos(&mut spot) };
    spot
}

#[implement(IDropSource)]
struct Source {
    /// The pointer came back to a window of the app.
    back: Rc<Cell<bool>>,
}

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() || keys.contains(MK_RBUTTON) || keys.contains(MK_MBUTTON) {
            return DRAGDROP_S_CANCEL;
        }
        if is_ours(window_at(pointer())) {
            self.back.set(true);
            return DRAGDROP_S_CANCEL;
        }
        match keys.contains(MK_LBUTTON) {
            true => S_OK,
            false => DRAGDROP_S_DROP,
        }
    }

    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// A drag that is about to leave the app.
struct Out {
    load: Load,
    window: AnyWindowHandle,
    id: HWND,
    cx: AsyncApp,
}

thread_local! {
    static OUT: RefCell<Option<Out>> = RefCell::default();
    static IS_OUT: Cell<bool> = const { Cell::new(false) };
}

pub(in crate::workbench) fn is_out() -> bool {
    IS_OUT.get()
}

/// The app hears nothing of the mouse while a drag is out.
pub(in crate::workbench) fn is_stale() -> bool {
    false
}

/// The pointer is at this place of the window with something. If that is behind
/// the last window of the app, it goes on as a drag of Windows.
pub(in crate::workbench) fn leave(
    at: Point<Pixels>,
    w: &Window,
    cx: &gpui::App,
    load: impl FnOnce() -> Option<Load>,
) {
    if IS_OUT.get() {
        return;
    }
    let below = match services::smoke_test() {
        // The windows of the checks are behind all others.
        true => {
            if view::tab_drag::is_inside(at, w) || is_above_ours(at, w) {
                return;
            }
            None
        }
        false => Some(window_at(pointer())),
    };
    if below.is_some_and(is_ours) {
        return;
    }
    let (Some(id), Some(load)) = (handle(w), load()) else {
        return;
    };
    if matches!(load, Load::Text(_)) && below.is_some_and(is_desktop) {
        return;
    }
    let out = Out {
        load,
        window: w.window_handle(),
        id,
        cx: cx.to_async(),
    };
    OUT.set(Some(out));
    // SAFETY: the timer belongs to this thread, and `begin` ends it.
    let timer = unsafe { SetTimer(None, 0, 0, Some(begin)) };
    IS_OUT.set(timer != 0);
}

unsafe extern "system" fn begin(_: HWND, _: u32, timer: usize, _: u32) {
    // SAFETY: Windows tells the number of the timer.
    let _ = unsafe { KillTimer(None, timer) };
    if let Some(out) = OUT.take() {
        out.run();
    }
    IS_OUT.set(false);
}

impl Out {
    fn run(mut self) {
        // SAFETY: this only reads.
        let is_down = || unsafe { GetKeyState(VK_LBUTTON.0.into()) } < 0;
        // The window hears itself of a button that is up by now.
        if !services::smoke_test() && !is_down() {
            return;
        }
        #[cfg(feature = "smoke")]
        check::note(&self.load);
        let back = Rc::new(Cell::new(false));
        let source: IDropSource = Source { back: back.clone() }.into();
        let effects = DROPEFFECT_COPY | DROPEFFECT_LINK;
        let done = data_of(&self.load).and_then(|data| {
            // Windows waits for the real pointer, which isn't the checks'.
            if services::smoke_test() {
                return Ok(Default::default());
            }
            // SAFETY: the window, the data and the source live until the call
            // ends. The app isn't being updated now, so its windows can draw.
            Ok(unsafe { SHDoDragDrop(Some(self.id), &data, &source, effects) }?)
        });
        if let Err(error) = done {
            eprintln!("Windows did not take what was dragged. {error:#}");
        }
        let _ = self.window.update(&mut self.cx, |_, w, cx| {
            if back.get() && is_down() {
                // The drag goes on in the app.
                // SAFETY: the window is alive, and on this thread.
                unsafe { SetCapture(self.id) };
                return;
            }
            // The window has missed that the button is up.
            let nowhere = point(px(-1e5), px(-1e5));
            let at = match back.get() {
                true => place_in(self.id, pointer(), w).unwrap_or(nowhere),
                false => nowhere,
            };
            let event = MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: w.modifiers(),
                click_count: 1,
            };
            w.dispatch_event(PlatformInput::MouseUp(event), cx);
        });
    }
}

fn place_in(id: HWND, mut spot: POINT, w: &Window) -> Option<Point<Pixels>> {
    let scale = w.scale_factor();
    // SAFETY: the window is alive, and the call writes one place.
    let done = unsafe { ScreenToClient(id, &mut spot) };
    let at = point(px(spot.x as f32 / scale), px(spot.y as f32 / scale));
    done.as_bool().then_some(at)
}

#[derive(Clone, Copy, PartialEq)]
enum Over {
    Nothing,
    Files,
    Text,
}

/// A window that takes files as GPUI does, and also text.
#[implement(IDropTarget)]
struct Target {
    window: AnyWindowHandle,
    id: HWND,
    cx: AsyncApp,
    /// Draws the picture below the pointer.
    helper: Option<IDropTargetHelper>,
    over: Cell<Over>,
}

/// Take what is dragged into a window of the app.
pub(in crate::workbench) fn watch(w: &Window, cx: &gpui::App) {
    let Some(id) = handle(w) else {
        return;
    };
    // SAFETY: GPUI has started OLE on this thread. The class belongs to Windows.
    let helper = unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) };
    let target: IDropTarget = Target {
        window: w.window_handle(),
        id,
        cx: cx.to_async(),
        helper: helper.ok(),
        over: Cell::new(Over::Nothing),
    }
    .into();
    // SAFETY: the window is alive. The target of GPUI only knows files. It
    // revokes ours before the window goes away.
    let done = unsafe {
        let _ = RevokeDragDrop(id);
        RegisterDragDrop(id, &target)
    };
    if let Err(error) = done {
        eprintln!("This window takes nothing from other programs. {error}");
    }
    #[cfg(feature = "smoke")]
    check::keep(w.window_handle(), target);
}

impl Target {
    fn tell<R>(
        &self,
        spot: &POINTL,
        run: impl FnOnce(Point<Pixels>, &mut Window, &mut gpui::App) -> R,
    ) -> Option<R> {
        let spot = POINT {
            x: spot.x,
            y: spot.y,
        };
        let mut cx = self.cx.clone();
        let done = self.window.update(&mut cx, |_, w, cx| {
            let at = place_in(self.id, spot, w)?;
            Some(run(at, w, cx))
        });
        done.ok().flatten()
    }

    fn send(&self, spot: &POINTL, event: impl FnOnce(Point<Pixels>) -> FileDropEvent) {
        self.tell(spot, |at, w, cx| {
            w.dispatch_event(PlatformInput::FileDrop(event(at)), cx);
        });
    }

    /// Says what a drop would do. The other program allows some of it.
    fn answer(&self, takes: bool, effect: *mut DROPEFFECT) -> DROPEFFECT {
        // SAFETY: Windows gives the address of a number.
        let effect = unsafe { &mut *effect };
        let possible = [DROPEFFECT_COPY, DROPEFFECT_LINK];
        let first = possible.into_iter().find(|one| effect.contains(*one));
        *effect = first.filter(|_| takes).unwrap_or(DROPEFFECT_NONE);
        *effect
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        spot: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> ::windows::core::Result<()> {
        let data = data.ok()?;
        let over = match () {
            () if has(data, CF_HDROP.0) => Over::Files,
            () if has(data, CF_UNICODETEXT.0) => Over::Text,
            () => Over::Nothing,
        };
        self.over.set(over);
        let takes = match over {
            Over::Files => {
                let paths = ExternalPaths(files(data).into());
                self.send(spot, |position| FileDropEvent::Entered { position, paths });
                true
            }
            Over::Text => self.tell(spot, pointer::hover) == Some(true),
            Over::Nothing => false,
        };
        let effect = self.answer(takes, effect);
        if let Some(helper) = &self.helper {
            let spot = POINT {
                x: spot.x,
                y: spot.y,
            };
            // SAFETY: the window and the data live until the call ends.
            let _ = unsafe { helper.DragEnter(self.id, data, &spot, effect) };
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        spot: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> ::windows::core::Result<()> {
        let takes = match self.over.get() {
            Over::Files => {
                self.send(spot, |position| FileDropEvent::Pending { position });
                true
            }
            Over::Text => self.tell(spot, pointer::hover) == Some(true),
            Over::Nothing => false,
        };
        let effect = self.answer(takes, effect);
        if let Some(helper) = &self.helper {
            let spot = POINT {
                x: spot.x,
                y: spot.y,
            };
            // SAFETY: the place lives until the call ends.
            let _ = unsafe { helper.DragOver(&spot, effect) };
        }
        Ok(())
    }

    fn DragLeave(&self) -> ::windows::core::Result<()> {
        match self.over.replace(Over::Nothing) {
            Over::Files => self.send(&POINTL::default(), |_| FileDropEvent::Exited),
            Over::Text => {
                self.tell(&POINTL::default(), |_, _, cx| pointer::forget(cx));
            }
            Over::Nothing => {}
        }
        if let Some(helper) = &self.helper {
            // SAFETY: nothing is passed on.
            let _ = unsafe { helper.DragLeave() };
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        spot: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> ::windows::core::Result<()> {
        let data = data.ok()?;
        let takes = match self.over.replace(Over::Nothing) {
            Over::Files => {
                self.send(spot, |position| FileDropEvent::Submit { position });
                true
            }
            Over::Text => {
                let took = self.tell(spot, |at, w, cx| {
                    let takes = pointer::hover(at, w, cx);
                    match texts(data).filter(|texts| takes && !texts.plain.is_empty()) {
                        Some(texts) => pointer::settle(texts, cx),
                        None => {
                            pointer::forget(cx);
                            false
                        }
                    }
                });
                took == Some(true)
            }
            Over::Nothing => false,
        };
        let effect = self.answer(takes, effect);
        if let Some(helper) = &self.helper {
            let spot = POINT {
                x: spot.x,
                y: spot.y,
            };
            // SAFETY: the data and the place live until the call ends.
            let _ = unsafe { helper.Drop(data, &spot, effect) };
        }
        Ok(())
    }
}

/// The checks play the other program. They never move the real pointer.
#[cfg(feature = "smoke")]
pub(in crate::workbench) mod check {
    use super::*;
    use ::windows::Win32::Graphics::Gdi::ClientToScreen;

    thread_local! {
        static TARGETS: RefCell<Vec<(AnyWindowHandle, IDropTarget)>> = RefCell::default();
        static LAST: RefCell<Option<Load>> = RefCell::default();
    }

    pub(super) fn keep(window: AnyWindowHandle, target: IDropTarget) {
        if services::smoke_test() {
            TARGETS.with_borrow_mut(|all| all.push((window, target)));
        }
    }

    pub(super) fn note(load: &Load) {
        LAST.set(Some(load.clone()));
    }

    /// What has left the app since the last question.
    pub fn left() -> Option<Load> {
        LAST.take()
    }

    pub fn is_out() -> bool {
        IS_OUT.get()
    }

    /// Something that comes from another program.
    pub struct Guest {
        data: IDataObject,
        target: IDropTarget,
        id: HWND,
        scale: f32,
    }

    impl Guest {
        pub fn new(load: &Load, window: AnyWindowHandle, cx: &mut AsyncApp) -> Self {
            let target = TARGETS.with_borrow(|all| {
                let mut all = all.iter();
                let (_, target) = all.find(|(one, _)| *one == window).unwrap();
                target.clone()
            });
            let look = window.update(cx, |_, w, _| (handle(w).unwrap(), w.scale_factor()));
            let (id, scale) = look.unwrap();
            Self {
                data: data_of(load).unwrap(),
                target,
                id,
                scale,
            }
        }

        /// Text of a browser, with the page or the address that it is from.
        pub fn with(self, page: Option<&str>, link: Option<&str>) -> Self {
            if let Some(page) = page {
                // The lines in front say where the page begins and ends.
                let end = 64 + page.len();
                let front = format!("Version:0.9\r\nStartFragment:64\r\nEndFragment:{end}\r\n");
                let page = format!("{front:<64}{page}");
                put(&self.data, named(w!("HTML Format")), page.as_bytes()).unwrap();
            }
            if let Some(link) = link {
                let link = link.encode_utf16().chain([0]).flat_map(u16::to_le_bytes);
                let link: Vec<_> = link.collect();
                put(&self.data, named(w!("UniformResourceLocatorW")), &link).unwrap();
            }
            self
        }

        fn spot(&self, at: Point<Pixels>) -> POINTL {
            let mut spot = POINT {
                x: (f32::from(at.x) * self.scale).round() as i32,
                y: (f32::from(at.y) * self.scale).round() as i32,
            };
            assert!(unsafe { ClientToScreen(self.id, &mut spot) }.as_bool());
            POINTL {
                x: spot.x,
                y: spot.y,
            }
        }

        /// Whether the window would take it here.
        pub fn enter(&self, at: Point<Pixels>) -> bool {
            let mut effect = DROPEFFECT_COPY;
            let spot = self.spot(at);
            unsafe { (self.target).DragEnter(&self.data, MK_LBUTTON, spot, &mut effect) }.unwrap();
            effect == DROPEFFECT_COPY
        }

        pub fn over(&self, at: Point<Pixels>) -> bool {
            let mut effect = DROPEFFECT_COPY;
            unsafe { (self.target).DragOver(MK_LBUTTON, self.spot(at), &mut effect) }.unwrap();
            effect == DROPEFFECT_COPY
        }

        pub fn leave(&self) {
            unsafe { self.target.DragLeave() }.unwrap();
        }

        pub fn drop(&self, at: Point<Pixels>) -> bool {
            let mut effect = DROPEFFECT_COPY;
            let spot = self.spot(at);
            unsafe { (self.target).Drop(&self.data, MODIFIERKEYS_FLAGS(0), spot, &mut effect) }
                .unwrap();
            effect == DROPEFFECT_COPY
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
    use std::fs;

    fn with_ole(run: impl FnOnce()) {
        // SAFETY: each test has a thread of its own.
        unsafe { OleInitialize(None) }.unwrap();
        run();
        unsafe { OleUninitialize() };
    }

    #[test]
    fn a_page_says_which_part_was_selected() {
        let page = "Version:0.9\r\nStartHTML:71\r\nEndHTML:140\r\n\
            StartFragment:0000000100\r\nEndFragment:0000000109\r\n";
        let page = format!("{page:<100}<b>\u{e9}</b>...");
        assert_eq!(selected(page.as_bytes()).as_deref(), Some("<b>\u{e9}</b>"));
        assert_eq!(selected(b"StartFragment:900\r\nEndFragment:902"), None);
        assert_eq!(selected(b"<b>no numbers</b>"), None);
    }

    #[test]
    fn text_comes_out_of_a_drag_as_it_went_in() {
        with_ole(|| {
            let text = "one \u{1f408}\ntwo\n";
            let data = data_of(&Load::Text(text.into())).unwrap();
            assert!(!has(&data, CF_HDROP.0));
            // Other programs get the line ends of Windows.
            let raw = wide(&bytes(&data, CF_UNICODETEXT.0).unwrap());
            assert_eq!(raw, "one \u{1f408}\r\ntwo\r\n");
            put(&data, named(w!("UniformResourceLocatorW")), b"h\0:\0\0\0").unwrap();
            let texts = texts(&data).unwrap();
            assert_eq!(texts.plain, text);
            assert_eq!(texts.link.as_deref(), Some("h:"));
            assert_eq!(texts.page, None);
        });
    }

    #[test]
    fn files_of_several_folders_go_in_one_drag() {
        with_ole(|| {
            let folder = tempfile::tempdir().unwrap();
            let folder = dunce::canonicalize(folder.path()).unwrap();
            let deep = folder.join("deep \u{e9}");
            fs::create_dir_all(&deep).unwrap();
            let paths = vec![folder.join("a.txt"), deep.join("b.txt"), deep.clone()];
            for path in &paths[..2] {
                fs::write(path, "x").unwrap();
            }
            let data = data_of(&Load::Files(paths.clone())).unwrap();
            assert!(has(&data, CF_HDROP.0));
            assert_eq!(files(&data), paths);
            // One that is gone by now stays behind.
            let some = vec![folder.join("gone.txt"), paths[0].clone()];
            assert_eq!(files(&data_of(&Load::Files(some)).unwrap()), paths[..1]);
            assert!(data_of(&Load::Files(vec![folder.join("gone.txt")])).is_err());
        });
    }
}
