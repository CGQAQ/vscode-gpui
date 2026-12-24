//! The button of a row that opens several files in one tab.
use super::*;

const DIFF_MULTIPLE: char = '\u{ec23}';

/// Buttons that come with the mouse, above the end of a row. They take no
/// room from its text. The row has to be `relative` and in this group.
pub(super) fn above_end(group: &'static str, selected: bool, colors: theme::Palette) -> Div {
    let back = match (selected, colors.outline) {
        (true, _) => colors.selected,
        (false, 0) => colors.hover,
        // High contrast draws a line around the row and keeps its color.
        _ => colors.sidebar,
    };
    row()
        .absolute()
        .top(px(1.))
        .bottom(px(1.))
        .right(px(1.))
        .px(px(4.))
        .bg(rgb(back))
        .invisible()
        .group_hover(group, |s| s.visible())
}

impl Workbench {
    pub(super) fn files_button(
        &self,
        id: impl Into<gpui::ElementId>,
        title: &'static str,
        cx: &gpui::App,
    ) -> Stateful<Div> {
        let glyph = icons::drawn(DIFF_MULTIPLE);
        let glyph = self.product_icons.get("diff-multiple", glyph);
        tool_button(id, title, cx)
            .size(px(20.))
            .child(icon(glyph, 16., theme::palette(cx).text))
    }
}
