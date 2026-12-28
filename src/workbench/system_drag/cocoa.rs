//! Text between the app and other programs on macOS. Files are the work of the
//! windows of GPUI there. Their views learn to take text here, and give each
//! drag with files back to the window.
use super::*;
use crate::workbench::frame::cocoa;
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, MouseButton, MouseMoveEvent, MouseUpEvent, PlatformInput,
    point, px,
};
use objc2::{
    AnyThread as _, MainThreadMarker, MainThreadOnly, define_class, ffi, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool, Imp, NSObject, NSObjectProtocol, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession,
    NSDraggingSource, NSEvent, NSEventModifierFlags, NSEventType, NSPasteboard,
    NSPasteboardTypeFileURL, NSPasteboardTypeHTML, NSPasteboardTypeString, NSPasteboardTypeURL,
    NSView, NSWindow, NSWorkspace,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, ns_string};
use objc2_uniform_type_identifiers::UTType;
use std::cell::{Cell, OnceCell, RefCell};
use view::pointer;

/// No editor takes a larger text.
const LARGEST: usize = 64 * 1024 * 1024;
/// How large the picture under the mouse is.
const PICTURE: f64 = 32.;

type Info = AnyObject;

/// A view that takes text.
struct Target {
    view: *const AnyObject,
    window: AnyWindowHandle,
    cx: AsyncApp,
}

/// What is over a view.
#[derive(Clone, Copy, Default, PartialEq)]
enum Over {
    #[default]
    Nothing,
    /// The window takes it.
    Files,
    Text,
    /// Text of this app has come back.
    Own,
}

/// Text that has left the app.
struct Out {
    source: Retained<Source>,
    window: AnyWindowHandle,
    cx: AsyncApp,
    /// Where on the screen it was dropped, if that is in the app.
    dropped: Option<NSPoint>,
}

thread_local! {
    /// AppKit can still have it when a drag is over.
    static SOURCE: OnceCell<Retained<Source>> = const { OnceCell::new() };
    static TARGETS: RefCell<Vec<Target>> = RefCell::default();
    static OVER: Cell<(usize, Over)> = const { Cell::new((0, Over::Nothing)) };
    static OUT: RefCell<Option<Out>> = RefCell::default();
    /// This module is telling the window where the mouse is.
    static TELLS: Cell<bool> = const { Cell::new(false) };
}

pub(in crate::workbench) fn is_out() -> bool {
    OUT.with_borrow(Option::is_some)
}

/// While text is out, GPUI repeats the last place of the mouse that it knows.
pub(in crate::workbench) fn is_stale() -> bool {
    is_out() && !TELLS.get()
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CodeGpuiTextSource"]
    struct Source;

    unsafe impl NSObjectProtocol for Source {}

    unsafe impl NSDraggingSource for Source {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn allows(&self, _: &NSDraggingSession, context: NSDraggingContext) -> NSDragOperation {
            match context {
                NSDraggingContext::WithinApplication => {
                    NSDragOperation::Copy | NSDragOperation::Move
                }
                _ => NSDragOperation::Copy,
            }
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _: &NSDraggingSession, _: NSPoint, _: NSDragOperation) {
            end();
        }
    }
);

impl Source {
    fn get(main: MainThreadMarker) -> Retained<Self> {
        // SAFETY: NSObject has this initializer.
        let new = || unsafe { msg_send![Self::alloc(main), init] };
        SOURCE.with(|source| source.get_or_init(new).clone())
    }
}

fn modifiers() -> Modifiers {
    let keys = NSEvent::modifierFlags_class();
    Modifiers {
        control: keys.contains(NSEventModifierFlags::Control),
        alt: keys.contains(NSEventModifierFlags::Option),
        shift: keys.contains(NSEventModifierFlags::Shift),
        platform: keys.contains(NSEventModifierFlags::Command),
        function: keys.contains(NSEventModifierFlags::Function),
    }
}

/// A place of an AppKit window as GPUI counts it, from the upper left corner
/// and with the zoom of the window.
fn place_in(view: &NSView, spot: NSPoint, w: &Window) -> Point<Pixels> {
    let spot = view.convertPoint_fromView(spot, None);
    let (size, shown) = (view.bounds().size, w.viewport_size());
    let y = match view.isFlipped() {
        true => spot.y,
        false => size.height - spot.y,
    };
    let part = |at: f64, of: f64, shown: Pixels| shown * (at / of.max(1.)) as f32;
    point(
        part(spot.x, size.width, shown.width),
        part(y, size.height, shown.height),
    )
}

/// Text at this place of the window leaves the app if no window of it is there.
/// It goes on as a drag of macOS.
pub(in crate::workbench) fn leave(
    at: Point<Pixels>,
    w: &Window,
    cx: &gpui::App,
    load: impl FnOnce() -> Option<Load>,
) {
    let Some(main) = MainThreadMarker::new().filter(|_| !is_out()) else {
        return;
    };
    let app = NSApplication::sharedApplication(main);
    let in_app = match services::smoke_test() {
        // The mouse of the checks is not the real one.
        true => view::tab_drag::is_inside(at, w),
        false => {
            let front = cocoa::window_below_mouse(main);
            app.windowWithWindowNumber(front).is_some()
        }
    };
    if in_app {
        return;
    }
    // GPUI takes files.
    let Some(Load::Text(text)) = load() else {
        return;
    };
    let out = Out {
        source: Source::get(main),
        window: w.window_handle(),
        cx: cx.to_async(),
        dropped: None,
    };
    #[cfg(feature = "smoke")]
    if services::smoke_test() {
        // macOS waits for the real mouse.
        check::note(Load::Text(text));
        OUT.set(Some(out));
        return check::end_soon(cx);
    }
    // Anything else than the event of a button makes AppKit stop the app.
    let event = app.currentEvent().filter(|event| {
        let kind = event.r#type();
        kind == NSEventType::LeftMouseDragged || kind == NSEventType::LeftMouseDown
    });
    let (Some(event), Some(view)) = (event, cocoa::view(w)) else {
        return;
    };
    if event.windowNumber() != view.window().map_or(0, |window| window.windowNumber()) {
        return;
    }
    let text = NSString::from_str(&text);
    let item = NSDraggingItem::initWithPasteboardWriter(
        NSDraggingItem::alloc(),
        ProtocolObject::from_ref(&*text),
    );
    let mouse = view.convertPoint_fromView(event.locationInWindow(), None);
    let corner = NSPoint::new(mouse.x - PICTURE / 2., mouse.y - PICTURE / 2.);
    let frame = NSRect::new(corner, NSSize::new(PICTURE, PICTURE));
    let icon = UTType::typeWithFilenameExtension(ns_string!("txt"))
        .map(|kind| NSWorkspace::sharedWorkspace().iconForContentType(&kind));
    // SAFETY: AppKit takes a picture for this.
    unsafe { item.setDraggingFrame_contents(frame, icon.as_deref().map(AsRef::as_ref)) };
    let source = ProtocolObject::from_ref(&*out.source);
    let items = NSArray::from_retained_slice(&[item]);
    let session = view.beginDraggingSessionWithItems_event_source(&items, &event, source);
    // The text stays where it is anyway.
    session.setAnimatesToStartingPositionsOnCancelOrFail(false);
    OUT.set(Some(out));
}

/// Tell the window that the text is from where the mouse is, or that its button
/// is up.
fn tell_source(spot: Option<NSPoint>, is_up: bool) {
    let Some((window, mut cx)) =
        OUT.with_borrow(|out| out.as_ref().map(|out| (out.window, out.cx.clone())))
    else {
        return;
    };
    TELLS.set(true);
    let _ = window.update(&mut cx, |_, w, cx| {
        let place = spot.and_then(|spot| {
            let view = cocoa::view(w)?;
            let spot = view.window()?.convertPointFromScreen(spot);
            Some(place_in(&view, spot, w))
        });
        let position = place.unwrap_or(point(px(-1e5), px(-1e5)));
        let modifiers = modifiers();
        let event = match is_up {
            true => PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers,
                click_count: 1,
            }),
            false => PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                modifiers,
            }),
        };
        w.dispatch_event(event, cx);
    });
    TELLS.set(false);
}

/// The drag of macOS is over. The one of the app ends with it.
fn end() {
    let spot = OUT.with_borrow(|out| out.as_ref().and_then(|out| out.dropped));
    tell_source(spot, true);
    OUT.set(None);
}

/// Take text that is dragged into a window of the app.
pub(in crate::workbench) fn watch(w: &Window, cx: &gpui::App) {
    let Some(view) = cocoa::view(w) else {
        return;
    };
    let id: *const AnyObject = Retained::as_ptr(&view).cast();
    let windows = cx.windows();
    TARGETS.with_borrow_mut(|all| {
        all.retain(|one| one.view != id && windows.contains(&one.window));
        all.push(Target {
            view: id,
            window: w.window_handle(),
            cx: cx.to_async(),
        });
    });
    teach(view.class());
    // SAFETY: These names are there for as long as the app.
    let kinds = unsafe { [NSPasteboardTypeString, NSPasteboardTypeURL] };
    view.registerForDraggedTypes(&NSArray::from_slice(&kinds));
}

/// Give the views of GPUI the methods with which AppKit asks about a drag. It
/// only asks a view that has registered for something.
fn teach(class: &AnyClass) {
    type Asks = extern "C-unwind" fn(&AnyObject, Sel, &Info) -> NSDragOperation;
    type Tells = extern "C-unwind" fn(&AnyObject, Sel, &Info);
    type Drops = extern "C-unwind" fn(&AnyObject, Sel, &Info) -> Bool;
    let class = std::ptr::from_ref(class).cast_mut();
    let yes_or_no = if cfg!(target_arch = "aarch64") {
        c"B@:@"
    } else {
        c"c@:@"
    };
    // SAFETY: Each function takes and gives what AppKit expects of its name. A
    // class that has the method already keeps it.
    unsafe {
        let asks = |run: Asks| std::mem::transmute::<Asks, Imp>(run);
        let tells = |run: Tells| std::mem::transmute::<Tells, Imp>(run);
        let drops = std::mem::transmute::<Drops, Imp>(drops);
        for (name, run, kinds) in [
            (sel!(draggingEntered:), asks(enters), c"Q@:@"),
            (sel!(draggingUpdated:), asks(moves), c"Q@:@"),
            (sel!(draggingExited:), tells(exits), c"v@:@"),
            (sel!(performDragOperation:), drops, yes_or_no),
            (sel!(concludeDragOperation:), tells(concludes), c"v@:@"),
        ] {
            ffi::class_addMethod(class, name, run, kinds.as_ptr());
        }
    }
}

/// What AppKit tells about a drag.
struct Drag<'a> {
    view: &'a NSView,
    info: &'a Info,
}

impl<'a> Drag<'a> {
    fn new(view: &'a AnyObject, info: &'a Info) -> Self {
        // SAFETY: Only views have learned to call this.
        let view = unsafe { &*std::ptr::from_ref(view).cast::<NSView>() };
        Self { view, info }
    }

    fn board(&self) -> Retained<NSPasteboard> {
        // SAFETY: AppKit has this for each drag.
        unsafe { msg_send![self.info, draggingPasteboard] }
    }

    fn kind(&self) -> Over {
        // SAFETY: As above. Drags of other programs have no source.
        let source: Option<Retained<AnyObject>> = unsafe { msg_send![self.info, draggingSource] };
        let own = OUT.with_borrow(|out| {
            let own = out.as_ref().map(|out| Retained::as_ptr(&out.source).cast());
            own.is_some() && own == source.as_ref().map(Retained::as_ptr)
        });
        let board = self.board();
        let has = |kinds: &[&NSString]| {
            let kinds = NSArray::from_slice(kinds);
            board.availableTypeFromArray(&kinds).is_some()
        };
        // SAFETY: These names are there for as long as the app.
        let (files, texts) = unsafe {
            (
                [NSPasteboardTypeFileURL, ns_string!("NSFilenamesPboardType")],
                [NSPasteboardTypeString, NSPasteboardTypeURL],
            )
        };
        match () {
            () if own => Over::Own,
            () if has(&files) => Over::Files,
            () if has(&texts) => Over::Text,
            () => Over::Nothing,
        }
    }

    fn over(&self) -> Over {
        let (view, over) = OVER.get();
        match view == self.id() {
            true => over,
            false => Over::Nothing,
        }
    }

    fn id(&self) -> usize {
        std::ptr::from_ref(self.view).addr()
    }

    fn spot(&self) -> NSPoint {
        // SAFETY: AppKit has this for each drag. It is in the window.
        unsafe { msg_send![self.info, draggingLocation] }
    }

    fn on_screen(&self) -> Option<NSPoint> {
        Some(self.view.window()?.convertPointToScreen(self.spot()))
    }

    fn tell<R>(
        &self,
        run: impl FnOnce(Point<Pixels>, &mut Window, &mut gpui::App) -> R,
    ) -> Option<R> {
        let view: *const AnyObject = std::ptr::from_ref(self.view).cast();
        let (window, mut cx) = TARGETS.with_borrow(|all| {
            let target = all.iter().find(|one| one.view == view)?;
            Some((target.window, target.cx.clone()))
        })?;
        let done = window.update(&mut cx, |_, w, cx| {
            run(place_in(self.view, self.spot(), w), w, cx)
        });
        done.ok()
    }

    /// What a drop would do. The other program allows some of it.
    fn answer(&self, takes: bool) -> NSDragOperation {
        // SAFETY: AppKit has this for each drag.
        let allowed: NSDragOperation = unsafe { msg_send![self.info, draggingSourceOperationMask] };
        let possible = [
            NSDragOperation::Copy,
            NSDragOperation::Link,
            NSDragOperation::Generic,
        ];
        let first = possible.into_iter().find(|one| allowed.contains(*one));
        first.filter(|_| takes).unwrap_or(NSDragOperation::None)
    }

    fn look(&self) -> NSDragOperation {
        match self.over() {
            Over::Text => self.answer(self.tell(pointer::hover) == Some(true)),
            Over::Own => {
                tell_source(self.on_screen(), false);
                match modifiers().alt {
                    true => NSDragOperation::Copy,
                    false => NSDragOperation::Move,
                }
            }
            Over::Files | Over::Nothing => NSDragOperation::None,
        }
    }

    fn texts(&self) -> Option<Texts> {
        let board = self.board();
        let read = |kind: &NSString| {
            let text = board.stringForType(kind)?;
            (text.length() <= LARGEST)
                .then(|| text.to_string())
                .filter(|text| !text.is_empty())
        };
        // SAFETY: These names are there for as long as the app.
        let kinds = unsafe {
            [
                NSPasteboardTypeString,
                NSPasteboardTypeHTML,
                NSPasteboardTypeURL,
            ]
        };
        let [plain, page, link] = kinds.map(read);
        Some(Texts {
            plain: plain.or_else(|| link.clone())?.replace("\r\n", "\n"),
            page,
            link,
        })
    }

    /// The window of GPUI does all that has to do with files.
    fn window(&self) -> Option<Retained<NSWindow>> {
        self.view.window()
    }
}

extern "C-unwind" fn enters(view: &AnyObject, _: Sel, info: &Info) -> NSDragOperation {
    let drag = Drag::new(view, info);
    let over = drag.kind();
    OVER.set((drag.id(), over));
    match (over, drag.window()) {
        // SAFETY: The windows of GPUI have this method.
        (Over::Files, Some(window)) => unsafe { msg_send![&window, draggingEntered: info] },
        _ => drag.look(),
    }
}

extern "C-unwind" fn moves(view: &AnyObject, _: Sel, info: &Info) -> NSDragOperation {
    let drag = Drag::new(view, info);
    match (drag.over(), drag.window()) {
        // SAFETY: The windows of GPUI have this method.
        (Over::Files, Some(window)) => unsafe { msg_send![&window, draggingUpdated: info] },
        _ => drag.look(),
    }
}

extern "C-unwind" fn exits(view: &AnyObject, _: Sel, info: &Info) {
    let id = std::ptr::from_ref(view).addr();
    let (from, over) = OVER.get();
    if from != id {
        return;
    }
    OVER.set((0, Over::Nothing));
    let drag = Drag::new(view, info);
    match (over, drag.window()) {
        // SAFETY: The windows of GPUI have this method.
        (Over::Files, Some(window)) => unsafe { msg_send![&window, draggingExited: info] },
        (Over::Text, _) => {
            drag.tell(|_, _, cx| pointer::forget(cx));
        }
        (Over::Own, _) => tell_source(Some(NSEvent::mouseLocation()), false),
        _ => {}
    }
}

extern "C-unwind" fn drops(view: &AnyObject, _: Sel, info: &Info) -> Bool {
    let drag = Drag::new(view, info);
    let took = match (drag.over(), drag.window()) {
        // SAFETY: The windows of GPUI have this method.
        (Over::Files, Some(window)) => {
            return unsafe { msg_send![&window, performDragOperation: info] };
        }
        (Over::Text, _) => {
            let took = drag.tell(|at, w, cx| {
                let takes = pointer::hover(at, w, cx);
                match drag.texts().filter(|_| takes) {
                    Some(texts) => pointer::settle(texts, cx),
                    None => {
                        pointer::forget(cx);
                        false
                    }
                }
            });
            took == Some(true)
        }
        (Over::Own, _) => {
            // The source hears of the end next, and lets the text go there.
            let spot = drag.on_screen();
            OUT.with_borrow_mut(|out| {
                if let Some(out) = out {
                    out.dropped = spot;
                }
            });
            true
        }
        _ => false,
    };
    OVER.set((0, Over::Nothing));
    Bool::new(took)
}

extern "C-unwind" fn concludes(view: &AnyObject, _: Sel, info: &Info) {
    let drag = Drag::new(view, info);
    if let (Over::Files, Some(window)) = (drag.over(), drag.window()) {
        OVER.set((0, Over::Nothing));
        // SAFETY: The windows of GPUI have this method.
        unsafe { msg_send![&window, concludeDragOperation: info] }
    }
}

/// The checks play the other program. They never move the real pointer, and
/// use a pasteboard of their own.
#[cfg(feature = "smoke")]
pub(in crate::workbench) mod check {
    use super::*;
    use objc2::DefinedClass;

    thread_local! {
        static LAST: RefCell<Option<Load>> = RefCell::default();
        static STAYS: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn note(load: Load) {
        LAST.set(Some(load));
    }

    pub(super) fn end_soon(cx: &gpui::App) {
        if !STAYS.get() {
            cx.spawn(async |_| end()).detach();
        }
    }

    /// What has left the app since the last question.
    pub fn left() -> Option<Load> {
        LAST.take()
    }

    pub fn is_out() -> bool {
        super::is_out()
    }

    /// Text that leaves stays out until `end`.
    pub fn stay() {
        STAYS.set(true);
    }

    pub fn end() {
        STAYS.set(false);
        super::end();
    }

    struct Told {
        board: Retained<NSPasteboard>,
        source: Option<Retained<Source>>,
        spot: Cell<NSPoint>,
    }

    define_class!(
        // SAFETY: NSObject asks nothing of its subclasses.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "CodeGpuiDragOfChecks"]
        #[ivars = Told]
        struct Fake;

        impl Fake {
            #[unsafe(method_id(draggingPasteboard))]
            fn board(&self) -> Retained<NSPasteboard> {
                self.ivars().board.clone()
            }

            #[unsafe(method_id(draggingSource))]
            fn source(&self) -> Option<Retained<AnyObject>> {
                (self.ivars().source.clone()).map(|source| source.into_super().into_super())
            }

            #[unsafe(method(draggingLocation))]
            fn spot(&self) -> NSPoint {
                self.ivars().spot.get()
            }

            #[unsafe(method(draggingSourceOperationMask))]
            fn allows(&self) -> NSDragOperation {
                NSDragOperation::Copy
            }
        }
    );

    /// Something that comes from another program.
    pub struct Guest {
        fake: Retained<Fake>,
        view: Retained<NSView>,
        cx: AsyncApp,
        window: AnyWindowHandle,
    }

    impl Guest {
        pub fn new(load: &Load, window: AnyWindowHandle, cx: &mut AsyncApp) -> Self {
            let board = NSPasteboard::pasteboardWithUniqueName();
            board.clearContents();
            // SAFETY: The name is there for as long as the app, and a list of
            // names is what belongs to files.
            let put = unsafe {
                match load {
                    Load::Text(text) => {
                        board.setString_forType(&NSString::from_str(text), NSPasteboardTypeString)
                    }
                    Load::Files(paths) => {
                        let names = paths.iter().map(|path| path.to_str().unwrap());
                        let names: Vec<_> = names.map(NSString::from_str).collect();
                        let names = NSArray::from_retained_slice(&names);
                        board.setPropertyList_forType(&names, ns_string!("NSFilenamesPboardType"))
                    }
                }
            };
            assert!(put);
            Self::of(board, None, window, cx)
        }

        /// The text that has left the app, as it comes back.
        pub fn own(window: AnyWindowHandle, cx: &mut AsyncApp) -> Self {
            let source = OUT.with_borrow(|out| out.as_ref().unwrap().source.clone());
            let board = NSPasteboard::pasteboardWithUniqueName();
            Self::of(board, Some(source), window, cx)
        }

        fn of(
            board: Retained<NSPasteboard>,
            source: Option<Retained<Source>>,
            window: AnyWindowHandle,
            cx: &mut AsyncApp,
        ) -> Self {
            let main = MainThreadMarker::new().unwrap();
            let fake = Fake::alloc(main).set_ivars(Told {
                board,
                source,
                spot: Cell::new(NSPoint::ZERO),
            });
            let view = window.update(cx, |_, w, _| cocoa::view(w).unwrap());
            Self {
                // SAFETY: NSObject has this initializer.
                fake: unsafe { msg_send![super(fake), init] },
                view: view.unwrap(),
                cx: cx.clone(),
                window,
            }
        }

        /// Text of a browser, with the page or the address that it is from.
        pub fn with(self, page: Option<&str>, link: Option<&str>) -> Self {
            let board = &self.fake.ivars().board;
            // SAFETY: These names are there for as long as the app.
            let kinds = unsafe { [NSPasteboardTypeHTML, NSPasteboardTypeURL] };
            for (text, kind) in [page, link].into_iter().zip(kinds) {
                if let Some(text) = text {
                    assert!(board.setString_forType(&NSString::from_str(text), kind));
                }
            }
            self
        }

        fn go(&self, at: Point<Pixels>) {
            let shown = (self.window).update(&mut self.cx.clone(), |_, w, _| w.viewport_size());
            let (shown, size) = (shown.unwrap(), self.view.bounds().size);
            let x = f64::from(at.x / shown.width) * size.width;
            let y = f64::from(at.y / shown.height) * size.height;
            let y = match self.view.isFlipped() {
                true => y,
                false => size.height - y,
            };
            let spot = self.view.convertPoint_toView(NSPoint::new(x, y), None);
            self.fake.ivars().spot.set(spot);
        }

        /// Whether the window would take it here.
        pub fn enter(&self, at: Point<Pixels>) -> bool {
            self.go(at);
            let done: NSDragOperation =
                unsafe { msg_send![&self.view, draggingEntered: &*self.fake] };
            done != NSDragOperation::None
        }

        pub fn over(&self, at: Point<Pixels>) -> bool {
            self.go(at);
            let done: NSDragOperation =
                unsafe { msg_send![&self.view, draggingUpdated: &*self.fake] };
            done != NSDragOperation::None
        }

        pub fn leave(&self) {
            unsafe { msg_send![&self.view, draggingExited: &*self.fake] }
        }

        pub fn drop(&self, at: Point<Pixels>) -> bool {
            self.go(at);
            let done: bool = unsafe { msg_send![&self.view, performDragOperation: &*self.fake] };
            let () = unsafe { msg_send![&self.view, concludeDragOperation: &*self.fake] };
            done
        }
    }

    impl Drop for Guest {
        fn drop(&mut self) {
            // SAFETY: The pasteboard belongs to this check alone.
            let () = unsafe { msg_send![&self.fake.ivars().board, releaseGlobally] };
        }
    }
}
