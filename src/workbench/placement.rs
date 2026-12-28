//! Where a window was: its display, size and state. It opens on another
//! display, moved into view, when the old one is gone.
use super::*;
use gpui::{App, Bounds, WindowBounds, WindowOptions, point, px, size};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) enum Mode {
    #[default]
    Windowed,
    Maximized,
    FullScreen,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Placement {
    display: Option<String>,
    pub(super) frame: [f32; 4],
    pub(super) focused: bool,
    #[serde(default)]
    pub(super) mode: Mode,
    /// Whether it stays above the windows of other programs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) on_top: bool,
}

impl Placement {
    // Invalid optional geometry must never make the draft unrecoverable.
    pub(super) fn read<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Self>, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(serde_json::from_value::<Self>(value).ok().filter(|value| {
            value.frame.iter().all(|n| n.is_finite())
                && value.display.as_ref().is_none_or(|id| id.len() <= 64)
        }))
    }

    pub(super) fn capture(w: &Window, cx: &App) -> Self {
        let frame = w.window_bounds().get_bounds();
        // AppKit creates the new window from the content size. Persisting
        // the title bar with that size would make each reopen grow taller.
        #[cfg(target_os = "macos")]
        let frame = if matches!(w.window_bounds(), WindowBounds::Windowed(_)) {
            Bounds::new(frame.origin, w.viewport_size())
        } else {
            frame
        };
        // A zoomed window measures itself in larger units than its display.
        let frame = {
            let zoom = crate::webview::zoom(w) as f32;
            Bounds::new(frame.origin * zoom, frame.size.map(|side| side * zoom))
        };
        let display = w
            .display(cx)
            .and_then(|d| d.uuid().ok())
            .map(|id| id.to_string());
        Self {
            display,
            frame: [
                frame.left().into(),
                frame.top().into(),
                frame.size.width.into(),
                frame.size.height.into(),
            ],
            focused: w.is_window_active(),
            mode: match w.window_bounds() {
                WindowBounds::Windowed(_) => Mode::Windowed,
                WindowBounds::Maximized(_) => Mode::Maximized,
                WindowBounds::Fullscreen(_) => Mode::FullScreen,
            },
            on_top: frame::on_top::now(w),
        }
    }

    /// The middle of the display that another window is on.
    pub(super) fn centered(near: Option<&Self>, size: gpui::Size<gpui::Pixels>, cx: &App) -> Self {
        let near = near.and_then(|near| near.display.clone());
        let name = |screen: &std::rc::Rc<dyn gpui::PlatformDisplay>| {
            screen.uuid().ok().map(|id| id.to_string())
        };
        let screen = cx
            .displays()
            .into_iter()
            .find(|screen| near.is_some() && name(screen) == near)
            .or_else(|| cx.primary_display());
        let frame = Bounds::centered(screen.as_ref().map(|screen| screen.id()), size, cx);
        Self {
            display: screen.as_ref().and_then(name),
            frame: [
                frame.left().into(),
                frame.top().into(),
                frame.size.width.into(),
                frame.size.height.into(),
            ],
            focused: true,
            mode: Mode::Windowed,
            on_top: false,
        }
    }

    /// A window in the lower right corner of another one. A larger one starts
    /// where that one does.
    pub(super) fn in_corner(w: &Window, [width, height]: [f32; 2], cx: &App) -> Self {
        let near = Self::capture(w, cx);
        let bounds = w.bounds();
        let bounds = {
            let zoom = crate::webview::zoom(w) as f32;
            Bounds::new(bounds.origin * zoom, bounds.size.map(|side| side * zoom))
        };
        Self {
            frame: [
                f32::from(bounds.left()) + (f32::from(bounds.size.width) - width).max(0.),
                f32::from(bounds.top()) + (f32::from(bounds.size.height) - height).max(0.),
                width,
                height,
            ],
            focused: true,
            mode: Mode::Windowed,
            on_top: false,
            ..near
        }
    }

    /// A window with this point of the screen `grip` away from its corner.
    pub(super) fn under(
        at: gpui::Point<gpui::Pixels>,
        grip: [f32; 2],
        size: gpui::Size<gpui::Pixels>,
        cx: &App,
    ) -> Self {
        let mut screens = cx.displays().into_iter();
        let screen = screens.find(|screen| screen.bounds().contains(&at));
        Self {
            display: screen
                .and_then(|screen| screen.uuid().ok())
                .map(|id| id.to_string()),
            frame: [
                f32::from(at.x) - grip[0],
                f32::from(at.y) - grip[1],
                size.width.into(),
                size.height.into(),
            ],
            focused: true,
            mode: Mode::Windowed,
            on_top: false,
        }
    }

    pub(super) fn with_mode(self, mode: Mode) -> Self {
        Self { mode, ..self }
    }

    /// Move far enough to show the title bar of the window below.
    pub(super) fn shift(&mut self) {
        self.frame[0] += 30.;
        self.frame[1] += 30.;
    }

    /// Moved until it hides none of these windows.
    pub(super) fn beside(mut self, others: &[Self]) -> Self {
        while self.mode == Mode::Windowed && others.iter().any(|other| self.covers(other)) {
            self.shift();
        }
        self
    }

    /// Whether this window would hide the title bar of another one.
    pub(super) fn covers(&self, other: &Self) -> bool {
        self.display == other.display
            && (0..2).all(|side| (self.frame[side] - other.frame[side]).abs() < 2.)
    }

    fn fit(&self, area: Bounds<gpui::Pixels>, same_display: bool) -> Bounds<gpui::Pixels> {
        let [left, top, width, height] = self.frame;
        let size = size(
            px(width.max(380.)).min(area.size.width),
            px(height.max(240.)).min(area.size.height),
        );
        let available = area.size - size;
        let origin = if same_display {
            point(
                px(left).clamp(area.left(), area.left() + available.width),
                px(top).clamp(area.top(), area.top() + available.height),
            )
        } else {
            point(
                area.left() + available.width / 2.,
                area.top() + available.height / 2.,
            )
        };
        Bounds::new(origin, size)
    }

    pub(super) fn options(&self, main: Option<&Window>, cx: &App) -> WindowOptions {
        let original = self.display.as_ref().and_then(|id| {
            cx.displays()
                .into_iter()
                .find(|d| d.uuid().is_ok_and(|uuid| uuid.to_string() == *id))
        });
        let same = original.is_some();
        let display = original
            .or_else(|| main?.display(cx))
            .or_else(|| cx.primary_display());
        let bounds = display
            .as_ref()
            .map(|d| self.fit(d.visible_bounds(), same))
            .unwrap_or_else(|| Bounds::centered(None, size(px(880.), px(620.)), cx));
        WindowOptions {
            display_id: display.map(|d| d.id()),
            window_bounds: Some(match self.mode {
                Mode::Windowed => WindowBounds::Windowed(bounds),
                Mode::Maximized => WindowBounds::Maximized(bounds),
                Mode::FullScreen => WindowBounds::Fullscreen(bounds),
            }),
            focus: self.focused,
            icon: super::frame::mark::window(),
            app_id: Some(super::frame::mark::ID.into()),
            tabbing_identifier: super::frame::tabs::group(cx),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_respects_screen_edges_and_the_visible_work_area() {
        let area = Bounds::new(point(px(-1000.), px(28.)), size(px(1000.), px(720.)));
        let mut placement = Placement {
            display: None,
            frame: [-900., 56., 680., 423.],
            focused: true,
            mode: Mode::Windowed,
            on_top: false,
        };
        let restored = placement.fit(area, true);
        assert_eq!(restored.origin, point(px(-900.), px(56.)));
        assert_eq!(restored.size, size(px(680.), px(423.)));
        assert_eq!(
            placement.fit(area, false).origin,
            point(px(-840.), px(176.5))
        );
        placement.frame = [1e6, -1e6, 0., 9000.];
        let adjusted = placement.fit(area, true);
        assert_eq!(adjusted.origin, point(px(-380.), px(28.)));
        assert_eq!(adjusted.size, size(px(380.), px(720.)));
        let tiny = Bounds::new(point(px(0.), px(0.)), size(px(300.), px(200.)));
        assert_eq!(placement.fit(tiny, false), tiny);

        placement.frame = [-900., 56., 680., 423.];

        let mut next = placement.clone();
        assert!(next.covers(&placement));
        next.shift();
        assert!(!next.covers(&placement) && !placement.covers(&next));
    }
}
