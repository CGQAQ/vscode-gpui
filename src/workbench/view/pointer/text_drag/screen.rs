//! Which window of the app is under the mouse, also behind the edges of the
//! window that has the mouse.
use gpui::{AnyWindowHandle, App, Bounds, Pixels, Point, Window};

pub(super) enum Under {
    /// The window where the drag began.
    Here,
    /// Another one of the app, and the place in it.
    There(AnyWindowHandle, Point<Pixels>),
    Nothing,
}

#[cfg(windows)]
mod system {
    use crate::{webview::handle, workbench::services};
    use gpui::{Pixels, Point, Window, point, px};
    use windows::Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::{ClientToScreen, ScreenToClient},
        UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, WindowFromPoint},
    };

    pub type Spot = POINT;

    pub fn out(w: &Window, at: Point<Pixels>) -> Option<Spot> {
        let scale = w.scale_factor();
        let pixels = |at: Pixels| (f32::from(at) * scale).round() as i32;
        let mut spot = POINT {
            x: pixels(at.x),
            y: pixels(at.y),
        };
        // SAFETY: the handle belongs to this live window.
        let done = unsafe { ClientToScreen(handle(w)?, &mut spot) };
        done.as_bool().then_some(spot)
    }

    pub fn into(w: &Window, mut spot: Spot) -> Option<Point<Pixels>> {
        let scale = w.scale_factor();
        // SAFETY: the handle belongs to this live window.
        let done = unsafe { ScreenToClient(handle(w)?, &mut spot) };
        let at = point(px(spot.x as f32 / scale), px(spot.y as f32 / scale));
        done.as_bool().then_some(at)
    }

    /// The window that is in front at a place, of any program.
    pub struct Front(HWND);

    impl Front {
        /// The windows of the checks are behind all others.
        pub fn at(spot: Spot) -> Option<Self> {
            if services::smoke_test() {
                return None;
            }
            // SAFETY: both calls only read, and take any place and window.
            let window = unsafe { GetAncestor(WindowFromPoint(spot), GA_ROOT) };
            Some(Self(window))
        }

        pub fn is(&self, w: &Window) -> bool {
            handle(w) == Some(self.0)
        }
    }
}

#[cfg(not(windows))]
mod system {
    #[cfg(target_os = "macos")]
    use crate::workbench::{frame::cocoa, services, system_drag};
    use gpui::{Pixels, Point, Window, point, px};
    #[cfg(target_os = "macos")]
    use objc2::MainThreadMarker;

    pub type Spot = Point<Pixels>;

    fn corner(w: &Window) -> Spot {
        let bounds = w.bounds();
        let title = bounds.size.height - w.viewport_size().height;
        bounds.origin + point(px(0.), title.max(px(0.)))
    }

    pub fn out(w: &Window, at: Point<Pixels>) -> Option<Spot> {
        Some(corner(w) + at)
    }

    pub fn into(w: &Window, spot: Spot) -> Option<Point<Pixels>> {
        Some(spot - corner(w))
    }

    /// The window that is in front of all others, of any program.
    #[cfg(target_os = "macos")]
    pub struct Front(isize);

    #[cfg(target_os = "macos")]
    impl Front {
        /// The windows of the checks are behind all others. While macOS drags,
        /// its picture is in front.
        pub fn at(_: Spot) -> Option<Self> {
            if services::smoke_test() || system_drag::is_out() {
                return None;
            }
            MainThreadMarker::new().map(|main| Self(cocoa::window_below_mouse(main)))
        }

        pub fn is(&self, w: &Window) -> bool {
            cocoa::window(w).is_some_and(|window| window.windowNumber() == self.0)
        }
    }

    /// Linux only tells the order of our own windows.
    #[cfg(not(target_os = "macos"))]
    pub struct Front;

    #[cfg(not(target_os = "macos"))]
    impl Front {
        pub fn at(_: Spot) -> Option<Self> {
            None
        }

        pub fn is(&self, _: &Window) -> bool {
            true
        }
    }
}

/// Where a place of one window is in another one.
#[cfg(feature = "smoke")]
pub(in crate::workbench) fn place_in(
    cx: &mut gpui::AsyncApp,
    from: AnyWindowHandle,
    at: Point<Pixels>,
    to: AnyWindowHandle,
) -> Point<Pixels> {
    let spot = from.update(cx, |_, w, _| system::out(w, at));
    let spot = spot.unwrap().unwrap();
    let there = to.update(cx, |_, w, _| system::into(w, spot));
    there.unwrap().unwrap()
}

/// Look for the window at a place of `w`, which has the mouse.
pub(super) fn under(at: Point<Pixels>, w: &Window, cx: &mut App) -> Under {
    let inside = |at: Point<Pixels>, w: &Window| {
        Bounds::new(Point::default(), w.viewport_size()).contains(&at)
    };
    let own = w.window_handle();
    let Some(spot) = system::out(w, at) else {
        return if inside(at, w) {
            Under::Here
        } else {
            Under::Nothing
        };
    };
    let front = system::Front::at(spot);
    let sees = |w: &Window| front.as_ref().is_none_or(|front| front.is(w));
    let order = cx.window_stack().unwrap_or_else(|| {
        let others = cx.windows().into_iter().rev();
        [own]
            .into_iter()
            .chain(others.filter(|one| *one != own))
            .collect()
    });
    for window in order {
        if window == own {
            if inside(at, w) && sees(w) {
                return Under::Here;
            }
            continue;
        }
        let place = window.update(cx, |_, w, _| {
            let at = system::into(w, spot)?;
            (inside(at, w) && sees(w)).then_some(at)
        });
        if let Ok(Some(at)) = place {
            return Under::There(window, at);
        }
    }
    Under::Nothing
}
