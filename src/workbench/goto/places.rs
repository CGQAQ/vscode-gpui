//! The places that a name leads to, sorted by file and position.
use super::*;
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Places {
    pub list: Vec<Target>,
    /// The one that the extension named first.
    pub best: usize,
    /// Contents that the editor can't read itself.
    pub texts: std::collections::HashMap<PathBuf, SharedString>,
}

impl Places {
    /// The places of each file, which follow each other.
    pub fn files(&self) -> Vec<Range<usize>> {
        let mut files: Vec<Range<usize>> = vec![];
        for (ix, place) in self.list.iter().enumerate() {
            match files.last_mut() {
                Some(file) if self.list[file.start].path == place.path => file.end = ix + 1,
                _ => files.push(ix..ix + 1),
            }
        }
        files
    }

    /// How many there are, for a screen reader.
    pub fn words(&self) -> String {
        let path = |ix: usize| crate::remote::label(&self.list[ix].path);
        match (self.list.len(), self.files().len()) {
            (0, _) => "No results found".into(),
            (1, _) => format!("Found 1 symbol in {}", path(0)),
            (count, 1) => format!("Found {count} symbols in {}", path(0)),
            (count, files) => format!("Found {count} symbols in {files} files"),
        }
    }

    /// Which of the files a place is in.
    pub fn file_of(&self, place: usize) -> usize {
        let files = self.files();
        let found = files.iter().position(|file| file.contains(&place));
        found.unwrap_or(0)
    }

    /// The place that contains a position.
    pub fn at(&self, path: &Path, at: Pos) -> Option<usize> {
        self.list
            .iter()
            .position(|place| place.path == path && place.start <= at && at <= place.end)
    }

    /// The closest place, first by the folders in common and then by lines.
    pub fn nearest(&self, path: &Path, at: Pos) -> Option<usize> {
        let path = path.to_string_lossy();
        let rank = |place: &Target| {
            let common = path
                .chars()
                .zip(place.path.to_string_lossy().chars())
                .take_while(|(a, b)| a == b)
                .count();
            let lines = place.start.line.abs_diff(at.line);
            let columns = place.start.character.abs_diff(at.character);
            (std::cmp::Reverse(common), lines * 100 + columns)
        };
        (0..self.list.len()).min_by_key(|&ix| rank(&self.list[ix]))
    }

    /// The next or previous place, around the ends.
    pub fn step(&self, from: usize, back: bool) -> usize {
        let count = self.list.len().max(1);
        (from + if back { count - 1 } else { 1 }) % count
    }
}

/// A place as one row of text: what is before the name, without indentation
/// and from the start of a word on, and which part to highlight.
pub(in crate::workbench) fn preview(text: &str, place: &Target) -> (String, Range<usize>) {
    const BEFORE: usize = 8;
    let rope = Rope::from(text);
    let (start, end) = (place.start.byte(&rope), place.end.byte(&rope));
    let (start, end) = (start.min(end), start.max(end));
    let line = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let from = Pos {
        character: place.start.character.saturating_sub(BEFORE),
        ..place.start
    };
    let from = from.byte(&rope).clamp(line, start);
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let word = text[line..from]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_word(c))
        .last()
        .map_or(from, |(at, _)| line + at);
    let rest = text[end..].find('\n').map_or(text.len(), |at| end + at);
    let before = text[word..start].trim_start();
    let inside = text[start..end].replace('\n', " ");
    let highlight = before.len()..before.len() + inside.len();
    let after = text[end..rest].trim_end();
    (format!("{before}{inside}{after}"), highlight)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(line: usize, character: usize) -> Pos {
        Pos { line, character }
    }

    fn places(list: &[(&str, usize, usize)]) -> Places {
        let target = |&(path, line, character): &(&str, usize, usize)| Target {
            path: path.into(),
            start: pos(line, character),
            end: pos(line, character + 3),
        };
        Places {
            list: list.iter().map(target).collect(),
            best: 0,
            texts: Default::default(),
        }
    }

    #[test]
    fn places_belong_to_files_and_contain_both_ends() {
        let all = places(&[("/a/x", 1, 2), ("/a/x", 4, 0), ("/a/y", 0, 0)]);
        assert_eq!(all.files(), [0..2, 2..3]);
        assert_eq!(all.at(Path::new("/a/x"), pos(1, 2)), Some(0));
        assert_eq!(all.at(Path::new("/a/x"), pos(1, 5)), Some(0));
        assert_eq!(all.at(Path::new("/a/x"), pos(1, 6)), None);
        assert_eq!(all.at(Path::new("/a/y"), pos(4, 1)), None);
        assert!(Places::default().files().is_empty());
    }

    #[test]
    fn a_screen_reader_hears_how_many_places_there_are() {
        let words = |list: &[(&str, usize, usize)]| places(list).words();
        assert_eq!(words(&[]), "No results found");
        assert_eq!(words(&[("x", 1, 2)]), "Found 1 symbol in x");
        assert_eq!(words(&[("x", 1, 2), ("x", 4, 0)]), "Found 2 symbols in x");
        assert_eq!(
            words(&[("x", 1, 2), ("x", 4, 0), ("y", 0, 0)]),
            "Found 3 symbols in 2 files"
        );
    }

    #[test]
    fn the_nearest_place_is_in_the_closest_file() {
        let all = places(&[
            ("/a/b/x", 1, 0),
            ("/a/b/x", 9, 0),
            ("/a/b/x", 9, 30),
            ("/a/y", 0, 0),
        ]);
        let nearest = |path: &str, line, column| all.nearest(Path::new(path), pos(line, column));
        assert_eq!(nearest("/a/b/x", 8, 0), Some(1));
        assert_eq!(nearest("/a/b/x", 9, 20), Some(2));
        assert_eq!(nearest("/a/b/x", 3, 0), Some(0));
        assert_eq!(nearest("/a/b/other", 100, 0), Some(1));
        assert_eq!(nearest("/a/y", 50, 0), Some(3));
        assert_eq!(Places::default().nearest(Path::new("/a"), pos(0, 0)), None);
    }

    #[test]
    fn steps_go_around() {
        let all = places(&[("/a", 1, 0), ("/a", 2, 0), ("/b", 0, 0)]);
        assert_eq!(all.step(1, false), 2);
        assert_eq!(all.step(2, false), 0);
        assert_eq!(all.step(0, true), 2);
        assert_eq!(Places::default().step(0, true), 0);
    }

    #[test]
    fn a_row_starts_with_the_word_before_the_name() {
        let row = |text: &str, line, from, to| {
            let place = Target {
                path: "/a".into(),
                start: pos(line, from),
                end: pos(line, to),
            };
            let (text, marked) = preview(text, &place);
            (text[marked].to_owned(), text)
        };
        assert_eq!(
            row("one\n    let name = 1;  \n", 1, 8, 12),
            ("name".into(), "let name = 1;".into())
        );
        assert_eq!(
            row("let first = calculated(name);", 0, 23, 27),
            ("name".into(), "calculated(name);".into())
        );
        assert_eq!(row("😀 abc", 0, 3, 6), ("abc".into(), "😀 abc".into()));
        // The file has changed since.
        assert_eq!(row("ab", 7, 3, 6), (String::new(), "ab".into()));
    }
}
