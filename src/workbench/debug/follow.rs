//! Breakpoints stay with their line while the text changes, and show where
//! the debugger has set them. They come back with the window.
use super::*;
use document::Tracked;
use host::debug::Spot;

/// What is wrong with a breakpoint in a text that the debugger doesn't know.
const STALE: &str = "Unverified breakpoint. File is modified, please restart debug session.";

impl Breakpoint {
    fn spot(&self) -> Spot {
        Spot {
            line: self.line,
            column: self.column,
        }
    }

    /// Show the breakpoint where the debugger has set it. In a changed text
    /// that says nothing.
    fn settle(&mut self, is_stale: bool) {
        let asked = self.asked.take().unwrap_or(self.spot());
        let bound = self.bound.filter(|_| !is_stale);
        let shown = bound.unwrap_or(asked);
        self.is_stale = is_stale;
        self.asked = (shown != asked).then_some(asked);
        (self.line, self.column) = (shown.line, shown.column);
    }

    /// Whether the debugger can stop there, if it has said something.
    pub(in crate::workbench) fn works(&self) -> Option<bool> {
        self.verified.map(|on| on && !self.is_stale)
    }

    /// What the debugger says about it.
    pub(super) fn note(&self) -> Option<&str> {
        match self.verified {
            Some(_) if self.is_stale => Some(say(STALE)),
            _ => self.message.as_deref(),
        }
    }

    pub(super) fn unbind(&mut self) {
        self.verified = None;
        self.message = None;
        self.pending = false;
        self.bound = None;
        self.settle(false);
    }
}

/// Goes through the lines of a text, forward as long as the places do.
struct Lines<'a> {
    text: &'a str,
    row: usize,
    start: usize,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            row: 0,
            start: 0,
        }
    }

    fn next(&self) -> Option<usize> {
        let end = self.text[self.start..].find('\n');
        end.map(|at| self.start + at + 1)
    }

    fn back_from(&mut self, is_after: bool) {
        if is_after {
            (self.row, self.start) = (0, 0);
        }
    }

    /// The text of a line, and where it starts.
    fn at(&mut self, row: usize) -> Option<(usize, &'a str)> {
        self.back_from(self.row > row);
        while self.row < row {
            self.start = self.next()?;
            self.row += 1;
        }
        let end = self.next().map_or(self.text.len(), |next| next - 1);
        Some((self.start, &self.text[self.start..end]))
    }

    fn row_of(&mut self, at: usize) -> usize {
        self.back_from(self.start > at);
        while let Some(next) = self.next().filter(|next| *next <= at) {
            self.start = next;
            self.row += 1;
        }
        self.row
    }
}

/// The character that a breakpoint stays with. One for a whole line has the
/// first letter.
fn anchor(lines: &mut Lines, spot: Spot) -> Option<Range<usize>> {
    let (start, line) = lines.at(spot.line.checked_sub(1)?)?;
    let first = line.len() - line.trim_start().len();
    let at = match spot.column {
        Some(column) => {
            let mut units = 0;
            let mut letters = line.char_indices();
            letters
                .find(|(_, ch)| {
                    let is_there = units + 1 >= column;
                    units += ch.len_utf16();
                    is_there
                })
                .map_or(line.len(), |(at, _)| at)
        }
        None if first == line.len() => 0,
        None => first,
    };
    let size = line[at..].chars().next().map_or(0, char::len_utf8);
    Some(start + at..start + at + size)
}

impl Debugger {
    /// Move the breakpoints of a file with its text. Says whether any did,
    /// and whether they look different.
    fn follow(
        &mut self,
        path: &Path,
        (old, new): (&str, &str),
        edits: &Tracked,
        is_stale: bool,
    ) -> [bool; 2] {
        let (mut before, mut after) = (Lines::new(old), Lines::new(new));
        let mut moved = false;
        let looks = |point: &Breakpoint| (point.spot(), point.works());
        let mine = self.points.iter_mut().filter(|point| point.path == path);
        let mut mine: Vec<_> = mine.map(|point| (looks(point), None, point)).collect();
        for (_, spot, point) in &mut mine {
            let Some(range) = anchor(&mut before, point.spot()) else {
                continue;
            };
            let place = edits.mark(&range);
            moved |= place != range;
            let line = after.row_of(place.start) + 1;
            let column = point
                .column
                .map(|_| document::units(&new[after.start..place.start]) + 1);
            *spot = Some(Spot { line, column });
        }
        let mut changed = false;
        for (look, spot, point) in mine {
            if let Some(spot) = spot.filter(|_| moved) {
                (point.asked, point.bound) = (None, None);
                (point.line, point.column) = (spot.line, spot.column);
            }
            point.settle(is_stale);
            changed |= look != looks(point);
        }
        if changed {
            self.texts.take();
            self.sort_points();
        }
        [moved, changed]
    }

    pub(in crate::workbench) fn restore_points(&mut self, mut points: Vec<Breakpoint>) {
        let mut ids = HashSet::new();
        points
            .retain(|point| point.line > 0 && !point.id.is_empty() && ids.insert(point.id.clone()));
        for point in &mut points {
            // No debugger has seen it yet.
            point.verified = None;
            point.message = None;
            change::know(&point.id);
        }
        self.receive_points(points);
    }
}

impl Workbench {
    /// Whether a file has changes that are not saved.
    fn is_changed(&self, path: &Path) -> bool {
        let mut docs = self.tabs.iter().filter_map(Tab::doc);
        docs.any(|doc| doc.path.as_deref() == Some(path) && doc.dirty())
    }

    /// Look which files the debugger knows as they are.
    pub(super) fn settle_points(&mut self) {
        let mut files: HashMap<PathBuf, bool> = HashMap::new();
        for point in &self.debug.points {
            if !files.contains_key(&point.path) {
                files.insert(point.path.clone(), self.is_changed(&point.path));
            }
        }
        for point in &mut self.debug.points {
            point.settle(files[&point.path]);
        }
        self.debug.sort_points();
    }

    /// The text of a document has changed.
    pub(in crate::workbench) fn move_points(
        &mut self,
        ix: usize,
        old: &str,
        edits: &Tracked,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.tabs[ix].text() else {
            return;
        };
        let Some(path) = doc.source() else {
            return;
        };
        if !self.debug.points.iter().any(|point| point.path == path) {
            return;
        }
        let (path, new) = (path.to_owned(), doc.text.clone());
        let is_stale = self.is_changed(&path);
        // A cell has no file that is saved, so it waits for the next run.
        let later = is_stale || matches!(self.tabs[ix], Tab::Notebook(_));
        let [moved, changed] = self.debug.follow(&path, (old, &new), edits, is_stale);
        if moved {
            let points = self.debug.points_in(&path);
            self.send(
                json!({"type":"debug","action":"move","path":path,"points":points,"later":later}),
            );
        }
        if changed {
            self.sync_debug_markers(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "one\n  two ä(b)\n\nfour\n";

    fn at(line: usize, column: Option<usize>) -> Breakpoint {
        Breakpoint {
            column,
            ..Breakpoint::new("a.js".into(), line)
        }
    }

    /// Where breakpoints go when `old` becomes `new`.
    fn moves(points: Vec<Breakpoint>, old: &str, new: &str) -> Vec<(usize, Option<usize>)> {
        let mut debug = Debugger {
            points,
            ..Default::default()
        };
        let edits = Tracked::between(old, new);
        debug.follow(Path::new("a.js"), (old, new), &edits, true);
        let points = debug.points.iter();
        points.map(|point| (point.line, point.column)).collect()
    }

    #[test]
    fn breakpoints_go_with_their_line() {
        let all = || vec![at(1, None), at(2, None), at(2, Some(8)), at(4, None)];
        let stays = [(1, None), (2, None), (2, Some(8)), (4, None)];
        assert_eq!(moves(all(), TEXT, TEXT), stays);
        assert_eq!(moves(all(), TEXT, &format!("{TEXT}five\n")), stays);
        let above = moves(all(), TEXT, &format!("zero\n{TEXT}"));
        assert_eq!(above, [(2, None), (3, None), (3, Some(8)), (5, None)]);
        // A line that is split in front of its text takes the breakpoint along.
        let split = moves(all(), TEXT, &TEXT.replace("  two", "  \n  two"));
        assert_eq!(split, [(1, None), (3, None), (3, Some(8)), (5, None)]);
        let behind = moves(all(), TEXT, &TEXT.replace("ä(b)", "ä(b)\n"));
        assert_eq!(behind, [(1, None), (2, None), (2, Some(8)), (5, None)]);
        // The rest of a deleted line is where its text was.
        let gone = moves(all(), TEXT, &TEXT.replace("  two ä(b)\n\n", ""));
        assert_eq!(gone, [(1, None), (2, None), (2, None), (2, Some(1))]);
        let typed = moves(all(), TEXT, &TEXT.replace("two", "twenty"));
        assert_eq!(typed[2], (2, Some(11)));
        assert_eq!(moves(vec![at(40, None)], TEXT, "x"), [(40, None)]);
    }

    #[test]
    fn a_debugger_moves_a_breakpoint_until_the_text_changes() {
        let mut point = at(3, None);
        point.verified = Some(true);
        let bound = Spot {
            line: 4,
            column: Some(1),
        };
        point.bound = Some(bound);
        point.settle(false);
        assert_eq!((point.line, point.column), (4, Some(1)));
        // It is kept and sent where the user has set it.
        let saved = json!(point);
        assert_eq!((&saved["line"], saved.get("column")), (&json!(3), None));
        assert_eq!(point.works(), Some(true));
        let mut debug = Debugger {
            points: vec![point],
            ..Default::default()
        };
        let path = Path::new("a.js");
        let new = format!("{TEXT}more");
        let edits = Tracked::between(TEXT, &new);
        let [moved, changed] = debug.follow(path, (TEXT, &new), &edits, true);
        assert!(!moved && changed);
        assert_eq!(
            (debug.points[0].line, debug.points[0].works()),
            (3, Some(false))
        );
        assert_eq!(debug.points[0].note(), Some(STALE));
        // Once more as before.
        let edits = Tracked::between(&new, TEXT);
        debug.follow(path, (&new, TEXT), &edits, false);
        assert_eq!(
            (debug.points[0].line, debug.points[0].works()),
            (4, Some(true))
        );
        let above = format!("\n{TEXT}");
        let edits = Tracked::between(TEXT, &above);
        assert_eq!(
            debug.follow(path, (TEXT, &above), &edits, true),
            [true, true]
        );
        assert_eq!(debug.points[0].spot().line, 5);
        debug.points[0].unbind();
        assert_eq!((debug.points[0].line, debug.points[0].works()), (5, None));
    }

    #[test]
    fn breakpoints_come_back_without_what_a_debugger_said() {
        let mut point = at(3, Some(2));
        point.verified = Some(true);
        point.message = Some("bound".into());
        point.condition = Some("x > 1".into());
        let mut debug = Debugger::default();
        let rows = [point.clone(), point, at(1, None)];
        let next = rows[2].id.clone();
        let rows: Vec<Breakpoint> = serde_json::from_value(json!(rows)).unwrap();
        debug.restore_points(rows);
        assert_eq!(debug.points.len(), 2);
        assert_eq!(debug.points[1].spot().column, Some(2));
        assert_eq!(debug.points[1].condition.as_deref(), Some("x > 1"));
        assert!(
            debug
                .points
                .iter()
                .all(|p| p.verified.is_none() && p.message.is_none())
        );
        // Other tests take numbers at the same time.
        change::know("native-point-90000");
        let id = at(1, None).id;
        let number = id.strip_prefix("native-point-").unwrap();
        assert!(number.parse::<u64>().unwrap() > 90000);
        assert_ne!(id, next);
    }
}
