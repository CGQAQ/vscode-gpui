//! Results that a person takes out of a Search Editor.
use super::*;
use std::ops::Range;

pub(in crate::workbench) const REMOVE: &str = "search.searchEditor.action.deleteFileResults";
/// Only for tests of extensions: nothing is left to save.
pub(in crate::workbench) const CLEAN: &str = "cleanSearchEditorState";

/// Which matches belong to the file of a row.
fn file_of(rows: &[Row], row: usize) -> Option<Range<usize>> {
    let header = rows
        .get(..=row)?
        .iter()
        .rfind(|row| matches!(row, Row::File { .. }));
    match header? {
        Row::File { first, count } => Some(*first..first + count),
        _ => None,
    }
}

/// The lines of the other files, which count from their own first match.
fn without(lines: &mut Vec<SourceLine>, gone: &Range<usize>) {
    lines.retain(|line| !gone.contains(&line.file));
    for line in lines.iter_mut().filter(|line| line.file >= gone.end) {
        line.file -= gone.len();
    }
}

impl Editor {
    /// Takes the results of the chosen file away. False without any.
    pub(super) fn remove_file(&mut self) -> bool {
        let Some(gone) = self.selected.and_then(|row| file_of(&self.rows, row)) else {
            return false;
        };
        let header = |row: &Row| matches!(row, Row::File { first, .. } if *first == gone.start);
        let at = self.rows.iter().position(header).unwrap_or(0);
        without(&mut self.lines, &gone);
        self.search.matches.drain(gone);
        self.search.files = self.search.files.saturating_sub(1);
        self.rows = result_rows(&self.search.matches, &self.lines);
        // The next file takes the place, or else the last match.
        let next = next_row(&self.rows, at.checked_sub(1), false, false);
        self.selected = next
            .filter(|row| {
                self.rows
                    .get(*row)
                    .is_some_and(|row| matches!(row, Row::Hit(_)))
            })
            .or_else(|| next_row(&self.rows, None, true, false));
        self.trimmed = true;
        self.dirty = self.path().is_some();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_files_keep_their_lines() {
        let line = |file, number| SourceLine {
            file,
            number,
            matched: true,
            text: String::new(),
        };
        let mut lines = vec![line(0, 1), line(0, 2), line(2, 5), line(3, 7)];
        let rows = [
            Row::File { first: 0, count: 2 },
            Row::Hit(0),
            Row::Hit(1),
            Row::File { first: 2, count: 1 },
            Row::Hit(2),
            Row::File { first: 3, count: 1 },
            Row::Hit(3),
        ];
        assert_eq!(
            [file_of(&rows, 1), file_of(&rows, 3), file_of(&rows, 9)],
            [Some(0..2), Some(2..3), None]
        );
        without(&mut lines, &(0..2));
        let left: Vec<_> = lines.iter().map(|line| (line.file, line.number)).collect();
        assert_eq!(left, [(0, 5), (1, 7)]);
    }
}
