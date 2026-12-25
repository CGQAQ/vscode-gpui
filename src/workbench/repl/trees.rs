//! The values inside of a line of the console. The debugger sends them when
//! someone opens the line.
use crate::host::debug::Variable;
use std::collections::{HashMap, HashSet};

const MAX_ROWS: usize = 500;

/// The places in the lists that lead to a value.
type Trail = Vec<usize>;

#[derive(Clone, Debug)]
pub(in crate::workbench) struct Tree {
    /// The debugger that knows the values.
    pub session: String,
    reference: i64,
    values: HashMap<i64, Vec<Variable>>,
    opened: HashSet<Trail>,
}

pub(in crate::workbench) struct Inside<'a> {
    pub item: &'a Variable,
    pub is_open: bool,
    trail: Trail,
}

impl Inside<'_> {
    /// How many values are around it.
    pub fn depth(&self) -> usize {
        self.trail.len()
    }
}

impl Tree {
    pub fn new(session: &str, reference: i64) -> Option<Box<Self>> {
        (reference > 0).then(|| {
            Box::new(Self {
                session: session.to_owned(),
                reference,
                values: HashMap::new(),
                opened: HashSet::new(),
            })
        })
    }

    pub fn is_open(&self) -> bool {
        self.opened.contains(&Trail::new())
    }

    pub fn rows(&self) -> Vec<Inside<'_>> {
        let mut rows = vec![];
        self.add(self.reference, &mut Trail::new(), &mut rows);
        rows
    }

    fn add<'a>(&'a self, reference: i64, trail: &mut Trail, rows: &mut Vec<Inside<'a>>) {
        if !self.opened.contains(trail) {
            return;
        }
        for (at, item) in self
            .values
            .get(&reference)
            .into_iter()
            .flatten()
            .enumerate()
        {
            if rows.len() >= MAX_ROWS {
                return;
            }
            trail.push(at);
            rows.push(Inside {
                item,
                is_open: self.opened.contains(trail),
                trail: trail.clone(),
            });
            self.add(item.reference, trail, rows);
            trail.pop();
        }
    }

    /// The number of the row with the values around this one. The line itself
    /// is number zero.
    pub fn parent(&self, row: usize) -> usize {
        let rows = self.rows();
        let Some((_, around)) = rows[row - 1].trail.split_last() else {
            return 0;
        };
        rows.iter()
            .position(|row| row.trail == around)
            .map_or(0, |at| at + 1)
    }

    /// Open or close a row. Returns the values to ask the debugger for.
    pub fn toggle(&mut self, row: usize) -> Option<i64> {
        let (trail, reference) = match row.checked_sub(1) {
            None => (Trail::new(), self.reference),
            Some(at) => {
                let row = self.rows().into_iter().nth(at)?;
                (row.trail, row.item.reference)
            }
        };
        if self.opened.remove(&trail) || reference <= 0 {
            return None;
        }
        self.opened.insert(trail);
        (!self.values.contains_key(&reference)).then_some(reference)
    }

    pub fn close(&mut self) {
        self.opened.clear();
    }

    pub fn receive(&mut self, reference: i64, items: Vec<Variable>) {
        self.values.insert(reference, items);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(names: &[(&str, i64)]) -> Vec<Variable> {
        let value = |(name, reference): &(&str, i64)| {
            serde_json::from_value(serde_json::json!({
                "name": name, "value": "", "reference": reference
            }))
            .unwrap()
        };
        names.iter().map(value).collect()
    }

    fn names(tree: &Tree) -> Vec<(&str, usize)> {
        let rows = tree.rows().into_iter();
        rows.map(|row| (row.item.name.as_str(), row.depth()))
            .collect()
    }

    #[test]
    fn values_open_inside_of_each_other() {
        assert!(Tree::new("a", 0).is_none());
        let mut tree = Tree::new("a", 1).unwrap();
        assert_eq!(tree.toggle(0), Some(1));
        assert!(tree.is_open() && tree.rows().is_empty());
        tree.receive(1, values(&[("a", 2), ("b", 0), ("c", 2)]));
        assert_eq!(names(&tree), [("a", 1), ("b", 1), ("c", 1)]);
        assert_eq!((tree.toggle(1), tree.toggle(2)), (Some(2), None));
        // An object can be inside of itself.
        tree.receive(2, values(&[("self", 2)]));
        assert_eq!(names(&tree), [("a", 1), ("self", 2), ("b", 1), ("c", 1)]);
        assert_eq!((tree.toggle(2), tree.toggle(3)), (None, None));
        assert_eq!(names(&tree)[2], ("self", 3));
        assert_eq!([1, 2, 3, 5].map(|row| tree.parent(row)), [0, 1, 2, 0]);
        assert_eq!(tree.toggle(1), None);
        assert_eq!(names(&tree).len(), 3);
        tree.close();
        assert!(!tree.is_open());
        assert_eq!(tree.toggle(0), None);
        assert_eq!(names(&tree), [("a", 1), ("b", 1), ("c", 1)]);
    }
}
