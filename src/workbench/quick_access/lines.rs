//! `:` goes to a line and column, and `::` to a place that is counted in
//! characters. Negative numbers count from the end.
use super::*;
use crate::workbench::cursor_motion::{column_at, column_of};

pub const OFFSET: &str = "workbench.action.gotoOffset";
const NO_EDITOR: &str = "Open a text editor first to go to a line or an offset.";

#[derive(Debug, PartialEq)]
struct Target {
    label: String,
    at: Option<Pos>,
}

struct Text<'a> {
    text: &'a str,
    crlf: bool,
    tab: usize,
    /// Count characters from zero.
    zero: bool,
}

/// The number at the start, like `parseInt` reads it.
fn number(text: &str) -> Option<i64> {
    let text = text.trim();
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let end = digits.find(|c: char| !c.is_ascii_digit());
    let digits = &digits[..end.unwrap_or(digits.len())];
    if digits.is_empty() {
        return None;
    }
    let value = digits.parse().unwrap_or(i64::MAX / 2);
    Some(if text.starts_with('-') { -value } else { value })
}

impl Text<'_> {
    fn lines(&self) -> impl Iterator<Item = &str> {
        self.text.split('\n')
    }

    /// `typed` comes without the first colon.
    fn target(&self, typed: &str) -> Target {
        match typed.trim().strip_prefix(':') {
            Some(typed) => self.offset(typed),
            None => self.line(typed.trim()),
        }
    }

    fn offset(&self, typed: &str) -> Target {
        let gap = 1 + usize::from(self.crlf);
        let length = |line: &str| line.encode_utf16().count();
        let count = self.lines().map(|line| length(line) + gap).sum::<usize>() - gap;
        let count = count as i64;
        let Some(number) = number(typed) else {
            let label = match self.zero {
                true => format!(
                    "Type a character position to go to (from 0 to {}).",
                    count - 1
                ),
                false => format!("Type a character position to go to (from 1 to {count})."),
            };
            return Target { label, at: None };
        };
        let mut offset = number;
        if !self.zero {
            offset -= number.signum();
        }
        if number < 0 {
            offset += count;
        }
        let mut rest = offset.clamp(0, count) as usize;
        let mut at = Pos::default();
        for (line, text) in self.lines().enumerate() {
            let length = length(text);
            at = Pos {
                line,
                character: rest.min(length),
            };
            if rest < length + gap {
                break;
            }
            rest -= length + gap;
        }
        self.arrive(at)
    }

    fn arrive(&self, at: Pos) -> Target {
        let text = self.lines().nth(at.line).unwrap_or_default();
        let column = column_of(text, at.character, self.tab) + 1;
        Target {
            label: format!(
                "Press 'Enter' to go to line {} at column {column}.",
                at.line + 1
            ),
            at: Some(at),
        }
    }

    fn line(&self, typed: &str) -> Target {
        let mut parts = typed.split([',', ':', '#']);
        let count = self.lines().count() as i64;
        let Some(line) = parts.next().and_then(number) else {
            let label = format!("Type a line number to go to (from 1 to {count}).");
            return Target { label, at: None };
        };
        let line = if line >= 0 { line } else { count + 1 + line };
        let line = line.clamp(1, count);
        let text = self.lines().nth(line as usize - 1).unwrap_or_default();
        let most = column_of(text, usize::MAX, self.tab) as i64 + 1;
        let start = Pos {
            line: line as usize - 1,
            character: 0,
        };
        let part = parts.next();
        let Some(column) = part.and_then(number) else {
            let more = match part {
                Some(_) => format!("a column number (from 1 to {most})"),
                None => "colon : to add a column number".into(),
            };
            return Target {
                label: format!("Press 'Enter' to go to line {line} or enter {more}."),
                at: Some(start),
            };
        };
        let column = if column >= 0 { column } else { most + column };
        let column = column.clamp(1, most);
        let character = column_at(text, column as usize - 1, self.tab);
        let label = format!("Press 'Enter' to go to line {line} at column {column}.");
        Target {
            label,
            at: Some(Pos { character, ..start }),
        }
    }
}

impl Workbench {
    pub(super) fn list_line(&mut self, text: &str, cx: &mut Context<Self>) {
        let typed = text.strip_prefix(':').unwrap_or(text);
        let tab = self.tabs.get(self.active);
        let target = tab.and_then(|tab| {
            let editor = match tab {
                Tab::Diff(diff, _) => diff.modified_text().map(|doc| &doc.editor),
                tab => tab.editor(),
            };
            let editor = editor?.read(cx);
            let text = Text {
                text: &editor.value(),
                crlf: tab.doc().is_some_and(|doc| doc.crlf),
                tab: tab.doc().map_or(4, |doc| doc.indent.editor().tab_size),
                zero: self.quick.stored.zero_offset,
            };
            Some(text.target(typed))
        });
        let mut list = List::default();
        match target {
            Some(target) => {
                let row = target.at.map_or(Row::Note, Row::Line);
                list.add(row, target.label, "");
            }
            None => list.add(Row::Note, NO_EDITOR, ""),
        }
        if list.rows == [Row::Note] {
            self.found.marks.point_away();
        }
        self.show_rows(list, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Text<'_> {
        Text {
            text,
            crlf: false,
            tab: 4,
            zero: false,
        }
    }

    fn at(line: usize, character: usize) -> Option<Pos> {
        Some(Pos { line, character })
    }

    #[test]
    fn lines_and_columns_are_clipped_and_count_from_the_end() {
        let text = text("one\n\ttwo 😀\n\nfour");
        assert_eq!(text.target("2").at, at(1, 0));
        assert!(text.target("2").label.contains("colon"));
        assert!(text.target("2:").label.contains("from 1 to 11"));
        // A tab is as wide as it looks.
        assert_eq!(text.target("2:5").at, at(1, 1));
        assert_eq!(text.target("2,9").at, at(1, 5));
        assert_eq!(text.target("2#-1").at, at(1, 5));
        assert_eq!(text.target("99:99").at, at(3, 4));
        assert_eq!(text.target("0").at, at(0, 0));
        assert_eq!(text.target("-1").at, at(3, 0));
        assert_eq!(text.target("-9:-9").at, at(0, 0));
        let none = text.target("x");
        assert_eq!(none.at, None);
        assert_eq!(none.label, "Type a line number to go to (from 1 to 4).");
        assert_eq!(text.target("").at, None);
        let most = "99999999999999999999999";
        assert_eq!(text.target(most).at, at(3, 0));
    }

    #[test]
    fn offsets_count_line_ends_like_the_file() {
        let mut text = text("ab\ncd😀e");
        assert_eq!(text.target(":1").at, at(0, 0));
        assert_eq!(text.target(":4").at, at(1, 0));
        assert_eq!(text.target(":3").at, at(0, 2));
        assert_eq!(text.target(":-1").at, at(1, 5));
        assert_eq!(text.target(":-99").at, at(0, 0));
        assert_eq!(text.target(":99").at, at(1, 5));
        assert!(text.target(":").label.ends_with("(from 1 to 8)."));
        assert!(text.target(":6").label.contains("line 2 at column 3"));
        text.crlf = true;
        assert_eq!(text.target(":5").at, at(1, 0));
        text.zero = true;
        assert_eq!(text.target(":4").at, at(1, 0));
        assert!(text.target(": ").label.ends_with("(from 0 to 8)."));
    }
}
