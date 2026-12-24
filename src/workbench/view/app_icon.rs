//! The icon of the app at the start of the title bar, except on macOS.
use super::*;
use crate::workbench::{frame::mark, windows};

pub(super) const WIDTH: f32 = 35.;

impl Workbench {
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
                    app.windows_command(windows::CLOSE, w, cx);
                }
            }))
        } else {
            cell.window_control_area(WindowControlArea::Drag)
        })
    }
}
