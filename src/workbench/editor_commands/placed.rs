//! Cursors that go where the arguments of a command say, as the mouse puts
//! them. Extensions use these commands.
use super::*;
use cursor_motion::words::{Kind, classify};

#[derive(Debug, PartialEq)]
pub(super) enum Placed {
    /// Adds a cursor, or takes away the one that is there.
    Create { at: Pos, line: bool },
    /// Selects words with the last cursor.
    Word(Pos),
    /// Selects a box up to a visible column.
    Columns {
        at: Pos,
        column: usize,
        extends: bool,
    },
}

pub(super) fn handles(id: &str) -> bool {
    matches!(id, "createCursor" | "lastCursorWordSelect" | "columnSelect")
}

impl Placed {
    /// Without a place these commands do nothing.
    pub fn parse(id: &str, args: &Value) -> Option<Self> {
        let number = |value: &Value| Some((value.as_f64()?.max(1.) as usize) - 1);
        let position = &args["position"];
        let at = Pos {
            line: number(&position["lineNumber"])?,
            character: number(&position["column"])?,
        };
        Some(match id {
            "createCursor" => Self::Create {
                at,
                line: args["wholeLine"] == true,
            },
            "lastCursorWordSelect" => Self::Word(at),
            "columnSelect" if args["viewPosition"].is_object() => Self::Columns {
                at,
                column: number(&args["mouseColumn"])?,
                extends: args["doColumnSelect"] == true,
            },
            _ => return None,
        })
    }
}

pub(super) fn toggle(text: &str, mut ranges: Ranges, at: usize, whole_line: bool) -> Ranges {
    let new = match whole_line {
        true => {
            let line = edits::line(text, at);
            line.start..(line.end + 1).min(text.len())
        }
        false => at..at,
    };
    let is_there =
        |(range, _): &(Range<usize>, bool)| range.start <= new.end && new.end <= range.end;
    match ranges
        .iter()
        .position(is_there)
        .filter(|_| ranges.len() > 1)
    {
        Some(ix) => drop(ranges.remove(ix)),
        None => ranges.push((new, false)),
    }
    ranges
}

/// The words of a line and what separates them, without the spaces.
fn runs(line: &str, separators: &str) -> Vec<(Range<usize>, bool)> {
    let mut runs: Vec<(Range<usize>, bool)> = vec![];
    for (at, ch) in line.char_indices() {
        let kind = classify(ch, separators);
        if !matches!(kind, Kind::Regular | Kind::Separator) {
            continue;
        }
        let (is_word, end) = (kind == Kind::Regular, at + ch.len_utf8());
        match runs.last_mut() {
            Some((run, was_word)) if run.end == at && *was_word == is_word => run.end = end,
            _ => runs.push((at..end, is_word)),
        }
    }
    runs
}

/// Selects the word at a place, or goes on with a selection up to there.
pub(super) fn select_word(
    text: &str,
    selection: &(Range<usize>, bool),
    at: usize,
    separators: &str,
) -> (Range<usize>, bool) {
    let line = edits::line(text, at);
    let runs = runs(&text[line.clone()], separators);
    let place = at - line.start;
    let whole = |run: Range<usize>| line.start + run.start..line.start + run.end;
    if !selection.0.is_empty() {
        let anchor = if selection.1 {
            selection.0.end
        } else {
            selection.0.start
        };
        let inside = |(run, is_word): &&(Range<usize>, bool)| {
            *is_word && run.start < place && place < run.end
        };
        let word = runs
            .iter()
            .find(inside)
            .map_or(at..at, |(run, _)| whole(run.clone()));
        return match at < anchor {
            true => (word.start..anchor, true),
            false if at == anchor => (at..at, false),
            false => (anchor..word.end, false),
        };
    }
    let touches = |(run, is_word): &&(Range<usize>, bool)| {
        run.start < place && (place < run.end || *is_word && place == run.end)
    };
    let found = runs.iter().find(touches);
    let found = found.or_else(|| runs.iter().find(|(run, _)| run.start == place));
    let run = found.map_or_else(
        || {
            // The space between two words.
            let before = runs.iter().rfind(|(run, _)| run.end <= place);
            let after = runs.iter().find(|(run, _)| run.start > place);
            before.map_or(0, |(run, _)| run.end)..after.map_or(line.len(), |(run, _)| run.start)
        },
        |(run, _)| run.clone(),
    );
    (whole(run), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_comes_from_the_arguments() {
        let at = Pos {
            line: 1,
            character: 3,
        };
        let place = json!({"position":{"lineNumber":2,"column":4},"viewPosition":{"lineNumber":2,"column":4},
            "mouseColumn":9,"wholeLine":true});
        assert_eq!(
            Placed::parse("createCursor", &place),
            Some(Placed::Create { at, line: true })
        );
        assert_eq!(
            Placed::parse("lastCursorWordSelect", &place),
            Some(Placed::Word(at))
        );
        let columns = Placed::Columns {
            at,
            column: 8,
            extends: false,
        };
        assert_eq!(Placed::parse("columnSelect", &place), Some(columns));
        for args in [Value::Null, json!({"position":{"lineNumber":"x"}})] {
            assert_eq!(Placed::parse("createCursor", &args), None);
        }
    }

    #[test]
    fn a_second_cursor_at_a_place_goes_away() {
        let text = "one\ntwo\nthree";
        let one = toggle(text, vec![(0..0, false)], 5, false);
        assert_eq!(one, [(0..0, false), (5..5, false)]);
        assert_eq!(toggle(text, one.clone(), 5, false), [(0..0, false)]);
        assert_eq!(toggle(text, vec![(5..5, false)], 5, false).len(), 2);
        let line = toggle(text, vec![(0..0, false)], 5, true);
        assert_eq!(line[1], (4..8, false));
        assert_eq!(toggle(text, line, 5, true), [(0..0, false)]);
    }

    #[test]
    fn words_and_spaces_are_selected_whole() {
        let text = "x\nfoo(bar)  baz";
        let select = |at| select_word(text, &(0..0, false), at, "()").0;
        assert_eq!(
            [select(2), select(4), select(5), select(6)],
            [2..5, 2..5, 2..5, 6..9]
        );
        assert_eq!(
            [select(10), select(11), select(15)],
            [10..12, 10..12, 12..15]
        );
    }

    #[test]
    fn a_selection_goes_on_by_words() {
        let text = "one two three";
        let select = |selection, at| select_word(text, &selection, at, "");
        assert_eq!(select((4..7, false), 10), (4..13, false));
        assert_eq!(select((4..7, true), 1), (0..7, true));
        assert_eq!(select((4..7, false), 8), (4..8, false));
    }
}
