//! The icon of the app at the start of the title bar, and on macOS the room for
//! the buttons of the window.
use super::*;
use crate::workbench::frame::mark;

pub(super) const WIDTH: f32 = 35.;

/// How wide the three buttons are, with some room beside them.
const LIGHTS: f32 = 76.;

impl Workbench {
    /// Nothing else can be where macOS shows its buttons, which never grow.
    pub(super) fn lights_room(&self, w: &Window) -> Option<Div> {
        let here = cfg!(target_os = "macos") && !frame::screen::full(w) && !self.frame.native;
        let width = LIGHTS / crate::webview::zoom(w) as f32;
        here.then(|| {
            (row().h_full().w(px(width)).flex_shrink_0())
                .window_control_area(WindowControlArea::Drag)
        })
    }

    pub(super) fn app_icon(&self, w: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if cfg!(target_os = "macos") || frame::screen::full(w) || self.frame.native {
            return None;
        }
        let cell = row()
            .id("app-icon")
            .h_full()
            .w(px(WIDTH))
            .flex_shrink_0()
            .justify_center()
            .child(gpui::img(mark::SMALL.clone()).size(px(16.)).flex_shrink_0());
        // Clicks do not reach an area that moves the window.
        Some(if self.frame.icon_closes {
            cell.on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                if event.click_count() == 2 {
                    app.close_here(w, cx);
                }
            }))
        } else {
            cell.window_control_area(WindowControlArea::Drag)
        })
    }
}
