use super::{Document, Lines, Pos, selections};
use gpui::SharedString;
use gpui_kit::component::input::EditorState;
use std::ops::Range;

/// A text and its selections before the change an editor just reported.
pub struct Before {
    pub text: SharedString,
    selections: Vec<(Pos, Pos)>,
}

impl Before {
    pub fn new(text: &SharedString, first: (Pos, Pos), others: &[(Pos, Pos)]) -> Self {
        Self {
            text: text.clone(),
            selections: std::iter::once(first)
                .chain(others.iter().copied())
                .collect(),
        }
    }

    pub fn editor(state: &EditorState) -> Self {
        let (first, others) = selections(state);
        Self::new(&state.value(), first, &others)
    }

    pub fn document(doc: &Document) -> Self {
        Self::new(&doc.text, doc.selection, &doc.secondary)
    }

    pub fn selected(&self) -> bool {
        self.selections.iter().any(|(a, b)| a != b)
    }

    /// The selections as byte ranges, which takes a walk through the text.
    pub fn ranges(&self) -> Vec<(Range<usize>, bool)> {
        let lines = Lines::new(&self.text);
        let byte = |pos| byte(&self.text, &lines, pos);
        self.selections
            .iter()
            .map(|&(anchor, active)| {
                let (a, b) = (byte(anchor), byte(active));
                (a.min(b)..a.max(b), b < a)
            })
            .collect()
    }
}

fn byte(text: &str, lines: &Lines, pos: Pos) -> usize {
    let Some(start) = lines.start(pos.line) else {
        return text.len();
    };
    let mut units = 0;
    for (at, c) in text[start..].char_indices() {
        if units >= pos.character || c == '\n' {
            return start + at;
        }
        units += c.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_become_byte_ranges_in_the_old_text() {
        let at = |line, character| Pos { line, character };
        let text = SharedString::from("a😀b\nλx\n");
        let before = Before::new(&text, (at(1, 1), at(0, 3)), &[(at(2, 0), at(2, 0))]);
        assert!(before.selected());
        assert_eq!(before.ranges(), [(5..9, true), (11..11, false)]);
        let lines = Lines::new(&text);
        assert_eq!(byte(&text, &lines, at(0, 99)), 6);
        assert_eq!(byte(&text, &lines, at(9, 0)), text.len());
    }
}
