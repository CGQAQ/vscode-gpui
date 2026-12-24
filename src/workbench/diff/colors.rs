//! The colors of the code in one side of a comparison, line by line.
use crate::{document, workbench::layers::Spans};
use gpui::HighlightStyle;
use gpui_kit::component::{
    highlighter::{HighlightTheme, SyntaxHighlighter},
    input::{Rope, RopeExt},
};
use std::{collections::HashMap, ops::Range, rc::Rc, sync::Arc, time::Duration};

pub(in crate::workbench) type Colored = (Range<usize>, HighlightStyle);

/// Larger texts have no colors.
const MOST_BYTES: usize = 4 * 1024 * 1024;
/// Smaller ones get them before the first frame, if it is quick.
const SMALL: usize = 64 * 1024;
const KEPT_LINES: usize = 4096;

#[derive(Default)]
pub(in crate::workbench) struct Colors {
    language: Option<String>,
    /// The text of a comparison that has no editors.
    text: Option<Rope>,
    grammar: Option<SyntaxHighlighter>,
    spans: Spans,
    theme: Option<Arc<HighlightTheme>>,
    lines: HashMap<usize, Rc<[Colored]>>,
}

/// Work for another thread.
pub(in crate::workbench) struct Parse {
    language: String,
    text: Rope,
}

pub(in crate::workbench) struct Parsed {
    language: String,
    grammar: SyntaxHighlighter,
}

impl Parse {
    pub fn run(self) -> Parsed {
        let mut grammar = SyntaxHighlighter::new(document::highlighter(&self.language));
        grammar.update(None, &self.text, None);
        Parsed {
            language: self.language,
            grammar,
        }
    }
}

impl Colors {
    /// The same text as an editor would have.
    pub fn text(&mut self, read: impl FnOnce() -> String) -> Rope {
        self.text.get_or_insert_with(|| Rope::from(read())).clone()
    }

    /// What is left to do for the text in this language.
    pub fn parse(&mut self, language: &str, text: &Rope) -> Option<Parse> {
        if self.language.as_deref() == Some(language) {
            return None;
        }
        self.language = Some(language.to_owned());
        self.grammar = None;
        self.lines.clear();
        if text.len() > MOST_BYTES {
            return None;
        }
        if text.len() <= SMALL {
            let mut grammar = SyntaxHighlighter::new(document::highlighter(language));
            if grammar.update(None, text, Some(Duration::from_millis(8))) {
                self.grammar = Some(grammar);
                return None;
            }
        }
        let language = language.to_owned();
        let text = text.clone();
        Some(Parse { language, text })
    }

    pub fn parsed(&mut self, done: Parsed) {
        if self.language.as_ref() == Some(&done.language) {
            self.grammar = Some(done.grammar);
            self.lines.clear();
        }
    }

    pub fn set_spans(&mut self, spans: Spans) {
        self.spans = spans;
        self.lines.clear();
    }

    pub fn spans(&self) -> Spans {
        self.spans.clone()
    }

    /// The styles of a line, whose bytes are in `range`, from its start.
    pub fn line(
        &mut self,
        line: usize,
        range: Range<usize>,
        theme: &Arc<HighlightTheme>,
    ) -> Rc<[Colored]> {
        if !(self.theme.as_ref()).is_some_and(|last| Arc::ptr_eq(last, theme)) {
            self.theme = Some(theme.clone());
            self.lines.clear();
        }
        if let Some(styles) = self.lines.get(&line) {
            return styles.clone();
        }
        if self.lines.len() >= KEPT_LINES {
            self.lines.clear();
        }
        let grammar = (self.grammar.as_ref())
            .map_or_else(Vec::new, |grammar| grammar.styles(&range, &**theme));
        let spans = self.spans.styles(&range, theme).collect();
        let styles: Rc<[_]> = merge(&[within(grammar, &range), within(spans, &range)]).into();
        self.lines.insert(line, styles.clone());
        styles
    }
}

/// The part of the styles in a range, counted from its start.
pub(in crate::workbench) fn within(styles: Vec<Colored>, range: &Range<usize>) -> Vec<Colored> {
    let cut = styles.into_iter().filter_map(|(at, style)| {
        let (start, end) = (at.start.max(range.start), at.end.min(range.end));
        let plain = style == HighlightStyle::default();
        (start < end && !plain).then(|| (start - range.start..end - range.start, style))
    });
    cut.collect()
}

/// One style for each piece of a text. Later layers are on top of earlier
/// ones. The ranges of a layer are in order and do not overlap.
pub(in crate::workbench) fn merge(layers: &[Vec<Colored>]) -> Vec<Colored> {
    let mut edges: Vec<_> = (layers.iter().flatten())
        .flat_map(|(range, _)| [range.start, range.end])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let mut at = vec![0; layers.len()];
    let mut merged: Vec<Colored> = Vec::new();
    for pair in edges.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let mut style: Option<HighlightStyle> = None;
        for (layer, at) in layers.iter().zip(&mut at) {
            while layer.get(*at).is_some_and(|(range, _)| range.end <= start) {
                *at += 1;
            }
            if let Some((_, own)) = layer.get(*at).filter(|(range, _)| range.start <= start) {
                style = Some(style.map_or(*own, |below| below.highlight(*own)));
            }
        }
        let Some(style) = style else { continue };
        match merged.last_mut() {
            Some((last, same)) if last.end == start && *same == style => last.end = end,
            _ => merged.push((start..end, style)),
        }
    }
    merged
}

/// The bytes of a line without its end.
pub(in crate::workbench) fn line_range(text: &Rope, line: usize) -> Option<Range<usize>> {
    if line >= text.lines_len() {
        return None;
    }
    let start = text.line_start_offset(line);
    Some(start..start + text.slice_line(line).len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Hsla, UnderlineStyle, black, red, white};

    fn ink(color: Hsla) -> HighlightStyle {
        HighlightStyle {
            color: Some(color),
            ..Default::default()
        }
    }

    #[test]
    fn layers_keep_what_the_ones_above_do_not_change() {
        let line = HighlightStyle {
            underline: Some(UnderlineStyle::default()),
            ..Default::default()
        };
        let code = vec![(0..3, ink(red())), (3..8, ink(white()))];
        let merged = merge(&[code, vec![], vec![(2..5, line)]]);
        let ranges: Vec<_> = merged.iter().map(|(range, _)| range.clone()).collect();
        assert_eq!(ranges, [0..2, 2..3, 3..5, 5..8]);
        assert_eq!(merged[1].1.color, Some(red()));
        assert_eq!(merged[2].1.color, Some(white()));
        assert!(merged[2].1.underline.is_some() && merged[3].1.underline.is_none());
        // The same style next to itself is one piece, and gaps stay.
        let same = merge(&[vec![
            (0..1, ink(black())),
            (1..2, ink(black())),
            (4..5, line),
        ]]);
        assert_eq!(same, [(0..2, ink(black())), (4..5, line)]);
        assert!(merge(&[]).is_empty());
    }

    #[test]
    fn lines_have_their_part_of_the_colors() {
        let text = Rope::from("let a\nlet é\n");
        assert_eq!(line_range(&text, 1), Some(6..12));
        assert_eq!(line_range(&text, 2), Some(13..13));
        assert_eq!(line_range(&text, 3), None);
        let styles = vec![
            (0..9, ink(red())),
            (9..10, HighlightStyle::default()),
            (10..20, ink(white())),
        ];
        let cut = within(styles, &(6..12));
        assert_eq!(cut, [(0..3, ink(red())), (4..6, ink(white()))]);
    }

    #[test]
    fn a_language_is_read_once_until_it_changes() {
        let theme = HighlightTheme::default_dark();
        let text = Rope::from("fn main() {}\n// done\n");
        let mut colors = Colors::default();
        assert!(colors.parse("rust", &text).is_none() || colors.grammar.is_none());
        let done = Parse {
            language: "rust".into(),
            text: text.clone(),
        };
        colors.parsed(done.run());
        let styles = colors.line(0, 0..12, &theme);
        assert_eq!(styles[0].0, 0..2);
        assert_ne!(styles[0].1.color, None);
        assert!(!colors.line(1, 13..20, &theme).is_empty());
        assert!(colors.parse("rust", &text).is_none());
        // An answer for another language is too late.
        colors.parse("plaintext", &text);
        let late = Parse {
            language: "rust".into(),
            text,
        };
        colors.parsed(late.run());
        assert!(colors.line(0, 0..12, &theme).is_empty());
    }
}
