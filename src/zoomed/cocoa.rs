//! AppKit asks where a text is on the screen, to put the list of an input method
//! or a definition beside it. GPUI answers without a zoom.
use super::{State, WINDOWS, moved};
use gpui::PlatformWindow;
use objc2::{
    runtime::{AnyClass, Imp, Sel},
    sel,
};
use objc2_app_kit::{NSView, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize};
use raw_window_handle::RawWindowHandle;
use std::{
    ffi::c_void,
    mem,
    rc::{Rc, Weak},
    sync::OnceLock,
};

type Area = extern "C-unwind" fn(&NSView, Sel, NSRange, *mut NSRange) -> NSRect;
type Letter = extern "C-unwind" fn(&NSView, Sel, NSPoint) -> usize;

static AREA: OnceLock<Area> = OnceLock::new();
static LETTER: OnceLock<Letter> = OnceLock::new();

pub fn view(window: &dyn PlatformWindow) -> Option<*const c_void> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr().cast_const()),
        _ => None,
    }
}

/// Answers for GPUI from now on.
pub fn follow() {
    let Some(class) = AnyClass::get(c"GPUIView") else {
        return;
    };
    if AREA.get().is_some() {
        return;
    }
    // SAFETY: These are the types that the two methods have in AppKit, and GPUI
    // has both in this class of its own.
    unsafe {
        if let Some(way) = class.instance_method(sel!(firstRectForCharacterRange:actualRange:)) {
            let _ = AREA.set(mem::transmute::<Imp, Area>(way.implementation()));
            way.set_implementation(mem::transmute::<Area, Imp>(area));
        }
        if let Some(way) = class.instance_method(sel!(characterIndexForPoint:)) {
            let _ = LETTER.set(mem::transmute::<Imp, Letter>(way.implementation()));
            way.set_implementation(mem::transmute::<Letter, Imp>(letter));
        }
    }
}

/// The zoom of a view, and the top left corner of what GPUI draws there.
fn place(view: &NSView) -> Option<(f64, [f64; 2])> {
    let own = std::ptr::from_ref(view).cast::<c_void>();
    let states: Vec<Rc<State>> =
        WINDOWS.with_borrow(|windows| windows.values().filter_map(Weak::upgrade).collect());
    let state = states.into_iter().find(|state| state.view == Some(own))?;
    let zoom = f64::from(state.zoom.get());
    if zoom == 1. {
        return None;
    }
    let window = view.window()?;
    let frame = window.frame();
    let whole = window
        .styleMask()
        .contains(NSWindowStyleMask::FullSizeContentView);
    let height = match whole {
        true => frame.size.height,
        false => window.contentLayoutRect().size.height,
    };
    Some((zoom, [frame.origin.x, frame.origin.y + height]))
}

extern "C-unwind" fn area(view: &NSView, way: Sel, range: NSRange, actual: *mut NSRange) -> NSRect {
    let Some(usual) = AREA.get() else {
        return NSRect::default();
    };
    let area = usual(view, way, range, actual);
    let Some((zoom, corner)) = place(view) else {
        return area;
    };
    // There is no text.
    if area == NSRect::default() {
        return area;
    }
    let [x, y] = moved(corner, [area.origin.x, area.origin.y], zoom);
    let size = NSSize::new(area.size.width * zoom, area.size.height * zoom);
    NSRect::new(NSPoint::new(x, y), size)
}

extern "C-unwind" fn letter(view: &NSView, way: Sel, at: NSPoint) -> usize {
    let at = match place(view) {
        Some((zoom, corner)) => {
            let [x, y] = moved(corner, [at.x, at.y], 1. / zoom);
            NSPoint::new(x, y)
        }
        None => at,
    };
    let none = isize::MAX as usize;
    LETTER.get().map_or(none, |usual| usual(view, way, at))
}
