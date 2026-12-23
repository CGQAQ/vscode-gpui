//! The text of a terminal without colors, one line for each line of output,
//! to read it somewhere else.
use super::{Terminal, buffer::Buffer};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plain {
    pub text: String,
    /// The row of the terminal in which each line begins. Rows keep their
    /// numbers while new ones come.
    pub rows: Vec<u64>,
    /// The lines with commands. Without shell integration these are the lines
    /// in which Enter was pressed.
    pub commands: Vec<(usize, String)>,
}

impl Plain {
    /// The line that has this row now, or the one that follows it.
    pub fn line_of(&self, row: u64) -> usize {
        let after = self.rows.partition_point(|first| *first <= row);
        after.saturating_sub(1)
    }
}

impl Buffer {
    fn plain(&mut self) -> Plain {
        let (mut row, newest) = (self.oldest(), self.newest());
        let mut rows = vec![];
        let mut lines = vec![];
        while row <= newest {
            let line = self.whole_line(row);
            let next = line.end.0 + 1;
            rows.push(row);
            lines.push(self.text(line).trim_end().to_owned());
            row = next;
        }
        let used = lines.iter().rposition(|line| !line.is_empty());
        let used = used.map_or(0, |last| last + 1);
        lines.truncate(used);
        rows.truncate(used);
        let mut plain = Plain {
            rows,
            ..Default::default()
        };
        for (row, text) in self.marks().placed() {
            let line = plain.line_of(row);
            if plain.rows.get(line).is_some_and(|first| *first <= row) {
                let text = text.unwrap_or_else(|| lines[line].clone());
                plain.commands.push((line, text));
            }
        }
        plain.text = lines.join("\n");
        plain
    }
}

impl Terminal {
    pub fn plain(&self) -> Plain {
        self.buffer().plain()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(rows: u16, cols: u16) -> Buffer {
        Buffer::new(rows, cols, 100, std::sync::mpsc::channel().0)
    }

    #[test]
    fn wrapped_rows_are_one_line_and_empty_ones_at_the_end_go() {
        let mut b = buffer(3, 6);
        b.process(b"one\r\n12345678\r\n\r\n\x1b[31mred\x1b[0m\r\n\r\n");
        let plain = b.plain();
        assert_eq!(plain.text, "one\n12345678\n\nred");
        let first = plain.rows[0];
        let rows: Vec<_> = plain.rows.iter().map(|row| row - first).collect();
        assert_eq!(rows, [0, 1, 3, 4]);
        assert_eq!(plain.line_of(first + 2), 1);
        assert_eq!(plain.commands, []);
    }

    #[test]
    fn commands_have_the_lines_of_their_prompts() {
        let mut b = buffer(3, 20);
        for name in ["make", "ls"] {
            let text = format!(
                "\x1b]633;A\x07$ \x1b]633;B\x07{name}\r\n\x1b]633;C\x07out\r\n\x1b]633;D;0\x07"
            );
            b.process(text.as_bytes());
        }
        b.process(b"\x1b]633;A\x07$ \x1b]633;B\x07");
        let plain = b.plain();
        assert_eq!(plain.text, "$ make\nout\n$ ls\nout\n$");
        assert_eq!(plain.commands, [(0, "make".into()), (2, "ls".into())]);
    }

    #[test]
    fn an_empty_terminal_has_no_lines() {
        assert_eq!(buffer(3, 20).plain(), Plain::default());
    }
}
