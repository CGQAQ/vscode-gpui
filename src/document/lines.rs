//! Finds the lines of a long text without a list of all of them. A typed
//! character asks about a few lines next to it.
use std::{cell::RefCell, ops::Range};

const PART: usize = 4096;

pub struct Lines<'a> {
    text: &'a str,
    /// How many line breaks there are before each part of the text.
    before: Vec<usize>,
    /// The part that was needed last, with the lines that start in it.
    near: RefCell<(usize, Vec<usize>)>,
}

fn breaks(bytes: &[u8]) -> usize {
    let few = |bytes: &[u8]| bytes.iter().map(|b| u8::from(*b == b'\n')).sum::<u8>();
    bytes.chunks(128).map(|bytes| few(bytes) as usize).sum()
}

impl<'a> Lines<'a> {
    pub fn new(text: &'a str) -> Self {
        let mut before = Vec::with_capacity(text.len() / PART + 2);
        let mut count = 0;
        before.push(0);
        for part in text.as_bytes().chunks(PART) {
            count += breaks(part);
            before.push(count);
        }
        Self {
            text,
            before,
            near: RefCell::new((usize::MAX, vec![])),
        }
    }

    /// The line that a byte is in. A line break belongs to its line.
    pub fn row(&self, at: usize) -> usize {
        let part = at / PART;
        self.before[part] + breaks(&self.text.as_bytes()[part * PART..at])
    }

    pub fn start(&self, row: usize) -> Option<usize> {
        if row == 0 {
            return Some(0);
        }
        if self.before.last().is_none_or(|count| *count < row) {
            return None;
        }
        // The part with the line break right before this line.
        let part = self.before.partition_point(|count| *count < row) - 1;
        let mut near = self.near.borrow_mut();
        if near.0 != part {
            let first = part * PART;
            let bytes = &self.text.as_bytes()[first..(first + PART).min(self.text.len())];
            near.0 = part;
            near.1.clear();
            let breaks = bytes.iter().enumerate().filter(|(_, b)| **b == b'\n');
            near.1.extend(breaks.map(|(at, _)| first + at + 1));
        }
        Some(near.1[row - self.before[part] - 1])
    }

    /// A line without its line break.
    pub fn span(&self, row: usize) -> Option<Range<usize>> {
        let start = self.start(row)?;
        Some(start..self.start(row + 1).map_or(self.text.len(), |next| next - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_found_in_every_part() {
        let long = "x".repeat(PART);
        let many = (0..3000).map(|n| format!("{n} λ\n")).collect::<String>();
        let breaks = "\n".repeat(2 * PART + 3);
        for text in [
            "",
            "a",
            "\n",
            "a\n\nb",
            &long,
            &format!("{long}\n{long}"),
            &many,
            &breaks,
        ] {
            let lines = Lines::new(text);
            let mut start = 0;
            for (row, line) in text.split('\n').enumerate() {
                assert_eq!(lines.span(row), Some(start..start + line.len()));
                assert_eq!(
                    (lines.row(start), lines.row(start + line.len())),
                    (row, row)
                );
                start += line.len() + 1;
            }
            assert_eq!(lines.span(text.split('\n').count()), None);
        }
    }
}
