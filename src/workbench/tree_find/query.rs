//! What someone looks for in a tree, and the rows that are left with it.
use crate::workspace::names::letters;

/// What a row is called. The first name that fits counts. A row without any,
/// like a field for a message, is never a match and never hidden.
pub(in crate::workbench) type Names = Vec<String>;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Query {
    text: String,
    fuzzy: bool,
    /// Whether rows that do not fit are hidden.
    pub filter: bool,
}

/// Both ways to write a path are the same.
fn plain(text: &str) -> String {
    text.replace('\\', "/")
}

impl Query {
    pub fn new(text: &str, fuzzy: bool, filter: bool) -> Option<Self> {
        (!text.is_empty()).then(|| Self {
            text: plain(text),
            fuzzy,
            filter,
        })
    }

    /// Which letters of the name fit.
    pub fn hits(&self, name: &str) -> Option<Vec<usize>> {
        letters(&plain(name), &self.text, self.fuzzy)
    }

    pub fn finds(&self, names: &[String]) -> bool {
        names.iter().any(|name| self.hits(name).is_some())
    }

    /// The rows that fit, and the ones around them.
    pub fn sift<T>(
        &self,
        rows: Vec<T>,
        depth: impl Fn(&T) -> usize,
        names: impl Fn(&T) -> Names,
    ) -> Vec<T> {
        let keeps = |row: &T| {
            let names = names(row);
            names.is_empty() || self.finds(&names)
        };
        let kept = kept(&rows, depth, keeps);
        let rows = rows.into_iter().zip(kept);
        rows.filter_map(|(row, kept)| kept.then_some(row)).collect()
    }
}

/// Whether each row stays: because of itself, or of a row inside it.
pub(in crate::workbench) fn kept<T>(
    rows: &[T],
    depth: impl Fn(&T) -> usize,
    keeps: impl Fn(&T) -> bool,
) -> Vec<bool> {
    let mut inside = None;
    let mut kept = vec![false; rows.len()];
    for (row, kept) in rows.iter().zip(&mut kept).rev() {
        let own = depth(row);
        *kept = inside.is_some_and(|inside| own < inside) || keeps(row);
        if *kept {
            inside = Some(own);
        }
    }
    kept
}

/// The rows without those inside closed ones.
pub(in crate::workbench) fn fold<T>(
    rows: Vec<T>,
    depth: impl Fn(&T) -> usize,
    closed: impl Fn(&T) -> bool,
) -> Vec<T> {
    let mut around = None;
    let shown = rows.into_iter().filter(|row| {
        let own = depth(row);
        if around.is_some_and(|around| own > around) {
            return false;
        }
        around = closed(row).then_some(own);
        true
    });
    shown.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    type Row = (usize, &'static str);
    const ROWS: [Row; 7] = [
        (0, "src"),
        (1, "view"),
        (2, "tree.rs"),
        (2, "list.rs"),
        (1, "main.rs"),
        (0, "docs"),
        (1, ""),
    ];

    fn sift(text: &str, fuzzy: bool) -> Vec<&'static str> {
        let query = Query::new(text, fuzzy, true).unwrap();
        // The last row is a field.
        let names = |row: &Row| Vec::from_iter((!row.1.is_empty()).then(|| row.1.to_owned()));
        let rows = query.sift(ROWS.to_vec(), |row| row.0, names);
        rows.into_iter().map(|row| row.1).collect()
    }

    #[test]
    fn rows_stay_with_the_ones_around_them() {
        assert_eq!(sift("tree", true), ["src", "view", "tree.rs", "docs", ""]);
        assert_eq!(sift("MAIN", true), ["src", "main.rs", "docs", ""]);
        // What is inside a match is hidden like everything else.
        assert_eq!(sift("view", true), ["src", "view", "docs", ""]);
        assert_eq!(sift("mrs", true), ["src", "main.rs", "docs", ""]);
        assert_eq!(sift("mrs", false), ["docs", ""]);
    }

    #[test]
    fn the_first_name_that_fits_counts() {
        let query = Query::new(r"src\ma", false, false).unwrap();
        assert_eq!(query.hits("src/main.rs"), Some((0..6).collect()));
        assert_eq!(query.hits(r"src\main.rs"), Some((0..6).collect()));
        let names = |names: &[&str]| -> Names { names.iter().map(|s| (*s).into()).collect() };
        assert!(query.finds(&names(&["main.rs", "src/main.rs"])));
        assert!(!query.finds(&names(&["main.rs"])) && !query.finds(&[]));
        assert!(Query::new("", true, true).is_none());
    }

    #[test]
    fn closed_rows_hide_what_is_inside() {
        let fold = |closed: &[&str]| {
            let rows = fold(ROWS.to_vec(), |row| row.0, |row| closed.contains(&row.1));
            rows.into_iter().map(|row| row.1).collect::<Vec<_>>()
        };
        assert_eq!(fold(&["view"]), ["src", "view", "main.rs", "docs", ""]);
        assert_eq!(fold(&["src", "view", "docs"]), ["src", "docs"]);
        assert_eq!(fold(&[]).len(), 7);
    }
}
