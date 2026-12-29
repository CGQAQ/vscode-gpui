//! What the hover over a name shows while the program is paused: the value, and
//! a list with what is inside of it.
use super::*;
use crate::workbench::{
    debug::values::Pane,
    hovers::rules,
    view::{
        debug::values::{ENOUGH, LONGEST, shorten, value_color},
        hover_card::{Icons, Look, rich_text},
    },
};
use gpui_kit::component::{scroll::ScrollableElement as _, text::TextViewState};
use host::{HoverText, debug::Variable};

/// How wide the list can be, as in Code - OSS.
const NARROW: f32 = 400.;
const WIDE: f32 = 550.;
/// The title above the list and the line below it.
const AROUND: f32 = 60.;

/// Only the start of a long list says how wide it is.
const COUNTED: usize = 300;

/// The height of a hover with a list in an editor of this height.
pub(in crate::workbench::view) fn highest(editor: f32) -> f32 {
    rules::list_height(editor) + AROUND
}

impl Workbench {
    /// `text` can be selected. It has neither links nor colors in it.
    pub(in crate::workbench::view) fn hover_value(
        &self,
        item: &Variable,
        text: &(Entity<TextViewState>, HoverText),
        look: Look,
        (font, high): (f32, f32),
        cx: &mut Context<Self>,
    ) -> Div {
        let letters = fonts::mono(cx);
        let color = value_color(item, look.back, cx);
        let part = || div().px(px(8.)).py(px(4.));
        let words = |longest, cx: &mut Context<Self>| {
            self.value_words(item, shorten(item, longest), vec![], (look.back, None), cx)
        };
        if !item.expands() {
            let (shown, has_links) = words(ENOUGH, cx);
            if has_links || item.raw.is_some() {
                let words = div()
                    .id("value")
                    .when(has_links, |s| s.hover(|s| s.underline()));
                let words = words.child(shown);
                let part = part().font_family(letters);
                return part.text_color(rgb(color)).child(words);
            }
            let mut look = look;
            look.text = color;
            let (state, said) = text;
            let owner = cx.weak_entity();
            return part().child(rich_text(state, said, Icons::new(), look, font, owner));
        }
        let (words, _) = words(LONGEST, cx);
        let key = if cfg!(target_os = "macos") {
            "Option"
        } else {
            "Alt"
        };
        let tip = format!("Hold {key} key to switch to editor language hover");
        let line = |s: Div| s.border_color(rgb(look.border));
        let scroll = &self.debug.hover_scroll;
        col()
            .w(px(self.hover_width(font)))
            .child(
                line(part())
                    .border_b_1()
                    .font_family(letters)
                    .text_color(rgb(color))
                    .child(div().truncate().child(words)),
            )
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .id("hover-values")
                            .max_h(px(high))
                            .overflow_y_scroll()
                            .track_scroll(scroll)
                            .child(self.value_list(Pane::Hover, cx)),
                    )
                    .vertical_scrollbar(scroll),
            )
            .child(
                line(part())
                    .border_t_1()
                    .text_size(px(11.))
                    .opacity(0.8)
                    .child(phrase(&tip).into_owned()),
            )
    }

    fn hover_width(&self, font: f32) -> f32 {
        let rows = self.debug.value_rows(Pane::Hover);
        let letters = rows.iter().take(COUNTED).map(|row| {
            let item = row.item;
            let count = |text: &str| text.chars().take(100).count();
            2 * row.trail.len() + count(&item.name) + count(&item.value) + 6
        });
        (letters.max().unwrap_or(0) as f32 * font * 0.6).clamp(NARROW, WIDE)
    }
}
