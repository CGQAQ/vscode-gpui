//! Only restore an input surface for a view that session recovery opened.
//! The placement has no path and cannot authorize opening another file.
use super::*;
use gpui::point;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench) struct Placement {
    display: Option<String>,
    frame: [f32; 4],
    pub(in crate::workbench) focused: bool,
}

impl Placement {
    // Invalid optional geometry must never make the draft unrecoverable.
    pub(in crate::workbench) fn read<'de, D: serde::Deserializer<'de>>(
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
        #[cfg(windows)]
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
        }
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

    pub(super) fn options(&self, main: &Window, cx: &App) -> WindowOptions {
        let original = self.display.as_ref().and_then(|id| {
            cx.displays()
                .into_iter()
                .find(|d| d.uuid().is_ok_and(|uuid| uuid.to_string() == *id))
        });
        let same = original.is_some();
        let display = original
            .or_else(|| main.display(cx))
            .or_else(|| cx.primary_display());
        let bounds = display
            .as_ref()
            .map(|d| self.fit(d.visible_bounds(), same))
            .unwrap_or_else(|| Bounds::centered(None, size(px(880.), px(620.)), cx));
        WindowOptions {
            display_id: display.map(|d| d.id()),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            focus: self.focused,
            ..Default::default()
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn detached_placement(&self, ix: usize) -> Option<Placement> {
        if let Some((_, placement)) = &self.detached.restoring
            && self.detaching_tab(ix)
        {
            return Some(placement.clone());
        }
        let link = self.detached.live.as_ref()?;
        if !self.detached_tab(ix) {
            return None;
        }
        let mut placement = link.placement.clone();
        placement.focused = link.active;
        Some(placement)
    }

    pub(in crate::workbench) fn restore_detached(&self, w: &mut Window, cx: &mut Context<Self>) {
        // Explicit launch arguments are processed after session recovery.
        // A different startup editor must keep the keyboard.
        let initial = self.tabs.get(self.active).map(Tab::tab_id);
        let revision = self.folder_changes.revision;
        cx.defer_in(w, move |app, w, cx| {
            let Some((tab, mut placement)) = app.detached.restoring.take() else {
                return;
            };
            if app.detached.busy() || revision != app.folder_changes.revision {
                return;
            }
            let Some(ix) = app.tabs.iter().position(|t| t.tab_id() == tab) else {
                return;
            };
            if !app.detachable_file(ix) {
                return;
            }
            if initial != app.tabs.get(app.active).map(Tab::tab_id) {
                placement.focused = app.active == ix;
            }
            app.open_detached_window(ix, Some(placement.clone()), w, cx);
            if app.detached.opening.is_some() {
                app.detached.restoring = Some((tab, placement));
            }
        });
    }

    // Keep the second window alive across the owner's dirty prompt. A
    // cancelled quit must leave both the input surface and the layout intact.
    pub(in crate::workbench) fn prepare_detached_quit(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(link) = self.detached.live.as_ref() else {
            return self.detached.opening.is_none() || self.detached.restoring.is_some();
        };
        let id = link.id;
        if self.pull_input(id, w, cx).is_none() {
            if self.detached.live.is_some() {
                self.message(
                    "info",
                    "Finish composing text before closing the editor window.",
                    cx,
                );
            }
            return false;
        }
        self.sync_detached_selection(id, cx);
        true
    }

    pub(in crate::workbench) fn detached_quit_token(&self) -> Option<(u64, u64)> {
        self.detached
            .live
            .as_ref()
            .map(|link| (link.id, self.version))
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
    }
}
