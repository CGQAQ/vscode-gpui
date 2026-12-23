//! Tells the new size while someone changes it.
use super::*;
use crate::theme;
use gpui::{Div, FontWeight, rgba};
use std::time::Duration;

/// How long it stays after the last change.
const STAY: Duration = Duration::from_millis(500);

/// The size of a terminal, and whether someone should see it.
#[derive(Default)]
pub(super) struct Resized {
    size: Option<(u16, u16)>,
    hide: Option<gpui::Task<()>>,
}

impl Terminal {
    /// It got its first size when it was opened, which is nothing to tell.
    pub(super) fn tell_size(&mut self, size: PtySize, cx: &mut Context<Self>) {
        let known = self.resized.size.replace((size.cols, size.rows));
        if known.is_none() || !self.options.shows_size {
            return;
        }
        self.resized.hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAY).await;
            let _ = this.update(cx, |this, cx| {
                this.resized.hide = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn size_label(&self, cx: &App) -> Option<Div> {
        self.resized.hide.as_ref()?;
        let (cols, rows) = self.resized.size?;
        let colors = theme::palette(cx);
        let named = |key, usual| rgb(theme::named_color(cx, key, colors.panel).unwrap_or(usual));
        let border = theme::ink(cx, "editorWidget.border", 0x454545ff, 0xc8c8c8ff);
        let label = div()
            .px(px(10.))
            .py(px(4.))
            .rounded(px(4.))
            .border_1()
            .border_color(rgba(border))
            .bg(named("editorWidget.background", colors.editor))
            .text_color(named("editorWidget.foreground", colors.text))
            .text_size(px(11.))
            .font_weight(FontWeight::NORMAL)
            .shadow_md()
            .child(format!("{cols} x {rows}"));
        let middle = div().absolute().inset_0().flex();
        Some(middle.items_center().justify_center().child(label))
    }

    /// What the label says, as long as it is there.
    #[cfg(feature = "smoke")]
    pub fn told_size(&self) -> Option<(u16, u16)> {
        self.resized.hide.as_ref()?;
        self.resized.size
    }
}
