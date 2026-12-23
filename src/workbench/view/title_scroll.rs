//! The thin scroll bars below tabs and breadcrumbs.
use super::*;
use gpui::{ScrollHandle, rgba};
use gpui_kit::base::{Scrollbar, ScrollbarMode};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TitleBars {
    mode: Option<ScrollbarMode>,
    large: bool,
}

/// What scrolls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Row {
    Tabs,
    Pinned,
    Crumbs,
}

impl TitleBars {
    pub(super) fn read(get: impl Fn(&str) -> Value) -> Self {
        Self {
            mode: match get("workbench.editor.titleScrollbarVisibility").as_str() {
                Some("hidden") => None,
                Some("visible") => Some(ScrollbarMode::Always),
                _ => Some(ScrollbarMode::Hover),
            },
            large: get("workbench.editor.titleScrollbarSizing") == "large",
        }
    }

    fn height(self, row: Row) -> f32 {
        match (self.large, row) {
            (false, _) => 3.,
            (true, Row::Crumbs) => 8.,
            (true, _) => 10.,
        }
    }

    /// Draw it on top of what the handle scrolls.
    pub(super) fn bar(
        self,
        row: Row,
        group: usize,
        handle: &ScrollHandle,
        cx: &gpui::App,
    ) -> Option<Scrollbar> {
        let mode = self.mode?;
        let height = px(self.height(row));
        let color = |key, dark, light| rgba(theme::ink(cx, key, dark, light));
        let rest = color("scrollbarSlider.background", 0x79797966, 0x64646466);
        let hover = color("scrollbarSlider.hoverBackground", 0x646464b3, 0x646464b3);
        let active = color("scrollbarSlider.activeBackground", 0xbfbfbf66, 0x00000099);
        let name = match row {
            Row::Tabs => "tabs-scroll",
            Row::Pinned => "pinned-tabs-scroll",
            Row::Crumbs => "crumbs-scroll",
        };
        let bar = Scrollbar::horizontal(handle).id((name, group)).mode(mode);
        let clear = gpui::transparent_black();
        Some(bar.styles(|styles| {
            styles
                .track(|track| track.width(height).bg(clear))
                .track_hover(|track| track.bg(clear))
                .track_active(|track| track.bg(clear).border_color(clear))
                .thumb(|thumb| {
                    let thumb = thumb.bg(rest).width(height).inset(px(0.));
                    thumb.radius(px(0.)).min_length(px(20.))
                })
                .thumb_hover(|thumb| thumb.bg(hover).width(height).inset(px(0.)))
                .thumb_active(|thumb| thumb.bg(active).width(height).inset(px(0.)))
        }))
    }
}

impl Workbench {
    pub(super) fn title_bars(&self) -> TitleBars {
        TitleBars::read(|key| self.settings.get(key, "").clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_bars_are_easier_to_grab_and_hidden_ones_are_gone() {
        let read = |settings: Value| TitleBars::read(|key| settings[key].clone());
        let usual = read(json!({}));
        assert_eq!(usual.mode, Some(ScrollbarMode::Hover));
        assert_eq!(usual.height(Row::Tabs), 3.);
        assert_eq!(usual.height(Row::Crumbs), 3.);
        let large = read(json!({
            "workbench.editor.titleScrollbarSizing": "large",
            "workbench.editor.titleScrollbarVisibility": "visible",
        }));
        assert_eq!(large.mode, Some(ScrollbarMode::Always));
        assert_eq!(large.height(Row::Pinned), 10.);
        assert_eq!(large.height(Row::Crumbs), 8.);
        let hidden = read(json!({"workbench.editor.titleScrollbarVisibility": "hidden"}));
        assert_eq!(hidden.mode, None);
    }
}
