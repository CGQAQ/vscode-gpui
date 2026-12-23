//! The changes of a comparison as texts to read somewhere else.
use super::{DiffEditor, Source};
use std::ops::Range;

/// A change that is longer than this is cut.
const MOST: usize = 2000;

fn lines(source: &Source, range: Range<usize>, sign: char, out: &mut Vec<String>) {
    let rest = range.len().saturating_sub(MOST);
    for line in range.take(MOST) {
        out.push(format!("{sign} {}", source.display(line, true)));
    }
    if rest > 0 {
        out.push(format!("{sign} … {rest} more lines"));
    }
}

impl DiffEditor {
    /// The removed and added lines of each change with the place of the
    /// change, and which one the comparison shows.
    pub(in crate::workbench) fn plain_texts(&self) -> (Vec<(String, String)>, usize) {
        let state = &self.state;
        let model = state.model();
        let texts = model.changes.iter().map(|change| {
            let (old, new) = change.ranges();
            let place = match new.is_empty() {
                true => format!("line {} of the original", old.start + 1),
                false => format!("line {}", new.start + 1),
            };
            let mut out = vec![];
            lines(&state.old, old, '-', &mut out);
            lines(&state.new, new, '+', &mut out);
            (place, out.join("\n"))
        });
        (texts.collect(), state.current.get())
    }
}

#[test]
fn a_change_has_signs_and_a_limit() {
    let source = Source::new("one\n\ttwo\nthree".into());
    let mut out = vec![];
    lines(&source, 0..2, '-', &mut out);
    lines(&source, 2..3, '+', &mut out);
    assert_eq!(out[..2], ["- one", "-     two"]);
    assert!(out[2].starts_with("+ three"));

    let source = Source::new("x\n".repeat(MOST + 3));
    let mut out = vec![];
    lines(&source, 0..MOST + 3, '+', &mut out);
    assert_eq!(out.len(), MOST + 1);
    assert_eq!(out[MOST], "+ … 3 more lines");
}
