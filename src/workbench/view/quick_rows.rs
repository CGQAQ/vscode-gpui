//! The parts of a row in a picker: icon, texts, group, shortcut and buttons.
use super::*;
use crate::workbench::quick_access::{Button, Row, fuzzy::Marks};

fn highlighted(text: &str, marks: &Marks, color: u32) -> gpui::StyledText {
    let style = gpui::HighlightStyle {
        color: Some(rgb(color).into()),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let fits = |range: &std::ops::Range<usize>| text.get(range.clone()).is_some();
    let runs = marks.iter().filter(|range| fits(range));
    let runs: Vec<_> = runs.map(|range| (range.clone(), style)).collect();
    gpui::StyledText::new(SharedString::from(text.to_owned())).with_highlights(runs)
}

impl Workbench {
    pub(super) fn choice_icon(&self, choice: &Choice, cx: &gpui::App) -> Option<gpui::AnyElement> {
        if let Some(Picker::Editors(editors)) = &self.picker {
            let ix = editors.resolve(choice.index, self)?;
            return Some(self.tab_icon(&self.tabs[ix], cx));
        }
        if let Some(Picker::Path(dialog)) = &self.picker {
            return self.path_icon(dialog, choice.index, cx);
        }
        if let Some(Picker::Browser(menu)) = &self.picker {
            return self.page_icon(menu, choice.index, cx);
        }
        if choice.glyph.is_some() || !self.quick_mode().is_some_and(|mode| mode.has_rows()) {
            return None;
        }
        match self.quick.rows.get(choice.index)? {
            Row::File(path) => Some(self.file_icons.file(path, document::language(path), cx)),
            Row::Tab(id) => {
                let tab = self.tabs.iter().find(|tab| tab.tab_id() == *id)?;
                Some(self.tab_icon(tab, cx))
            }
            _ => None,
        }
    }

    /// The name, and right behind it what tells it apart from others.
    pub(super) fn choice_texts(&self, choice: &Choice, active: bool, cx: &gpui::App) -> Div {
        let colors = theme::palette(cx);
        let (name, surface, usual, dim) = match active {
            true => (
                "quickInputList.focusHighlightForeground",
                colors.active,
                colors.active_text,
                colors.active_text,
            ),
            false => (
                "list.highlightForeground",
                colors.picker,
                colors.link,
                colors.dim,
            ),
        };
        let marked = theme::color(cx, name, surface, usual);
        row()
            .flex_1()
            .min_w_0()
            .gap(px(7.))
            .overflow_hidden()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(choice.header, |s| s.font_weight(FontWeight::SEMIBOLD))
                    .child(highlighted(&choice.title, &choice.marks, marked)),
            )
            .when(!choice.detail.is_empty(), |s| {
                let text = choice.detail.clone();
                s.child(
                    div()
                        .id("choice-detail")
                        .flex_1()
                        .min_w(px(40.))
                        .text_size(px(11.))
                        .truncate()
                        .text_color(rgb(dim))
                        .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                        .child(highlighted(&choice.detail, &choice.detail_marks, marked)),
                )
            })
    }

    pub(super) fn choice_tail(
        &self,
        ix: usize,
        choice: &Choice,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let color = |usual| if active { colors.active_text } else { usual };
        let small = |text: SharedString, tint| {
            div()
                .flex_shrink_0()
                .text_size(px(11.))
                .text_color(rgb(tint))
                .child(text)
        };
        let mut buttons = row().flex_shrink_0().gap(px(2.)).when(!active, |s| {
            s.invisible().group_hover("choice", |s| s.visible())
        });
        let mut any = false;
        for button in self.quick_buttons(choice) {
            any = true;
            let icons = &self.product_icons;
            let (id, glyph, tip) = match button {
                Button::Side => (
                    "choice-side",
                    icons.get("split-horizontal", icons::SPLIT),
                    with_keys("Open to the Side (⌥Enter)", "Open to the Side (Alt+Enter)"),
                ),
                Button::Forget => (
                    "choice-forget",
                    icons.get("close", icons::CLOSE),
                    match &self.picker {
                        Some(Picker::Commands) => "Remove from Recently Used",
                        Some(Picker::Browser(menu)) => menu.tip(),
                        _ => "Remove from Recently Opened",
                    },
                ),
                Button::Day => (
                    "choice-day",
                    icons.get("trash", icons::TRASH),
                    "Clear Entries for This Day",
                ),
                Button::Allow => (
                    "choice-allow",
                    icons.get("check", icons::drawn('\u{eab2}')),
                    "Allow",
                ),
                Button::Block => (
                    "choice-block",
                    icons.get("circle-slash", icons::drawn('\u{eabd}')),
                    "Block",
                ),
                Button::Reset => (
                    "choice-reset",
                    icons.get("discard", icons::drawn('\u{eae2}')),
                    "Reset to Default",
                ),
                Button::Keys => (
                    "choice-keys",
                    icons.get("gear", icons::SETTINGS_GEAR),
                    "Configure Keybinding",
                ),
                Button::Panel => (
                    "choice-panel",
                    icons.get("search", icons::SEARCH),
                    "Open in Search View",
                ),
                Button::Zero => (
                    "choice-zero",
                    icons.get("index-zero", icons::JSON),
                    "Toggle Zero-Based Offset",
                ),
            };
            let checked = button == Button::Zero && self.quick.stored.zero_offset;
            buttons = buttons.child(
                tool_button((id, ix), tip, cx)
                    .when(checked, |s| s.toggled(cx))
                    .child(icon(glyph, 14., color(colors.text)))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.press_quick_button(ix, button, w, cx);
                    })),
            );
        }
        row()
            .flex_shrink_0()
            .gap(px(9.))
            .when(any, |s| s.child(buttons))
            .when(!choice.keys.is_empty(), |s| {
                s.child(small(choice.keys.clone().into(), color(colors.dim)))
            })
            .when_some(choice.group.clone(), |s, group| {
                let tint = theme::color(cx, "pickerGroup.foreground", colors.picker, colors.link);
                s.child(small(translated(group), color(tint)))
            })
    }
}
