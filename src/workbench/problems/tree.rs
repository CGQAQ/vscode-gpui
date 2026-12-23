//! File groups are a view over already-filtered diagnostics. Only a marker
//! row carries an actionable index into the host snapshot.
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
        parent: usize,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Move {
    Select(usize),
    Toggle(usize),
}

enum Anchor {
    File(PathBuf),
    Marker(Box<Problem>),
}

#[derive(Default)]
pub(in crate::workbench) struct Tree {
    pub rows: Vec<Row>,
    pub selected: Option<usize>,
    pub first_marker: Option<usize>,
    collapsed: HashSet<PathBuf>,
    anchor: Option<Anchor>,
}

impl Tree {
    pub fn marker(&self, row: usize) -> Option<usize> {
        match self.rows.get(row)? {
            Row::Marker { index, .. } => Some(*index),
            Row::File { .. } => None,
        }
    }

    pub fn initial(&self) -> Option<usize> {
        self.first_marker
            .or_else(|| (!self.rows.is_empty()).then_some(0))
    }

    pub fn select(&mut self, row: usize, items: &[Problem]) {
        let Some(node) = self.rows.get(row) else {
            return;
        };
        self.selected = Some(row);
        self.anchor = Some(match *node {
            Row::File { first, .. } => Anchor::File(items[first].path.clone()),
            Row::Marker { index, .. } => Anchor::Marker(Box::new(items[index].clone())),
        });
    }

    fn anchored(&self, items: &[Problem]) -> Option<usize> {
        let wanted = self.anchor.as_ref()?;
        let path = match wanted {
            Anchor::File(path) => path,
            Anchor::Marker(p) => &p.path,
        };
        for (row, node) in self.rows.iter().enumerate() {
            let Row::File {
                first,
                count,
                expanded,
            } = *node
            else {
                continue;
            };
            if items[first].path != *path {
                continue;
            }
            let Anchor::Marker(marker) = wanted else {
                return Some(row);
            };
            if !expanded {
                return Some(row);
            }
            // Identity follows the same source, range and message when a
            // provider republishes for a newer document. Actions always use
            // the new snapshot's model version, never the remembered one.
            let mut fallback = row + 1;
            for child in row + 1..=row + count {
                let current = &items[self.marker(child)?];
                if current == marker.as_ref() {
                    return Some(child);
                }
                if current.line == marker.line
                    && current.character == marker.character
                    && current.end_line == marker.end_line
                    && current.end_character == marker.end_character
                    && current.severity == marker.severity
                    && current.source == marker.source
                    && current.message == marker.message
                {
                    fallback = child;
                }
            }
            return Some(fallback);
        }
        None
    }

    pub fn rebuild(&mut self, items: &[Problem], matches: &[usize], focused: bool) {
        // Keep collapse through filtering, but forget files that leave the
        // actual diagnostic collection. Full paths distinguish workspace roots.
        if !self.collapsed.is_empty() {
            let current: HashSet<&Path> = items.iter().map(|p| p.path.as_path()).collect();
            self.collapsed
                .retain(|path| current.contains(path.as_path()));
        }
        // First appearance in severity-sorted matches determines group order.
        let mut files: HashMap<&Path, usize> = HashMap::new();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for &index in matches {
            let group = *files.entry(&items[index].path).or_insert_with(|| {
                groups.push(vec![]);
                groups.len() - 1
            });
            groups[group].push(index);
        }
        self.rows.clear();
        self.first_marker = None;
        for group in groups {
            let first = group[0];
            let expanded = !self.collapsed.contains(&items[first].path);
            let parent = self.rows.len();
            self.rows.push(Row::File {
                first,
                count: group.len(),
                expanded,
            });
            if expanded {
                self.first_marker.get_or_insert(parent + 1);
                self.rows
                    .extend(group.into_iter().map(|index| Row::Marker { index, parent }));
            }
        }
        self.selected = None;
        if (focused || self.anchor.is_some())
            && let Some(row) = self.anchored(items).or_else(|| self.initial())
        {
            self.select(row, items);
        } else if items.is_empty() {
            self.anchor = None;
        }
    }

    pub fn toggle(&mut self, row: usize, items: &[Problem], matches: &[usize]) {
        let Some(&Row::File {
            first, expanded, ..
        }) = self.rows.get(row)
        else {
            return;
        };
        let path = &items[first].path;
        if expanded {
            self.collapsed.insert(path.clone());
        } else {
            self.collapsed.remove(path);
        }
        self.select(row, items);
        self.rebuild(items, matches, true);
    }

    pub fn expand_all(&mut self, expanded: bool, items: &[Problem], matches: &[usize]) {
        for node in &self.rows {
            if let Row::File { first, .. } = *node {
                let path = &items[first].path;
                if expanded {
                    self.collapsed.remove(path);
                } else {
                    self.collapsed.insert(path.clone());
                }
            }
        }
        self.rebuild(items, matches, true);
    }

    pub(super) fn cursor(&self, key: &str) -> Option<Move> {
        let row = self.selected?;
        let last = self.rows.len().checked_sub(1)?;
        match (key, self.rows[row]) {
            ("home", _) => Some(Move::Select(0)),
            ("end", _) => Some(Move::Select(last)),
            ("up", _) => Some(Move::Select(row.saturating_sub(1))),
            ("down", _) => Some(Move::Select((row + 1).min(last))),
            ("left", Row::Marker { parent, .. }) => Some(Move::Select(parent)),
            ("right", Row::File { expanded: true, .. }) => Some(Move::Select(row + 1)),
            ("left", Row::File { expanded: true, .. })
            | (
                "right",
                Row::File {
                    expanded: false, ..
                },
            )
            | ("space", Row::File { .. }) => Some(Move::Toggle(row)),
            _ => None,
        }
    }

    // F8 wraps around visible diagnostics only. Ordinary cursor keys include
    // file headers, so even a fully collapsed list remains keyboard accessible.
    pub fn next_marker(&self, back: bool) -> Option<usize> {
        self.first_marker?;
        let len = self.rows.len();
        let mut row = self.selected.unwrap_or(if back { 0 } else { len });
        for _ in 0..len {
            row = if back {
                row.checked_sub(1).unwrap_or(len - 1)
            } else if row + 1 >= len {
                0
            } else {
                row + 1
            };
            if self.marker(row).is_some() {
                return Some(row);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::filter::Filter;
    use super::*;
    use crate::workspace::Project;

    fn sample() -> Vec<Problem> {
        [
            ("right/main.rs", "warn", "warning", 2),
            ("left/main.rs", "info", "hint", 4),
            ("left/main.rs", "error", "error", 3),
            ("right/main.rs", "info", "note", 1),
        ]
        .into_iter()
        .map(|(path, severity, message, line)| Problem {
            tags: Vec::new(),
            path: path.into(),
            line,
            character: 0,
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

    fn project() -> Project {
        let mut roots = Project::single("left".into());
        roots
            .folders
            .extend(Project::single("right".into()).folders);
        roots
    }

    #[test]
    fn identical_names_use_distinct_paths_and_highest_matching_severity() {
        let items = sample();
        let mut tree = Tree::default();
        let mut filter = Filter::default();
        let rows = filter.rows(&items, &project(), None);
        tree.rebuild(&items, &rows.indices, true);
        assert_eq!(tree.selected, Some(1));
        assert!(matches!(
            tree.rows[0],
            Row::File {
                first: 2,
                count: 2,
                ..
            }
        ));
        assert!(matches!(
            tree.rows[3],
            Row::File {
                first: 0,
                count: 2,
                ..
            }
        ));
        let indices: Vec<_> = (0..tree.rows.len())
            .filter_map(|i| tree.marker(i))
            .collect();
        assert_eq!(indices, [2, 1, 0, 3]);
        filter.hidden[0] = true;
        let rows = filter.rows(&items, &project(), None);
        tree.rebuild(&items, &rows.indices, true);
        assert_eq!(rows.counts, [1, 1, 2]);
        assert!(matches!(
            tree.rows[0],
            Row::File {
                first: 0,
                count: 2,
                ..
            }
        ));
        assert!(matches!(
            tree.rows[3],
            Row::File {
                first: 1,
                count: 1,
                ..
            }
        ));
        assert_eq!(tree.selected, Some(4));
    }

    #[test]
    fn arrows_reach_headers_and_navigation_only_visits_visible_markers() {
        let items = sample();
        let rows = Filter::default().rows(&items, &project(), None);
        let mut tree = Tree::default();
        tree.rebuild(&items, &rows.indices, false);
        assert_eq!(tree.next_marker(false), Some(1));
        assert_eq!(tree.next_marker(true), Some(5));
        tree.select(2, &items);
        assert_eq!(tree.next_marker(false), Some(4));
        assert_eq!(tree.cursor("left"), Some(Move::Select(0)));
        tree.select(0, &items);
        assert_eq!(tree.cursor("right"), Some(Move::Select(1)));
        assert_eq!(tree.cursor("left"), Some(Move::Toggle(0)));
        tree.toggle(0, &items, &rows.indices);
        assert_eq!(tree.selected, Some(0));
        assert_eq!(tree.cursor("right"), Some(Move::Toggle(0)));
        assert_eq!(tree.cursor("left"), None);
        assert_eq!(tree.cursor("down"), Some(Move::Select(1)));
        assert_eq!(tree.next_marker(false), Some(2));
        assert_eq!(tree.next_marker(true), Some(3));
        tree.select(3, &items);
        assert_eq!(tree.next_marker(false), Some(2));
        tree.expand_all(false, &items, &rows.indices);
        assert_eq!(tree.selected, Some(1));
        assert!(
            tree.marker(1).is_none()
                && tree.next_marker(true).is_none()
                && tree.next_marker(false).is_none()
        );
        assert_eq!(tree.cursor("space"), Some(Move::Toggle(1)));
        tree.expand_all(true, &items, &rows.indices);
        assert_eq!(tree.selected, Some(3));
        assert_eq!(tree.next_marker(false), Some(4));
    }

    #[test]
    fn filtering_retains_expansion_and_publication_restores_selection_by_identity() {
        let mut items = sample();
        let mut filter = Filter::default();
        let mut tree = Tree::default();
        let all = filter.rows(&items, &project(), None);
        tree.rebuild(&items, &all.indices, true);
        tree.toggle(0, &items, &all.indices);
        filter.active_only = true;
        let active = filter.rows(&items, &project(), Some(&items[0].path));
        tree.rebuild(&items, &active.indices, true);
        assert_eq!(tree.rows.len(), 3);
        tree.select(2, &items);
        let selected = items[tree.marker(2).unwrap()].clone();
        items.reverse();
        let mut new = items[0].clone();
        new.message = "additional".into();
        new.severity = "error".into();
        items.insert(0, new);
        filter.active_only = false;
        let next = filter.rows(&items, &project(), None);
        tree.rebuild(&items, &next.indices, true);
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
        tree.rebuild(&items, &next.indices, true);
        let current = &items[tree.marker(tree.selected.unwrap()).unwrap()];
        assert_eq!(current.message, selected.message);
        assert_eq!(current.model_version_id, Some(6));
        tree.rebuild(&[], &[], true);
        assert!(tree.rows.is_empty() && tree.selected.is_none());
        tree.rebuild(&items, &next.indices, true);
        assert!(matches!(tree.rows[0], Row::File { expanded: true, .. }));
    }
}
