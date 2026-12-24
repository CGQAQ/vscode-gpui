//! Answers to programs that ask what this terminal can do.
use vt100::Screen;

/// What the answers depend on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Facts {
    /// Pictures are shown.
    pub pictures: bool,
    /// Width and height of a cell in pixels.
    pub cell: (u16, u16),
}

impl Default for Facts {
    fn default() -> Self {
        Self {
            pictures: false,
            cell: (8, 16),
        }
    }
}

/// `prefix` and `ending` are the letters around the numbers.
pub(super) fn answer(
    screen: &Screen,
    facts: Facts,
    prefix: Option<u8>,
    params: &[&[u16]],
    ending: char,
) -> Option<String> {
    let number = |ix: usize| params.get(ix).and_then(|param| param.first()).copied();
    let first = number(0).unwrap_or(0);
    let ((rows, cols), (wide, high)) = (screen.size(), facts.cell);
    let pixels = |cells: u16, cell: u16| u32::from(cells) * u32::from(cell);
    Some(match (prefix, ending, first) {
        // A VT100 with more letters, or one that has pictures and colors.
        (None, 'c', 0) if facts.pictures => "\x1b[?62;4;9;22c".into(),
        (None, 'c', 0) => "\x1b[?1;2c".into(),
        (Some(b'>'), 'c', 0) => "\x1b[>0;276;0c".into(),
        (None, 'n', 5) => "\x1b[0n".into(),
        (None, 'n', 6) => {
            let (row, col) = screen.cursor_position();
            format!("\x1b[{};{}R", row + 1, (col + 1).min(cols))
        }
        (None, 't', 14) => format!("\x1b[4;{};{}t", pixels(rows, high), pixels(cols, wide)),
        (None, 't', 16) => format!("\x1b[6;{high};{wide}t"),
        (None, 't', 18) => format!("\x1b[8;{rows};{cols}t"),
        // How many colors and pixels a picture can have.
        (Some(b'?'), 'S', 1) if facts.pictures => "\x1b[?1;0;256S".into(),
        (Some(b'?'), 'S', 2) if facts.pictures => {
            let (wide, high) = (pixels(cols, wide), pixels(rows, high));
            format!("\x1b[?2;0;{wide};{high}S")
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_get_the_answers_of_xterm() {
        let mut parser = vt100::Parser::new(24, 80, 0);
        parser.process(b"\x1b[3;5H");
        let screen = parser.screen();
        let ask = |pictures, prefix, first: u16, ending| {
            let facts = Facts {
                pictures,
                cell: (9, 20),
            };
            answer(screen, facts, prefix, &[&[first]], ending)
        };
        for (prefix, first, ending, text) in [
            (None, 0, 'c', "\x1b[?1;2c"),
            (Some(b'>'), 0, 'c', "\x1b[>0;276;0c"),
            (None, 5, 'n', "\x1b[0n"),
            (None, 6, 'n', "\x1b[3;5R"),
            (None, 14, 't', "\x1b[4;480;720t"),
            (None, 16, 't', "\x1b[6;20;9t"),
            (None, 18, 't', "\x1b[8;24;80t"),
        ] {
            assert_eq!(ask(false, prefix, first, ending).as_deref(), Some(text));
        }
        assert_eq!(ask(true, None, 0, 'c').as_deref(), Some("\x1b[?62;4;9;22c"));
        assert_eq!(
            ask(true, Some(b'?'), 2, 'S').as_deref(),
            Some("\x1b[?2;0;720;480S")
        );
        assert_eq!(ask(false, Some(b'?'), 1, 'S'), None);
        assert_eq!(ask(true, Some(b'='), 0, 'c'), None);
        assert_eq!(ask(true, None, 1, 'c'), None);
        // Nobody needs an answer to these.
        assert_eq!(ask(true, None, 22, 't'), None);
    }
}
