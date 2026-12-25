//! The tree behind the Outline view. It decides which symbols are shown, in
//! which order, with which problems, and which one the cursor is in.
use crate::{
    document::Pos,
    host::Symbol,
    workspace::{names::letters, tree::name_key},
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Sort {
    #[default]
    Position,
    Name,
    Category,
}

/// Problems inside a symbol. `count` leaves out those of symbols in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub count: usize,
    pub error: bool,
}

pub struct Item {
    pub symbol: Symbol,
    pub trouble: Option<Trouble>,
    /// The names of the symbols around this one, and its own. This stays the
    /// same while the text around it changes.
    id: String,
    parent: Option<usize>,
    children: Vec<usize>,
}

#[derive(Default)]
pub struct Tree {
    items: Vec<Item>,
    roots: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub item: usize,
    pub depth: usize,
    /// `None` without anything to open.
    pub open: Option<bool>,
    /// The characters that match the filter.
    pub hits: Vec<usize>,
}

pub struct View<'a> {
    pub sort: Sort,
    pub query: &'a str,
    /// The letters of the query may have others between them.
    pub fuzzy: bool,
    /// Leave out what does not match, instead of only marking what does.
    pub filter: bool,
    pub hidden: &'a dyn Fn(u32) -> bool,
    /// Symbols that differ from the state they start in.
    pub turned: &'a HashSet<String>,
    pub start_open: bool,
}

impl Tree {
    /// Symbols come with their depth, each parent before its children.
    pub fn new(symbols: Vec<Symbol>) -> Self {
        let mut tree = Self::default();
        let mut path: Vec<usize> = vec![];
        let mut taken: HashMap<String, usize> = HashMap::new();
        for symbol in symbols {
            path.truncate(symbol.depth);
            let parent = path.last().copied();
            let above = parent.map_or("", |parent| tree.items[parent].id.as_str());
            let mut id = format!("{above}/{}", symbol.name);
            let count = taken.entry(id.clone()).or_default();
            *count += 1;
            if *count > 1 {
                id = format!("{id}\u{0}{count}");
            }
            let index = tree.items.len();
            match parent {
                Some(parent) => tree.items[parent].children.push(index),
                None => tree.roots.push(index),
            }
            tree.items.push(Item {
                symbol,
                trouble: None,
                id,
                parent,
                children: vec![],
            });
            path.push(index);
        }
        tree
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn item(&self, index: usize) -> &Item {
        &self.items[index]
    }

    pub fn id(&self, index: usize) -> &str {
        &self.items[index].id
    }

    /// The symbols around a position from the outside in. A provider is only
    /// there with one of its symbols.
    fn around(&self, position: Pos) -> Vec<usize> {
        let holds = |index: &usize| {
            let (start, end) = self.items[*index].symbol.extent();
            start <= position && position <= end
        };
        let is_there = |index: &usize| {
            let item = &self.items[*index];
            holds(index) && (!item.symbol.is_provider() || item.children.iter().any(holds))
        };
        let mut path = vec![];
        let mut level = &self.roots;
        while let Some(index) = level.iter().copied().find(is_there) {
            path.push(index);
            level = &self.items[index].children;
        }
        path
    }

    /// The symbols around a position from the outside in. The first one of a
    /// hidden kind ends the way.
    pub fn path_at(&self, position: Pos, hidden: &dyn Fn(u32) -> bool) -> Vec<usize> {
        let mut path = self.around(position);
        let end = |index: &usize| hidden(self.items[*index].symbol.kind);
        path.truncate(path.iter().position(end).unwrap_or(path.len()));
        path
    }

    /// The symbols that this one is in.
    pub fn above(&self, index: usize) -> impl Iterator<Item = &str> {
        std::iter::successors(self.items[index].parent, |above| self.items[*above].parent)
            .map(|above| self.id(above))
    }

    /// This symbol and those in it, as far as others are in them.
    pub fn inside(&self, top: usize) -> impl Iterator<Item = &str> {
        let is_inside = move |index: &usize| {
            let mut above = std::iter::successors(Some(*index), |ix| self.items[*ix].parent);
            above.any(|index| index == top)
        };
        (top..self.items.len())
            .filter(is_inside)
            .filter(|index| !self.items[*index].children.is_empty())
            .map(|index| self.id(index))
    }

    /// Every symbol that others are in.
    pub fn branches(&self) -> impl Iterator<Item = &str> {
        self.items
            .iter()
            .filter(|item| !item.children.is_empty())
            .map(|item| item.id.as_str())
    }

    fn sort(&self, items: &mut [usize], sort: Sort) {
        let symbol = |ix: &usize| &self.items[*ix].symbol;
        items.sort_by_cached_key(|ix| {
            let symbol = symbol(ix);
            let place = symbol.extent();
            if symbol.is_provider() {
                // These keep the order that they come in.
                return (None, *ix as u32, name_key(""), Default::default());
            }
            let name = name_key(&symbol.name);
            match sort {
                Sort::Position => (Some(place), 0, name, place),
                Sort::Name => (None, 0, name, place),
                Sort::Category => (None, symbol.kind, name, place),
            }
        });
    }

    pub fn rows(&self, view: &View) -> Vec<Row> {
        let mut rows = vec![];
        self.collect(&self.roots, 0, view, &mut rows);
        rows
    }

    /// Returns whether any of the symbols is shown.
    fn collect(&self, symbols: &[usize], depth: usize, view: &View, rows: &mut Vec<Row>) -> bool {
        let mut symbols: Vec<_> = symbols
            .iter()
            .copied()
            .filter(|ix| !(view.hidden)(self.items[*ix].symbol.kind))
            .collect();
        self.sort(&mut symbols, view.sort);
        let filter = view.filter && !view.query.is_empty();
        let before = rows.len();
        for index in symbols {
            let item = &self.items[index];
            let hits = letters(&item.symbol.name, view.query, view.fuzzy);
            let at = rows.len();
            rows.push(Row {
                item: index,
                depth,
                open: None,
                hits: hits.clone().unwrap_or_default(),
            });
            let children = item
                .children
                .iter()
                .any(|child| !(view.hidden)(self.items[*child].symbol.kind));
            let mut inside = false;
            if children {
                // A filter opens everything that leads to a match.
                let open = filter || view.start_open != view.turned.contains(&item.id);
                if open {
                    inside = self.collect(&item.children, depth + 1, view, rows);
                }
                rows[at].open = (!filter || inside).then_some(open);
            }
            if filter && hits.is_none() && !inside {
                rows.truncate(at);
            }
        }
        rows.len() > before
    }

    /// The innermost symbol around the position, or the nearest one around it
    /// that has a row.
    pub fn row_at(&self, rows: &[Row], position: Pos) -> Option<usize> {
        let mut found = self.around(position).last().copied();
        while let Some(index) = found {
            if let Some(row) = rows.iter().position(|row| row.item == index) {
                return Some(row);
            }
            found = self.items[index].parent;
        }
        None
    }

    /// Give each problem to the innermost symbol that it reaches into. The
    /// symbols around it only learn that there is one.
    pub fn set_troubles(&mut self, mut problems: Vec<(Pos, Pos, bool)>) {
        problems.sort_by_key(|(start, end, _)| (*start, *end));
        for item in &mut self.items {
            item.trouble = None;
        }
        self.share(self.roots.clone(), &mut problems);
    }

    fn share(&mut self, symbols: Vec<usize>, problems: &mut Vec<(Pos, Pos, bool)>) {
        for index in symbols {
            if problems.is_empty() {
                break;
            }
            if self.items[index].symbol.is_provider() {
                // The same text has symbols of each of them.
                self.share(self.items[index].children.clone(), &mut problems.clone());
                continue;
            }
            let (start, end) = self.items[index].symbol.extent();
            let mut own: Vec<_> = problems
                .extract_if(.., |(from, to, _)| *from < end && start < *to)
                .collect();
            if own.is_empty() {
                continue;
            }
            let error = own.iter().any(|(_, _, error)| *error);
            self.share(self.items[index].children.clone(), &mut own);
            self.items[index].trouble = Some(Trouble {
                count: own.len(),
                error,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(line: usize, character: usize) -> Pos {
        Pos { line, character }
    }

    /// `depth name kind first-last`, in lines.
    fn tree(lines: &[(usize, &str, u32, usize, usize)]) -> Tree {
        let symbols = lines
            .iter()
            .map(|&(depth, name, kind, first, last)| Symbol {
                body: Some((pos(first, 0), pos(last, 9))),
                name: name.into(),
                kind,
                detail: None,
                container: None,
                start: pos(first, 2),
                end: pos(first, 4),
                depth,
                deprecated: false,
            });
        Tree::new(symbols.collect())
    }

    fn zoo() -> Tree {
        tree(&[
            (0, "Zoo", 4, 0, 9),
            (1, "open", 5, 1, 2),
            (1, "count10", 6, 3, 3),
            (1, "Count2", 6, 4, 8),
            (2, "inner", 12, 5, 6),
            (0, "animals", 12, 10, 10),
            (0, "Bear", 4, 11, 12),
        ])
    }

    fn shown(tree: &Tree, view: &View) -> Vec<String> {
        let line = |row: &Row| {
            let mark = match row.open {
                None => "",
                Some(true) => "- ",
                Some(false) => "+ ",
            };
            let name = &tree.item(row.item).symbol.name;
            format!("{}{mark}{name}", " ".repeat(row.depth))
        };
        tree.rows(view).iter().map(line).collect()
    }

    fn view(turned: &HashSet<String>) -> View<'_> {
        View {
            sort: Sort::Position,
            query: "",
            fuzzy: true,
            filter: true,
            hidden: &|_| false,
            turned,
            start_open: true,
        }
    }

    #[test]
    fn a_position_has_symbols_around_it() {
        let zoo = zoo();
        let at = |line, hidden: u32| {
            let path = zoo.path_at(pos(line, 1), &|kind| kind == hidden);
            let names = path.iter().map(|ix| zoo.item(*ix).symbol.name.as_str());
            names.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(at(5, 99), "Zoo Count2 inner");
        assert_eq!(at(5, 6), "Zoo");
        assert_eq!(at(9, 99), "Zoo");
        assert_eq!(at(12, 4), "");
        assert_eq!(at(30, 99), "");
        let inner = *zoo.path_at(pos(5, 1), &|_| false).last().unwrap();
        assert_eq!(zoo.above(inner).count(), 2);
    }

    #[test]
    fn a_symbol_has_others_inside() {
        let zoo = zoo();
        assert_eq!(zoo.inside(0).count(), 2);
        assert_eq!(zoo.inside(3).collect::<Vec<_>>(), [zoo.id(3)]);
        assert_eq!(zoo.inside(5).count(), 0);
    }

    #[test]
    fn rows_follow_the_order_and_what_is_open() {
        let zoo = zoo();
        let none = HashSet::new();
        assert_eq!(
            shown(&zoo, &view(&none)),
            [
                "- Zoo",
                " open",
                " count10",
                " - Count2",
                "  inner",
                "animals",
                "Bear"
            ]
        );
        let by = |sort| View {
            sort,
            start_open: false,
            ..view(&none)
        };
        assert_eq!(shown(&zoo, &by(Sort::Name)), ["animals", "Bear", "+ Zoo"]);
        assert_eq!(
            shown(&zoo, &by(Sort::Category)),
            ["Bear", "+ Zoo", "animals"]
        );
        let turned = HashSet::from(["/Zoo".to_owned()]);
        let closed = View {
            start_open: false,
            sort: Sort::Name,
            ..view(&turned)
        };
        assert_eq!(
            shown(&zoo, &closed),
            ["animals", "Bear", "- Zoo", " + Count2", " count10", " open"]
        );
        assert_eq!(zoo.branches().collect::<Vec<_>>(), ["/Zoo", "/Zoo/Count2"]);
    }

    #[test]
    fn hidden_kinds_take_their_children_with_them() {
        let zoo = zoo();
        let none = HashSet::new();
        let hidden = |kinds: &'static [u32]| move |kind: u32| kinds.contains(&kind);
        let (fields, all) = (hidden(&[6]), hidden(&[5, 6]));
        let without = |hidden| View {
            hidden,
            ..view(&none)
        };
        assert_eq!(
            shown(&zoo, &without(&fields)),
            ["- Zoo", " open", "animals", "Bear"]
        );
        assert_eq!(shown(&zoo, &without(&all)), ["Zoo", "animals", "Bear"]);
    }

    #[test]
    fn a_filter_keeps_the_way_to_each_match() {
        let zoo = zoo();
        // Even a closed symbol opens for a match in it.
        let turned = HashSet::from(["/Zoo".to_owned()]);
        let find = |query| View {
            query,
            ..view(&turned)
        };
        assert_eq!(shown(&zoo, &find("INN")), ["- Zoo", " - Count2", "  inner"]);
        assert_eq!(shown(&zoo, &find("oo")), ["Zoo"]);
        assert_eq!(shown(&zoo, &find("ar")), ["Bear"]);
        assert_eq!(shown(&zoo, &find("zz")), [""; 0]);
        // Without the filter, a match is only marked.
        let marked = View {
            filter: false,
            ..find("ar")
        };
        let rows = zoo.rows(&marked);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].hits, [2, 3]);
        assert_eq!(rows[1].hits, [0; 0]);
    }

    #[test]
    fn several_providers_have_a_row_each() {
        let provider = 29;
        let mut tree = tree(&[
            (0, "Words", provider, 3, 5),
            (1, "late", 5, 3, 5),
            (0, "Classes", provider, 0, 9),
            (1, "Zoo", 4, 0, 1),
            (1, "Bear", 4, 5, 9),
        ]);
        let none = HashSet::new();
        let by_name = View {
            sort: Sort::Name,
            ..view(&none)
        };
        let rows = ["- Words", " late", "- Classes", " Bear", " Zoo"];
        assert_eq!(shown(&tree, &by_name), rows);
        // Between their symbols, no provider counts.
        let at = |line| {
            let path = tree.path_at(pos(line, 1), &|_| false);
            let names = path.iter().map(|ix| tree.item(*ix).symbol.name.as_str());
            names.collect::<Vec<_>>().join(" ")
        };
        let places = [1, 2, 3, 5, 8].map(at);
        let expected = [
            "Classes Zoo",
            "",
            "Words late",
            "Words late",
            "Classes Bear",
        ];
        assert_eq!(places, expected);
        // Each of them has the problems of the text.
        tree.set_troubles(vec![(pos(5, 2), pos(5, 4), true)]);
        let has_one = (0..5).map(|ix| tree.item(ix).trouble.is_some());
        assert!(has_one.eq([false, true, false, false, true]));
    }

    #[test]
    fn the_cursor_finds_the_innermost_symbol_with_a_row() {
        let zoo = zoo();
        let name = |view: &View, line| {
            let rows = zoo.rows(view);
            let row = zoo.row_at(&rows, pos(line, 3))?;
            Some(zoo.item(rows[row].item).symbol.name.clone())
        };
        let none = HashSet::new();
        assert_eq!(name(&view(&none), 5).unwrap(), "inner");
        assert_eq!(name(&view(&none), 7).unwrap(), "Count2");
        assert_eq!(name(&view(&none), 9).unwrap(), "Zoo");
        assert_eq!(name(&view(&none), 20), None);
        let turned = HashSet::from(["/Zoo/Count2".to_owned()]);
        assert_eq!(name(&view(&turned), 5).unwrap(), "Count2");
    }

    #[test]
    fn problems_belong_to_the_innermost_symbol() {
        let mut zoo = zoo();
        let at = |line, error| (pos(line, 0), pos(line, 5), error);
        zoo.set_troubles(vec![
            at(11, false),
            at(5, true),
            at(5, false),
            at(1, false),
            at(40, true),
        ]);
        let trouble = |name: &str| {
            let item = zoo.items.iter().find(|item| item.symbol.name == name);
            item.unwrap().trouble.map(|t| (t.count, t.error))
        };
        assert_eq!(trouble("Zoo"), Some((0, true)));
        assert_eq!(trouble("open"), Some((1, false)));
        assert_eq!(trouble("count10"), None);
        assert_eq!(trouble("Count2"), Some((0, true)));
        assert_eq!(trouble("inner"), Some((2, true)));
        assert_eq!(trouble("Bear"), Some((1, false)));
        zoo.set_troubles(vec![]);
        assert!(zoo.items.iter().all(|item| item.trouble.is_none()));
    }

    #[test]
    fn symbols_with_the_same_name_stay_apart() {
        let tree = tree(&[
            (0, "it", 11, 0, 1),
            (0, "it", 11, 2, 3),
            (1, "it", 11, 3, 3),
        ]);
        let ids: HashSet<_> = tree.items.iter().map(|item| &item.id).collect();
        assert_eq!(ids.len(), 3);
    }
}
