//! The parts of a row in a picker: icon, texts, group, shortcut and buttons.
use super::*;
use crate::workbench::quick_access::{Button, Row, fuzzy::Marks};
use gpui::App;
use host::{PickItem, TextIcon};
use item_look::Colors;

pub(super) fn active_icon(cx: &App) -> u32 {
    let colors = theme::palette(cx);
    let name = "quickInputList.focusIconForeground";
    theme::color(cx, name, colors.active, colors.active_text)
}

/// The icons in one of the three texts of an extension's row.
fn icons_in(item: Option<&PickItem>, text: usize) -> &[TextIcon] {
    let icons = item.and_then(|item| item.icons.get(text));
    icons.map_or(&[], Vec::as_slice)
}

pub(super) fn highlighted(text: &str, marks: &Marks, color: u32) -> gpui::StyledText {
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
    pub(super) fn choice_icon(
        &self,
        choice: &Choice,
        item: Option<&PickItem>,
        active: bool,
        cx: &App,
    ) -> Option<gpui::AnyElement> {
        if let Some(look) = item.and_then(|item| item.look.as_ref()) {
            let colors = theme::palette(cx);
            let (usual, surface) = match active {
                true => (active_icon(cx), colors.active),
                false => (colors.text, colors.picker),
            };
            return self.item_picture(look, false, usual, surface, cx);
        }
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
    pub(super) fn choice_texts(
        &self,
        choice: &Choice,
        item: Option<&PickItem>,
        active: bool,
        cx: &App,
    ) -> Div {
        let colors = theme::palette(cx);
        let text = if active {
            colors.active_text
        } else {
            colors.text
        };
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
                self.icon_text(
                    &choice.title,
                    &choice.marks,
                    icons_in(item, 0),
                    Colors { text, marked },
                    16.,
                )
                .when(choice.header, |s| s.font_weight(FontWeight::SEMIBOLD))
                .when(choice.struck, |s| s.line_through()),
            )
            .when(
                !choice.detail.is_empty() || !icons_in(item, 1).is_empty(),
                |s| {
                    let text = choice.detail.clone();
                    s.child(
                        div()
                            .id("choice-detail")
                            .flex_1()
                            .min_w(px(40.))
                            .text_size(px(11.))
                            .truncate()
                            .text_color(rgb(dim))
                            .when(!text.is_empty(), |s| {
                                s.tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
                                    .tooltip_show_delay(tip_delay::delay())
                            })
                            .child(self.icon_text(
                                &choice.detail,
                                &choice.detail_marks,
                                icons_in(item, 1),
                                Colors { text: dim, marked },
                                12.,
                            )),
                    )
                },
            )
    }

    /// The line below the name.
    pub(super) fn choice_note(
        &self,
        choice: &Choice,
        item: Option<&PickItem>,
        active: bool,
        cx: &App,
    ) -> Option<Div> {
        let text = item?.detail.as_deref()?;
        let colors = theme::palette(cx);
        let (text_color, marked) = match active {
            true => (colors.active_text, colors.active_text),
            false => (colors.dim, colors.link),
        };
        let colors = Colors {
            text: text_color,
            marked,
        };
        let line = self.icon_text(text, &choice.note_marks, icons_in(item, 2), colors, 12.);
        Some(line.text_size(px(11.)).text_color(rgb(text_color)))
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
        let mut buttons = row().flex_shrink_0().gap(px(2.));
        let unsaved = self.is_unsaved_choice(choice);
        let key = "workbench.editor.openSideBySideDirection";
        let down = self.settings.get(key, "") == "down";
        let mut any = false;
        for button in self.quick_buttons(choice) {
            any = true;
            let icons = &self.product_icons;
            let (id, glyph, tip) = match button {
                Button::Side if down => (
                    "choice-side",
                    icons.get("split-vertical", icons::drawn('\u{eb57}')),
                    with_keys(
                        "Open to the Bottom (⌥Enter)",
                        "Open to the Bottom (Alt+Enter)",
                    ),
                ),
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
                        Some(Picker::Runs(_)) => "Remove from Command History",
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
                Button::Profile => (
                    "choice-profile",
                    icons.get("terminal-configure-profile", icons::SETTINGS_GEAR),
                    "Configure Terminal Profile",
                ),
                Button::Panel => (
                    "choice-panel",
                    icons.get("search", icons::SEARCH),
                    "Open in Search View",
                ),
                Button::Page => (
                    "choice-page",
                    icons.get("info", icons::drawn('\u{ea74}')),
                    "Open Extension Page",
                ),
                Button::Zero => (
                    "choice-zero",
                    icons.get("index-zero", icons::JSON),
                    "Toggle Zero-Based Offset",
                ),
                Button::Pin => (
                    "choice-pin",
                    icons.get("pin", icons::drawn('\u{eb2b}')),
                    "Pin command",
                ),
                Button::Unpin => (
                    "choice-unpin",
                    icons.get("pinned", icons::drawn('\u{eba0}')),
                    "Pinned command",
                ),
                Button::Output => (
                    "choice-output",
                    icons.get("terminal-command-history-output", icons::drawn('\u{eb9d}')),
                    "View Command Output",
                ),
                Button::File => (
                    "choice-file",
                    icons.get(
                        "terminal-command-history-open-file",
                        icons::drawn('\u{ea94}'),
                    ),
                    "Open File",
                ),
            };
            let checked = button == Button::Zero && self.quick.stored.zero_offset;
            let hidden = |s: Div| s.invisible().group_hover("choice", |s| s.visible());
            let glyph = icon(glyph, 14., color(colors.text));
            // A file with changes has a dot until the pointer comes.
            let dotted = unsaved && button == Button::Forget;
            let dot = dotted.then(|| {
                let dot = icons.get("circle-filled", icons::CIRCLE_FILLED);
                let center = row().absolute().inset_0().items_center().justify_center();
                center.group_hover("choice", |s| s.invisible()).child(icon(
                    dot,
                    10.,
                    color(colors.text),
                ))
            });
            let glyph = div().child(glyph);
            buttons = buttons.child(
                tool_button((id, ix), tip, cx)
                    .relative()
                    .when(checked, |s| s.toggled(cx))
                    .when(!active && !dotted, |s| {
                        s.invisible().group_hover("choice", |s| s.visible())
                    })
                    .child(if dotted { hidden(glyph) } else { glyph })
                    .children(dot)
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
