//! The rows of the view over already-filtered diagnostics: files with their
//! problems, or a table of problems. A row only carries indexes into the
//! latest host snapshot, never a copy of it.
use super::filter::Rows;
use crate::host::Problem;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug)]
pub(in crate::workbench) enum Row {
    File {
        first: usize,
        count: usize,
        expanded: bool,
    },
    Marker {
        index: usize,
        /// The row of the file. A table has none.
        parent: Option<usize>,
        /// Whether the places below it show, if it has any.
        open: Option<bool>,
        /// Whether all lines of the message show, if there are several.
        lines: Option<bool>,
    },
    /// One more line of the message above.
    Line {
        index: usize,
        line: usize,
        marker: usize,
    },
    /// Another place that has to do with the problem.
    Related {
        index: usize,
        place: usize,
        marker: usize,
    },
}

/// What a row stands for. This survives a new list of problems.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Key {
    File(PathBuf),
    Marker(u64),
    Related(u64, usize),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Move {
    Select(usize),
    Toggle(usize),
}

/// Rows that Page Up and Page Down pass over.
const PAGE: usize = 10;

#[derive(Default)]
pub(in crate::workbench) struct Tree {
    pub rows: Vec<Row>,
    /// The row with the cursor.
    pub selected: Option<usize>,
    pub first_marker: Option<usize>,
    pub table: bool,
    /// Whether long messages show only their first line.
    single: bool,
    /// The problems whose message shows the other way.
    turned: HashSet<u64>,
    keys: Vec<Key>,
    closed: HashSet<Key>,
    chosen: HashSet<Key>,
    /// Where a selection of several rows starts.
    base: Option<Key>,
    anchor: Option<(PathBuf, Key)>,
}

impl Tree {
    pub fn marker(&self, row: usize) -> Option<usize> {
        match *self.rows.get(row)? {
            Row::Marker { index, .. } | Row::Line { index, .. } => Some(index),
            Row::File { .. } | Row::Related { .. } => None,
        }
    }

    pub fn initial(&self) -> Option<usize> {
        self.first_marker
            .or_else(|| (!self.rows.is_empty()).then_some(0))
    }

    fn index(&self, row: usize) -> usize {
        match self.rows[row] {
            Row::File { first, .. } => first,
            Row::Marker { index, .. } | Row::Line { index, .. } | Row::Related { index, .. } => {
                index
            }
        }
    }

    /// The first line of a message stands for all of it.
    fn whole(&self, row: usize) -> usize {
        match self.rows.get(row) {
            Some(Row::Line { marker, .. }) => *marker,
            _ => row,
        }
    }

    pub fn is_chosen(&self, row: usize) -> bool {
        self.keys
            .get(row)
            .is_some_and(|key| self.chosen.contains(key))
    }

    pub fn many(&self) -> bool {
        self.chosen.len() > 1
    }

    /// The chosen rows in order.
    pub fn choice(&self) -> impl Iterator<Item = usize> {
        (0..self.rows.len())
            .filter(|&row| !matches!(self.rows[row], Row::Line { .. }) && self.is_chosen(row))
    }

    fn put_cursor(&mut self, row: usize, items: &[Problem]) {
        self.selected = Some(row);
        let path = items[self.index(row)].path.clone();
        self.anchor = Some((path, self.keys[row].clone()));
    }

    /// Move only the cursor inside a selection.
    pub fn move_to(&mut self, row: usize, items: &[Problem]) {
        self.put_cursor(self.whole(row), items);
    }

    pub fn select(&mut self, row: usize, items: &[Problem]) {
        let row = self.whole(row);
        if row < self.rows.len() {
            self.put_cursor(row, items);
            self.chosen = HashSet::from([self.keys[row].clone()]);
            self.base = Some(self.keys[row].clone());
        }
    }

    /// Add a row to the selection, or take it out.
    pub fn also(&mut self, row: usize, items: &[Problem]) {
        let row = self.whole(row);
        if row >= self.rows.len() {
            return;
        }
        self.put_cursor(row, items);
        let key = self.keys[row].clone();
        self.base = Some(key.clone());
        if !self.chosen.remove(&key) {
            self.chosen.insert(key);
        }
    }

    /// Select everything between the first chosen row and this one.
    pub fn up_to(&mut self, row: usize, items: &[Problem]) {
        let row = self.whole(row);
        if row >= self.rows.len() {
            return;
        }
        let base = self.base.as_ref();
        let base = base.and_then(|base| self.keys.iter().position(|key| key == base));
        let base = base.unwrap_or(row);
        self.put_cursor(row, items);
        self.chosen = (self.keys[base.min(row)..=base.max(row)].iter())
            .cloned()
            .collect();
        self.base = Some(self.keys[base].clone());
    }

    pub fn choose_all(&mut self, items: &[Problem]) {
        if self.selected.is_none()
            && let Some(row) = self.initial()
        {
            self.select(row, items);
        }
        self.chosen = self.keys.iter().cloned().collect();
    }

    fn anchored(&self) -> Option<usize> {
        let (path, wanted) = self.anchor.as_ref()?;
        // Actions always use the new snapshot's model version, never the
        // remembered one.
        if let Some(row) = self.keys.iter().position(|key| key == wanted) {
            return Some(row);
        }
        let row = self.file_row(path)?;
        match self.rows[row] {
            Row::File { expanded: true, .. } => Some(row + 1),
            _ => Some(row),
        }
    }

    fn file_row(&self, path: &Path) -> Option<usize> {
        let is_file = |key: &Key| matches!(key, Key::File(file) if file == path);
        self.keys.iter().position(is_file)
    }

    fn push(&mut self, row: Row, key: Key) {
        self.rows.push(row);
        self.keys.push(key);
    }

    fn push_marker(
        &mut self,
        index: usize,
        parent: Option<usize>,
        found: &Rows,
        problem: &Problem,
    ) {
        let id = found.ids[index];
        let hidden = found.hidden_places.get(&index);
        let marker = self.rows.len();
        let key = Key::Marker(id);
        self.first_marker.get_or_insert(marker);
        if parent.is_none() {
            let row = Row::Marker {
                index,
                parent,
                open: None,
                lines: None,
            };
            return self.push(row, key);
        }
        let count = problem.message.lines().count();
        let lines = (count > 1).then(|| self.single == self.turned.contains(&id));
        let open = (!problem.related.is_empty()).then(|| !self.closed.contains(&key));
        let row = Row::Marker {
            index,
            parent,
            open,
            lines,
        };
        self.push(row, key.clone());
        if lines == Some(true) {
            for line in 1..count {
                let row = Row::Line {
                    index,
                    line,
                    marker,
                };
                self.push(row, key.clone());
            }
        }
        if open == Some(true) {
            for place in 0..problem.related.len() {
                if hidden.is_some_and(|hidden| hidden.contains(&place)) {
                    continue;
                }
                let row = Row::Related {
                    index,
                    place,
                    marker,
                };
                self.push(row, Key::Related(id, place));
            }
        }
    }

    pub fn rebuild(&mut self, items: &[Problem], found: &Rows, focused: bool) {
        // Keep collapse through filtering, but forget files that leave the
        // actual diagnostic collection. Full paths distinguish workspace roots.
        if !self.closed.is_empty() || !self.turned.is_empty() {
            let files: HashSet<&Path> = items.iter().map(|p| p.path.as_path()).collect();
            let ids: HashSet<u64> = found.ids.iter().copied().collect();
            self.turned.retain(|id| ids.contains(id));
            self.closed.retain(|key| match key {
                Key::File(path) => files.contains(path.as_path()),
                Key::Marker(id) | Key::Related(id, _) => ids.contains(id),
            });
        }
        self.rows.clear();
        self.keys.clear();
        self.first_marker = None;
        if self.table {
            for &index in &found.indices {
                self.push_marker(index, None, found, &items[index]);
            }
        } else {
            self.group(items, found);
        }
        self.selected = None;
        let kept = self.anchored();
        if (focused || self.anchor.is_some())
            && let Some(row) = kept.or_else(|| self.initial())
        {
            let same = (self.anchor.as_ref()).is_some_and(|(_, key)| self.keys[row] == *key);
            if same && self.many() {
                self.put_cursor(row, items);
                let keys: HashSet<&Key> = self.keys.iter().collect();
                self.chosen.retain(|key| keys.contains(key));
            } else {
                self.select(row, items);
            }
        } else {
            self.chosen.clear();
            if items.is_empty() {
                self.anchor = None;
            }
        }
    }

    fn group(&mut self, items: &[Problem], found: &Rows) {
        // First appearance in severity-sorted matches determines group order.
        let mut files: HashMap<&Path, usize> = HashMap::new();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for &index in &found.indices {
            let group = *files.entry(&items[index].path).or_insert_with(|| {
                groups.push(vec![]);
                groups.len() - 1
            });
            groups[group].push(index);
        }
        for group in groups {
            let first = group[0];
            let key = Key::File(items[first].path.clone());
            let expanded = !self.closed.contains(&key);
            let parent = self.rows.len();
            let row = Row::File {
                first,
                count: group.len(),
                expanded,
            };
            self.push(row, key);
            if expanded {
                for index in group {
                    self.push_marker(index, Some(parent), found, &items[index]);
                }
            }
        }
    }

    /// Open or close a file, or the places of a problem.
    pub fn toggle(&mut self, row: usize, items: &[Problem], found: &Rows) {
        let row = self.whole(row);
        let open = match self.rows.get(row) {
            Some(Row::File { expanded, .. }) => *expanded,
            Some(Row::Marker {
                open: Some(open), ..
            }) => *open,
            _ => return,
        };
        let key = self.keys[row].clone();
        if open {
            self.closed.insert(key);
        } else {
            self.closed.remove(&key);
        }
        self.select(row, items);
        self.rebuild(items, found, true);
    }

    pub fn expand_all(&mut self, expanded: bool, items: &[Problem], found: &Rows) {
        if expanded {
            self.closed.clear();
        } else {
            let files = (self.keys.iter()).filter(|key| matches!(key, Key::File(_)));
            self.closed.extend(files.cloned());
        }
        self.rebuild(items, found, true);
    }

    /// Show one message in all its lines, or only the first.
    pub fn turn_lines(&mut self, row: usize, items: &[Problem], found: &Rows) {
        if let Some(&Key::Marker(id)) = self.keys.get(row) {
            if !self.turned.remove(&id) {
                self.turned.insert(id);
            }
            self.rebuild(items, found, false);
        }
    }

    pub fn single(&self) -> bool {
        self.single
    }

    pub fn set_single(&mut self, single: bool) {
        self.single = single;
        self.turned.clear();
    }

    /// The row to scroll to for a file, and whether it is the selection. A
    /// closed file opens.
    pub fn reveal(
        &mut self,
        path: &Path,
        items: &[Problem],
        found: &Rows,
    ) -> Option<(usize, bool)> {
        if !self.table {
            let key = Key::File(path.to_owned());
            if self.closed.remove(&key) {
                self.rebuild(items, found, false);
            }
        }
        let here = |row: usize| items[self.index(row)].path == path;
        if let Some(row) = self.selected
            && !matches!(self.rows[row], Row::File { .. })
            && here(row)
        {
            return Some((row, true));
        }
        let row = (0..self.rows.len()).find(|&row| here(row))?;
        Some((row, false))
    }

    /// The problem to begin with when the list opens at a row.
    pub fn marker_from(&self, row: usize) -> Option<usize> {
        let marker = |row: &usize| matches!(self.rows[*row], Row::Marker { .. });
        (row..self.rows.len()).find(marker)
    }

    pub(super) fn cursor(&self, key: &str) -> Option<Move> {
        let last = self.whole(self.rows.len().checked_sub(1)?);
        let Some(row) = self.selected else {
            return matches!(key, "up" | "down" | "home" | "end")
                .then(|| Move::Select(if key == "end" { last } else { 0 }));
        };
        let below = |row: usize| {
            (row + 1..self.rows.len()).find(|&row| !matches!(self.rows[row], Row::Line { .. }))
        };
        let above = |row: usize| self.whole(row.saturating_sub(1));
        match (key, self.rows[row]) {
            ("home", _) => Some(Move::Select(0)),
            ("end", _) => Some(Move::Select(last)),
            ("up", _) => Some(Move::Select(above(row))),
            ("down", _) => Some(Move::Select(below(row).unwrap_or(last))),
            ("pageup", _) => Some(Move::Select(self.whole(row.saturating_sub(PAGE)))),
            ("pagedown", _) => {
                let next = self.whole((row + PAGE).min(last));
                Some(Move::Select(if next == row { last } else { next }))
            }
            (
                "left",
                Row::Marker {
                    open: Some(true), ..
                },
            )
            | (
                "right",
                Row::Marker {
                    open: Some(false), ..
                },
            )
            | ("space", Row::Marker { open: Some(_), .. })
            | ("left", Row::File { expanded: true, .. })
            | (
                "right",
                Row::File {
                    expanded: false, ..
                },
            )
            | ("space", Row::File { .. }) => Some(Move::Toggle(row)),
            (
                "left",
                Row::Marker {
                    parent: Some(up), ..
                }
                | Row::Related { marker: up, .. },
            ) => Some(Move::Select(up)),
            ("right", Row::File { .. } | Row::Marker { open: Some(_), .. }) => {
                below(row).map(Move::Select)
            }
            _ => None,
        }
    }

    /// What names a row while others come and go.
    pub fn name(&self, row: usize) -> impl std::fmt::Debug {
        &self.keys[row]
    }

    /// The problems that a copy is about: the chosen ones, all of a file, or
    /// everything while nothing is chosen.
    pub fn markers(&self, items: &[Problem], found: &Rows) -> Vec<usize> {
        let rows: Vec<_> = match self.selected {
            None => (0..self.rows.len()).collect(),
            Some(row) if !self.is_chosen(row) => vec![row],
            Some(_) => self.choice().collect(),
        };
        let mut seen = HashSet::new();
        let mut markers = vec![];
        for row in rows {
            let group = match self.rows[row] {
                Row::File { first, .. } => (found.indices.iter().copied())
                    .filter(|&index| items[index].path == items[first].path)
                    .collect(),
                Row::Marker { index, .. } => vec![index],
                Row::Line { .. } | Row::Related { .. } => vec![],
            };
            markers.extend(group.into_iter().filter(|&index| seen.insert(index)));
        }
        markers
    }
}

#[cfg(test)]
mod tests {
    use super::super::filter::Filter;
    use super::*;
    use crate::{host::RelatedPlace, workspace::Project};

    fn sample() -> Vec<Problem> {
        [
            ("right/main.rs", "warn", "warning", 2),
            ("left/main.rs", "info", "note", 4),
            ("left/main.rs", "error", "error", 3),
            ("right/main.rs", "info", "note", 1),
        ]
        .into_iter()
        .map(|(path, severity, message, line)| Problem {
            path: path.into(),
            line,
            end_line: line,
            end_character: 1,
            severity: severity.into(),
            message: message.into(),
            source: Some("test".into()),
            model_version_id: Some(5),
            ..Default::default()
        })
        .collect()
    }

    /// The error has two lines and two more places.
    fn long() -> Vec<Problem> {
        let mut items = sample();
        items[2].message = "error\n  because\r\nof this".into();
        items[2].related = vec![
            RelatedPlace {
                path: "left/other.rs".into(),
                message: "Seen here".into(),
                ..Default::default()
            };
            2
        ];
        items
    }

    fn rows(filter: &Filter, items: &[Problem], active: Option<&Path>) -> Rows {
        let mut roots = Project::single("left".into());
        roots
            .folders
            .extend(Project::single("right".into()).folders);
        filter.rows(items, &roots, active, |_| false, false)
    }

    fn all(items: &[Problem]) -> Rows {
        rows(&Filter::default(), items, None)
    }

    /// `F` for a file, `M` for a problem, `l` for a line, `r` for a place.
    fn shape(tree: &Tree) -> String {
        (tree.rows.iter())
            .map(|row| match row {
                Row::File { .. } => 'F',
                Row::Marker { .. } => 'M',
                Row::Line { .. } => 'l',
                Row::Related { .. } => 'r',
            })
            .collect()
    }

    #[test]
    fn identical_names_use_distinct_paths_and_highest_matching_severity() {
        let items = sample();
        let mut tree = Tree::default();
        let mut filter = Filter::default();
        tree.rebuild(&items, &all(&items), true);
        assert_eq!(tree.selected, Some(1));
        let heads = |tree: &Tree| {
            (tree.rows.iter())
                .filter_map(|row| match row {
                    Row::File { first, count, .. } => Some((*first, *count)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(heads(&tree), [(2, 2), (0, 2)]);
        let indices: Vec<_> = (0..tree.rows.len())
            .filter_map(|i| tree.marker(i))
            .collect();
        assert_eq!(indices, [2, 1, 0, 3]);
        filter.hidden[0] = true;
        let found = rows(&filter, &items, None);
        tree.rebuild(&items, &found, true);
        assert_eq!(found.counts, [1, 1, 2]);
        // The file with the error stays first, although the error is hidden.
        assert_eq!(heads(&tree), [(1, 1), (0, 2)]);
        assert_eq!(tree.selected, Some(1));
    }

    #[test]
    fn arrows_reach_headers_and_close_them() {
        let items = sample();
        let found = all(&items);
        let mut tree = Tree::default();
        tree.rebuild(&items, &found, false);
        assert_eq!(tree.selected, None);
        assert_eq!(tree.cursor("down"), Some(Move::Select(0)));
        assert_eq!(tree.cursor("left"), None);
        tree.select(2, &items);
        assert_eq!(tree.cursor("left"), Some(Move::Select(0)));
        assert_eq!(tree.cursor("pagedown"), Some(Move::Select(5)));
        tree.select(0, &items);
        assert_eq!(tree.cursor("right"), Some(Move::Select(1)));
        assert_eq!(tree.cursor("left"), Some(Move::Toggle(0)));
        tree.toggle(0, &items, &found);
        assert_eq!(tree.selected, Some(0));
        assert_eq!(tree.cursor("right"), Some(Move::Toggle(0)));
        assert_eq!(tree.cursor("left"), None);
        assert_eq!(tree.cursor("down"), Some(Move::Select(1)));
        tree.select(3, &items);
        tree.expand_all(false, &items, &found);
        assert_eq!(shape(&tree), "FF");
        assert_eq!(tree.selected, Some(1));
        assert_eq!(tree.cursor("space"), Some(Move::Toggle(1)));
        tree.expand_all(true, &items, &found);
        assert_eq!(shape(&tree), "FMMFMM");
        assert_eq!(tree.selected, Some(3));
    }

    #[test]
    fn filtering_retains_expansion_and_publication_restores_selection_by_identity() {
        let mut items = sample();
        let mut filter = Filter::default();
        let mut tree = Tree::default();
        let found = all(&items);
        tree.rebuild(&items, &found, true);
        tree.toggle(0, &items, &found);
        filter.active_only = true;
        let active = rows(&filter, &items, Some(&items[0].path));
        tree.rebuild(&items, &active, true);
        assert_eq!(tree.rows.len(), 3);
        tree.select(2, &items);
        let selected = items[tree.marker(2).unwrap()].clone();
        items.reverse();
        let mut new = items[0].clone();
        new.message = "additional".into();
        new.severity = "error".into();
        items.insert(0, new);
        tree.rebuild(&items, &all(&items), true);
        assert_eq!(tree.rows.len(), 5);
        assert!(matches!(
            tree.rows[0],
            Row::File {
                count: 2,
                expanded: false,
                ..
            }
        ));
        assert_eq!(tree.selected, Some(4));
        assert_eq!(items[tree.marker(4).unwrap()], selected);
        for item in &mut items {
            item.model_version_id = Some(6);
        }
        tree.rebuild(&items, &all(&items), true);
        let current = &items[tree.marker(tree.selected.unwrap()).unwrap()];
        assert_eq!(current.message, selected.message);
        assert_eq!(current.model_version_id, Some(6));
        tree.rebuild(&[], &all(&[]), true);
        assert!(tree.rows.is_empty() && tree.selected.is_none());
        tree.rebuild(&items, &all(&items), true);
        assert!(matches!(tree.rows[0], Row::File { expanded: true, .. }));
    }

    #[test]
    fn long_messages_and_places_have_rows_of_their_own() {
        let items = long();
        let found = all(&items);
        let mut tree = Tree::default();
        tree.rebuild(&items, &found, true);
        assert_eq!(shape(&tree), "FMllrrMFMM");
        // The keyboard sees a message as one row, whatever its height.
        assert_eq!(tree.cursor("down"), Some(Move::Select(4)));
        tree.select(3, &items);
        assert_eq!(tree.selected, Some(1));
        assert!(tree.is_chosen(1) && tree.is_chosen(3) && !tree.is_chosen(4));
        tree.select(5, &items);
        assert_eq!(tree.cursor("left"), Some(Move::Select(1)));
        tree.select(4, &items);
        assert_eq!(tree.cursor("up"), Some(Move::Select(1)));
        // Only this message is short, then all are, then this one is long.
        tree.turn_lines(1, &items, &found);
        assert_eq!(shape(&tree), "FMrrMFMM");
        assert_eq!(tree.selected, Some(2));
        tree.set_single(true);
        tree.rebuild(&items, &found, true);
        assert_eq!(shape(&tree), "FMrrMFMM");
        tree.turn_lines(1, &items, &found);
        assert_eq!(shape(&tree), "FMllrrMFMM");
        tree.set_single(false);
        tree.select(1, &items);
        assert_eq!(tree.cursor("left"), Some(Move::Toggle(1)));
        tree.toggle(1, &items, &found);
        assert_eq!(shape(&tree), "FMllMFMM");
        assert_eq!(tree.cursor("right"), Some(Move::Toggle(1)));
        // A table has one line for each problem.
        tree.table = true;
        tree.rebuild(&items, &found, true);
        assert_eq!(shape(&tree), "MMMM");
        assert_eq!(tree.selected, Some(0));
        assert_eq!(tree.cursor("left"), None);
    }

    #[test]
    fn several_rows_can_be_chosen() {
        let items = long();
        let found = all(&items);
        let mut tree = Tree::default();
        tree.rebuild(&items, &found, false);
        assert_eq!(tree.markers(&items, &found), [2, 1, 0, 3]);
        tree.select(1, &items);
        tree.also(8, &items);
        assert_eq!(tree.choice().collect::<Vec<_>>(), [1, 8]);
        assert_eq!(tree.markers(&items, &found), [2, 0]);
        // A list that is reported again keeps them.
        tree.rebuild(&items, &found, true);
        assert_eq!(tree.choice().collect::<Vec<_>>(), [1, 8]);
        tree.also(8, &items);
        assert_eq!(tree.choice().collect::<Vec<_>>(), [1]);
        // The row with the cursor counts when it is not one of the chosen.
        assert_eq!(tree.markers(&items, &found), [0]);
        tree.select(6, &items);
        tree.up_to(8, &items);
        // A file stands for all its problems, each only once.
        assert_eq!(tree.markers(&items, &found), [1, 0, 3]);
        tree.up_to(4, &items);
        assert_eq!(tree.choice().collect::<Vec<_>>(), [4, 5, 6]);
        assert_eq!(tree.markers(&items, &found), [1]);
        tree.choose_all(&items);
        assert_eq!(tree.markers(&items, &found), [2, 1, 0, 3]);
    }

    #[test]
    fn a_file_is_revealed_without_moving_the_selection() {
        let items = sample();
        let found = all(&items);
        let right = Path::new("right/main.rs");
        let mut tree = Tree::default();
        tree.rebuild(&items, &found, true);
        tree.expand_all(false, &items, &found);
        assert_eq!(tree.reveal(right, &items, &found), Some((1, false)));
        assert_eq!(shape(&tree), "FFMM");
        assert_eq!(tree.selected, Some(0));
        assert_eq!(tree.marker_from(1), Some(2));
        tree.select(3, &items);
        assert_eq!(tree.reveal(right, &items, &found), Some((3, true)));
        assert_eq!(tree.reveal(Path::new("none"), &items, &found), None);
    }
}
