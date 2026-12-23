//! The picture and the name in a row of an extension's tree.
use super::*;
use gpui::{AnyElement, App, HighlightStyle, StyledText};
use host::{TreeIcon, TreeRow};
use std::ops::Range;

/// Symbols without a color given by the extension have the usual one.
fn symbol(id: &str) -> Option<(&'static str, u32, u32)> {
    Some(match id.strip_prefix("symbol-")? {
        "class" => ("class", 0xee9d28, 0xd67e00),
        "method" => ("method", 0xb180d7, 0x652d90),
        "function" => ("function", 0xb180d7, 0x652d90),
        "constructor" => ("constructor", 0xb180d7, 0x652d90),
        "field" => ("field", 0x75beff, 0x007acc),
        "variable" => ("variable", 0x75beff, 0x007acc),
        "interface" => ("interface", 0x75beff, 0x007acc),
        "enum" => ("enumerator", 0xee9d28, 0xd67e00),
        "enum-member" => ("enumeratorMember", 0x75beff, 0x007acc),
        "event" => ("event", 0xee9d28, 0xd67e00),
        _ => return None,
    })
}

/// VS Code counts UTF-16 units, GPUI bytes. Ranges that don't fit are left out.
fn spans(text: &str, ranges: &[[usize; 2]]) -> Vec<Range<usize>> {
    let at = |units: usize| {
        let mut seen = 0;
        let mut ends = text.char_indices().map(|(at, c)| {
            let here = (seen, at);
            seen += c.len_utf16();
            here
        });
        let found = ends.find(|(before, _)| *before >= units);
        found.map_or(text.len(), |(_, at)| at)
    };
    let mut spans: Vec<Range<usize>> = Vec::new();
    for [start, end] in ranges {
        let span = at(*start)..at(*end);
        if span.start < span.end && spans.last().is_none_or(|last| last.end <= span.start) {
            spans.push(span);
        }
    }
    spans
}

pub(super) fn name(item: &TreeRow, cx: &App) -> StyledText {
    let text = StyledText::new(SharedString::from(item.label.clone()));
    if item.highlights.is_empty() {
        return text;
    }
    let colors = theme::palette(cx);
    let color = theme::named_color(cx, "list.highlightForeground", colors.sidebar);
    let style = HighlightStyle {
        color: Some(rgb(color.unwrap_or(colors.link)).into()),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let spans = spans(&item.label, &item.highlights).into_iter();
    text.with_highlights(spans.map(|span| (span, style)))
}

impl Workbench {
    pub(super) fn tree_picture(&self, item: &TreeRow, cx: &App) -> Option<AnyElement> {
        let colors = theme::palette(cx);
        Some(match item.icon.as_ref()? {
            TreeIcon::Glyph { id, icon: c, color } => {
                let own = color
                    .as_deref()
                    .and_then(|key| theme::named_color(cx, key, colors.sidebar));
                let usual = || {
                    let (key, dark, light) = symbol(id)?;
                    let key = format!("symbolIcon.{key}Foreground");
                    Some(theme::tint(cx, &key, dark, light))
                };
                let glyph = self.product_icons.glyph(Some(id), Some(*c))?;
                let color = own.or_else(usual).unwrap_or(colors.sidebar_text);
                icon(&glyph, 16., color).into_any_element()
            }
            TreeIcon::File(path) => {
                (self.file_icons).file(path, crate::document::language(path), cx)
            }
            TreeIcon::Folder(path) => {
                let folder = self.file_icons.folder(path, false, item.expanded, cx)?;
                folder.into_any_element()
            }
            TreeIcon::Picture([light, dark]) => {
                let light_theme = matches!(
                    cx.global::<theme::Active>().kind.as_str(),
                    "light" | "hcLight"
                );
                gpui::img(if light_theme { light } else { dark }.clone())
                    .size(px(16.))
                    .flex_shrink_0()
                    .into_any_element()
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_count_like_vs_code() {
        let text = "é😀 greet()";
        assert_eq!(spans(text, &[[4, 9]]).first(), Some(&(7..12)));
        assert_eq!(&text[7..12], "greet");
        assert_eq!(spans(text, &[[0, 1], [1, 3]]), [0..2, 2..6]);
        // Overlapping, reversed and too long ones.
        assert_eq!(
            spans(text, &[[0, 3], [1, 4], [5, 2], [9, 99]]),
            [0..6, 12..14]
        );
        assert!(spans("", &[[0, 1]]).is_empty());
    }

    #[test]
    fn symbols_have_usual_colors() {
        assert_eq!(symbol("symbol-enum").unwrap().0, "enumerator");
        assert!(symbol("symbol-file").is_none() && symbol("class").is_none());
    }
}
