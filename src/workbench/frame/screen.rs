//! Full screen, and the click that brings a window to the front. macOS can
//! fill the screen in two ways: in a space of its own, or on this one.
use super::*;
use gpui::{IntoElement, MouseDownEvent, Styled, canvas};

/// Whether the window fills the screen in one of the ways.
pub(in crate::workbench) fn full(w: &Window) -> bool {
    w.is_fullscreen() || w.is_simple_fullscreen()
}

/// Leave full screen in the way in which the window came there.
fn simple(own_space: bool, w: &Window) -> bool {
    cfg!(target_os = "macos") && !w.is_fullscreen() && (!own_space || w.is_simple_fullscreen())
}

pub(in crate::workbench) fn toggle(own_space: bool, w: &Window) {
    if simple(own_space, w) {
        w.toggle_simple_fullscreen();
    } else {
        w.toggle_fullscreen();
    }
}

/// Place this first in a window. The click that brings it to the front then
/// does nothing else.
pub(in crate::workbench) fn first_click() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, _, w, _| {
            w.on_mouse_event(|event: &MouseDownEvent, phase, _, cx| {
                if phase.capture() && event.first_mouse {
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// What the settings say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Ways {
    /// Whether full screen gets a space of its own.
    pub own_space: bool,
    /// Whether the first click in a window behind others already counts.
    pub clicks_through: bool,
}

impl Default for Ways {
    fn default() -> Self {
        Self {
            own_space: true,
            clicks_through: true,
        }
    }
}

impl Ways {
    pub(super) fn read(settings: &Settings) -> Self {
        let on = |key: &str| !cfg!(target_os = "macos") || settings.get(key, "") != false;
        Self {
            own_space: on("window.nativeFullScreen"),
            clicks_through: on("window.clickThroughInactive"),
        }
    }
}
