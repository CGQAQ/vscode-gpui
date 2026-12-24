//! Tabs and spaces in front of lines, as in indentation.ts of Code - OSS,
//! Copyright (c) Microsoft Corporation, MIT License.
use super::Ranges;
use super::edits::{Command, Cursor, Edit, Model, at, run};
use crate::document::indentation::leading;

/// The text with other indentation, unless it would be longer than this.
pub(in crate::workbench) fn convert(
    text: &str,
    ranges: &Ranges,
    tab: usize,
    to_spaces: bool,
    most: usize,
) -> Option<(String, Ranges)> {
    let spaces = " ".repeat(tab);
    let model = Model::new(text);
    let mut length = text.len();
    let mut edits = vec![];
    for line in 0..model.count() {
        let old = leading(model.line(line));
        // Each tab becomes as many spaces, wherever it ends.
        let new = match to_spaces {
            true => old.replace('\t', &spaces),
            false => old.replace(&spaces, "\t"),
        };
        if old != new {
            length = length + new.len() - old.len();
            edits.push(Edit::new(at(line, 0), at(line, old.len()), new));
        }
        if length > most {
            return None;
        }
    }
    let selections = model.selections(ranges);
    let mut commands = vec![Some(Command::new(edits, Cursor::Follows(selections[0])))];
    commands.resize_with(selections.len(), || None);
    let changed = run(&model, &selections, commands);
    Some(changed.unwrap_or_else(|| (text.to_owned(), ranges.clone())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_and_spaces_take_turns_in_front_of_lines() {
        let go = |text: &str, spaces, at: usize| {
            let (text, ranges) = convert(text, &vec![(at..at, false)], 4, spaces, 100).unwrap();
            (text, ranges[0].0.start)
        };
        let text = "\t\ta\tb\n \tc\n  d\n\t";
        let next = "        a\tb\n     c\n  d\n    ";
        assert_eq!(go(text, true, 3), (next.to_owned(), 9));
        let back = "\t\ta\tb\n\t c\n  d\n\t";
        assert_eq!(go(next, false, 9), (back.to_owned(), 3));
        assert_eq!(go("a\n b", false, 1), ("a\n b".to_owned(), 1));
        assert!(convert(text, &vec![(0..0, false)], 32, true, 100).is_none());
    }

    #[test]
    fn every_cursor_follows() {
        let ranges = vec![(5..7, true), (1..2, false)];
        let (text, ranges) = convert("\tab\n\tcd", &ranges, 2, true, 100).unwrap();
        assert_eq!(text, "  ab\n  cd");
        assert_eq!(ranges, [(7..9, true), (2..3, false)]);
    }
}
