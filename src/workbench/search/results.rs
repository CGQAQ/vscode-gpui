//! Rows of the Search view. All matches stay in one list, in the order in which
//! they are shown, so that every row stands for a range of them.
use crate::workbench::locale::say;
use crate::workspace::{
    Project,
    search::{Match, cells::Spot},
    tree::{NameKey, PathKey, file_key, path_key, type_key},
};
use gpui::SharedString;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Order {
    #[default]
    Path,
    Name,
    Type,
    Modified,
    Most,
    Fewest,
}

impl Order {
    pub fn parse(name: &str) -> Self {
        match name {
            "fileNames" => Self::Name,
            "type" => Self::Type,
            "modified" => Self::Modified,
            "countDescending" => Self::Most,
            "countAscending" => Self::Fewest,
            _ => Self::Path,
        }
    }
}

/// Which files and folders start closed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Collapse {
    #[default]
    None,
    Large,
    All,
}

impl Collapse {
    pub fn parse(name: &str) -> Self {
        match name {
            "auto" => Self::Large,
            "alwaysCollapse" => Self::All,
            _ => Self::None,
        }
    }
}

/// A row, whatever happens to the others.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A folder or a file.
    Path(PathBuf),
    Hit(PathBuf, Spot),
}

impl Key {
    pub fn hit(hit: &Match) -> Self {
        Self::Hit(hit.path.clone(), hit.spot())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Folder {
        path: PathBuf,
        /// Joined with the folders above that hold nothing else.
        name: SharedString,
        files: usize,
    },
    File,
    Hit,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub depth: usize,
    pub hits: Range<usize>,
    pub open: bool,
    pub item: Item,
}

impl Row {
    fn same_kind(&self, other: &Self) -> bool {
        std::mem::discriminant(&self.item) == std::mem::discriminant(&other.item)
    }

    pub fn path<'a>(&'a self, matches: &'a [Match]) -> Option<&'a Path> {
        match &self.item {
            Item::Folder { path, .. } => Some(path),
            _ => Some(&matches.get(self.hits.start)?.path),
        }
    }

    pub fn key(&self, matches: &[Match]) -> Option<Key> {
        match &self.item {
            Item::Hit => matches.get(self.hits.start).map(Key::hit),
            _ => Some(Key::Path(self.path(matches)?.to_owned())),
        }
    }
}

#[derive(Default)]
struct Folder {
    path: PathBuf,
    name: String,
    root: bool,
    folders: Vec<Folder>,
    /// Numbers of groups while the tree grows, then their matches.
    files: Vec<Range<usize>>,
    hits: Range<usize>,
    count: usize,
    total: usize,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Options {
    pub tree: bool,
    pub order: Order,
    pub collapse: Collapse,
}

#[derive(Default)]
pub struct Results {
    pub options: Options,
    pub modified: HashMap<PathBuf, SystemTime>,
    top: Folder,
    rows: Vec<Row>,
    /// What the user opened or closed, whatever the setting says.
    open: HashMap<PathBuf, bool>,
    pub cursor: Option<Key>,
    anchor: Option<Key>,
    chosen: HashSet<Key>,
}

/// Sorts files and folders. Each order leaves the other fields alone.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    file: bool,
    number: i128,
    kind: Option<[NameKey; 2]>,
    name: Option<NameKey>,
    path: Vec<PathKey>,
}

fn time(at: Option<&SystemTime>) -> i128 {
    at.and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |at| at.as_nanos() as i128)
}

impl Results {
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Forget what belongs to the last query.
    pub fn reset(&mut self) {
        let options = self.options;
        *self = Self {
            options,
            ..Self::default()
        };
    }

    /// The names lead from the folder above to this file or folder.
    fn rank(&self, file: bool, count: usize, names: &Path, path: &Path) -> Rank {
        let order = self.options.order;
        let name = names.file_name().unwrap_or_default().to_string_lossy();
        Rank {
            file: self.options.tree && file,
            number: match order {
                Order::Most => -(count as i128),
                Order::Fewest => count as i128,
                Order::Modified if file => -time(self.modified.get(path)),
                _ => 0,
            },
            kind: (order == Order::Type).then(|| type_key(&name)),
            name: (order == Order::Name).then(|| file_key(&name)),
            path: path_key(names),
        }
    }

    /// Put the matches in order and find their files and folders again.
    pub fn arrange(&mut self, matches: &mut Vec<Match>, project: &Project) {
        let mut groups: Vec<Vec<Match>> = Vec::new();
        for hit in matches.drain(..) {
            match groups.last_mut() {
                Some(group) if group[0].path == hit.path => group.push(hit),
                _ => groups.push(vec![hit]),
            }
        }
        let mut roots: Vec<Folder> = project
            .folders
            .iter()
            .map(|folder| Folder {
                path: folder.path.clone(),
                name: folder.name.clone(),
                root: true,
                ..Default::default()
            })
            .collect();
        // Open files that belong to no folder of the workspace.
        roots.push(Folder {
            name: say("Other files").into(),
            root: true,
            ..Default::default()
        });
        for (ix, group) in groups.iter().enumerate() {
            let path = &group[0].path;
            let root = project
                .folder(path)
                .and_then(|folder| project.folders.iter().position(|f| f.path == folder.path))
                .unwrap_or(roots.len() - 1);
            let mut folder = &mut roots[root];
            let inside = path.strip_prefix(&folder.path).ok().and_then(Path::parent);
            if self.options.tree && root < project.folders.len() {
                for part in inside.into_iter().flat_map(Path::components) {
                    let name = part.as_os_str().to_string_lossy();
                    let at = match folder.folders.iter().rposition(|f| f.name == name) {
                        Some(at) => at,
                        None => {
                            folder.folders.push(Folder {
                                path: folder.path.join(part),
                                name: name.into_owned(),
                                ..Default::default()
                            });
                            folder.folders.len() - 1
                        }
                    };
                    folder = &mut folder.folders[at];
                }
            }
            folder.files.push(ix..ix + 1);
        }
        roots.retain(|root| !root.files.is_empty() || !root.folders.is_empty());
        let mut groups: Vec<_> = groups.into_iter().map(Some).collect();
        for root in &mut roots {
            self.settle(root, &mut groups, matches);
        }
        self.top = Folder {
            hits: 0..matches.len(),
            folders: roots,
            ..Default::default()
        };
        self.layout(matches);
        self.keep_known(matches);
    }

    fn settle(
        &self,
        folder: &mut Folder,
        groups: &mut [Option<Vec<Match>>],
        matches: &mut Vec<Match>,
    ) {
        fn count(folder: &mut Folder, groups: &[Option<Vec<Match>>]) {
            folder.count = folder.files.len();
            folder.total = (folder.files.iter())
                .map(|file| groups[file.start].as_ref().map_or(0, Vec::len))
                .sum();
            for child in &mut folder.folders {
                count(child, groups);
                folder.count += child.count;
                folder.total += child.total;
            }
        }
        if folder.root {
            count(folder, groups);
        }
        folder
            .folders
            .sort_by_cached_key(|f| self.rank(false, f.total, Path::new(&f.name), &f.path));
        folder.files.sort_by_cached_key(|file| {
            let group = groups[file.start].as_ref().unwrap();
            let path = &group[0].path;
            let short = path.strip_prefix(&folder.path).unwrap_or(path);
            self.rank(true, group.len(), short, path)
        });
        let start = matches.len();
        for child in &mut folder.folders {
            self.settle(child, groups, matches);
        }
        for file in &mut folder.files {
            let first = matches.len();
            matches.extend(groups[file.start].take().unwrap());
            *file = first..matches.len();
        }
        folder.hits = start..matches.len();
    }

    fn opens(&self, path: &Path, count: usize, only: bool) -> bool {
        if let Some(open) = self.open.get(path) {
            return *open;
        }
        match self.options.collapse {
            Collapse::None => true,
            Collapse::Large => count <= 10 || only,
            Collapse::All => false,
        }
    }

    fn layout(&mut self, matches: &[Match]) {
        let mut rows = Vec::new();
        match &self.top.folders[..] {
            // One root needs no row of its own.
            [root] => self.inside(root, 0, matches, &mut rows),
            roots => {
                for root in roots {
                    self.folder_row(root, root.name.clone(), 0, matches, &mut rows);
                }
            }
        }
        self.rows = rows;
    }

    fn folder_row(
        &self,
        folder: &Folder,
        name: String,
        depth: usize,
        matches: &[Match],
        rows: &mut Vec<Row>,
    ) {
        if let ([only], []) = (&folder.folders[..], &folder.files[..])
            && !folder.root
        {
            let separator = match crate::remote::is(&folder.path) {
                true => "/",
                false => std::path::MAIN_SEPARATOR_STR,
            };
            let name = format!("{name}{separator}{}", only.name);
            return self.folder_row(only, name, depth, matches, rows);
        }
        let open = self.opens(&folder.path, folder.count, false);
        rows.push(Row {
            depth,
            hits: folder.hits.clone(),
            open,
            item: Item::Folder {
                path: folder.path.clone(),
                name: name.into(),
                files: folder.count,
            },
        });
        if open {
            self.inside(folder, depth + 1, matches, rows);
        }
    }

    fn inside(&self, folder: &Folder, depth: usize, matches: &[Match], rows: &mut Vec<Row>) {
        for child in &folder.folders {
            self.folder_row(child, child.name.clone(), depth, matches, rows);
        }
        for file in &folder.files {
            let open = self.opens(&matches[file.start].path, file.len(), matches.len() == 1);
            rows.push(Row {
                depth,
                hits: file.clone(),
                open,
                item: Item::File,
            });
            if open {
                rows.extend(file.clone().map(|ix| Row {
                    depth: depth + 1,
                    hits: ix..ix + 1,
                    open: false,
                    item: Item::Hit,
                }));
            }
        }
    }

    /// The selection survives as long as its rows exist somewhere.
    fn keep_known(&mut self, matches: &[Match]) {
        if self.cursor.is_none() && self.chosen.is_empty() {
            return;
        }
        let mut known: HashSet<Key> = matches.iter().map(Key::hit).collect();
        for hit in matches {
            for path in hit.path.ancestors() {
                if !known.insert(Key::Path(path.to_owned())) {
                    break;
                }
            }
        }
        self.chosen.retain(|key| known.contains(key));
        for key in [&mut self.cursor, &mut self.anchor] {
            *key = key.take().filter(|key| known.contains(key));
        }
    }

    pub fn position(&self, key: &Key, matches: &[Match]) -> Option<usize> {
        self.rows.iter().position(|row| match (key, &row.item) {
            (Key::Hit(path, spot), Item::Hit) => {
                let hit = &matches[row.hits.start];
                hit.spot() == *spot && hit.path == *path
            }
            (Key::Path(key), Item::Folder { path, .. }) => key == path,
            (Key::Path(key), Item::File) => *key == matches[row.hits.start].path,
            _ => false,
        })
    }

    pub fn at(&self, matches: &[Match]) -> Option<usize> {
        self.position(self.cursor.as_ref()?, matches)
    }

    pub fn is_chosen(&self, key: &Key) -> bool {
        self.chosen.contains(key)
    }

    pub fn many(&self) -> bool {
        self.chosen.len() > 1
    }

    pub fn choose(&mut self, key: Key) {
        self.chosen = HashSet::from([key.clone()]);
        self.anchor = Some(key.clone());
        self.cursor = Some(key);
    }

    pub fn also(&mut self, key: Key) {
        if !self.chosen.remove(&key) {
            self.chosen.insert(key.clone());
        }
        self.anchor = Some(key.clone());
        self.cursor = Some(key);
    }

    /// Everything from where the selection began up to this row.
    pub fn up_to(&mut self, row: usize, matches: &[Match]) {
        let from = self.anchor.as_ref();
        let from = from.and_then(|key| self.position(key, matches));
        let from = from.unwrap_or(row);
        let keys = self.rows[from.min(row)..=from.max(row)].iter();
        self.chosen = keys.filter_map(|row| row.key(matches)).collect();
        self.anchor = self.rows[from].key(matches);
        self.cursor = self.rows[row].key(matches);
    }

    pub fn choose_all(&mut self, matches: &[Match]) {
        let keys = self.rows.iter().filter_map(|row| row.key(matches));
        self.chosen = keys.collect();
    }

    /// The rows that a command is about. A row inside another one counts once.
    pub fn targets(&self, matches: &[Match]) -> Vec<&Row> {
        let Some(at) = self.at(matches) else {
            return vec![];
        };
        let cursor = &self.rows[at];
        if !(cursor.key(matches)).is_some_and(|key| self.chosen.contains(&key)) {
            return vec![cursor];
        }
        let mut end = 0;
        let chosen = |row: &&Row| (row.key(matches)).is_some_and(|key| self.chosen.contains(&key));
        let mut rows: Vec<_> = self.rows.iter().filter(chosen).collect();
        rows.retain(|row| {
            let new = row.hits.start >= end;
            end = end.max(row.hits.end);
            new
        });
        rows
    }

    pub fn set_open(&mut self, row: usize, open: bool, matches: &[Match]) {
        if let Some(path) = self.rows.get(row).and_then(|row| row.path(matches)) {
            self.open.insert(path.to_owned(), open);
            self.layout(matches);
        }
    }

    fn folders(&self) -> Vec<&Folder> {
        let mut all: Vec<&Folder> = self.top.folders.iter().collect();
        let mut ix = 0;
        while ix < all.len() {
            all.extend(&all[ix].folders);
            ix += 1;
        }
        all
    }

    /// Open all folders and files with these matches.
    pub fn expand(&mut self, hits: Range<usize>, matches: &[Match]) {
        let touches = |range: &Range<usize>| range.start < hits.end && hits.start < range.end;
        let mut paths = vec![];
        for folder in self.folders() {
            if touches(&folder.hits) {
                paths.push(folder.path.clone());
            }
            let files = folder.files.iter().filter(|file| touches(file));
            paths.extend(files.map(|file| matches[file.start].path.clone()));
        }
        self.open.extend(paths.into_iter().map(|path| (path, true)));
        self.layout(matches);
    }

    /// Open or close a row with all the folders and files in it.
    pub fn turn_all(&mut self, row: usize, matches: &[Match]) {
        let Some(row) = self.rows.get(row) else {
            return;
        };
        let (open, Some(top)) = (!row.open, row.path(matches)) else {
            return;
        };
        let folders = self.folders().into_iter().flat_map(|folder| {
            let files = folder.files.iter().map(|file| &matches[file.start].path);
            files.chain([&folder.path])
        });
        let inside = folders.filter(|path| path.starts_with(top));
        let inside: Vec<_> = inside.map(|path| (path.clone(), open)).collect();
        self.open.extend(inside);
        self.layout(matches);
    }

    /// Something can still be closed.
    pub fn any_open(&self) -> bool {
        self.rows.iter().any(|row| row.open)
    }

    /// Close the deepest level that is open. Files go first.
    pub fn collapse(&mut self, matches: &[Match]) {
        let has = |test: fn(&Row) -> bool| self.rows.iter().any(test);
        let folder = |row: &Row| matches!(row.item, Item::Folder { .. });
        let hits =
            has(|row| row.item == Item::Hit) && has(|row| row.depth == 0 && row.item != Item::File);
        let roots = self.top.folders.len() > 1;
        let deeper = roots && self.rows.iter().any(|row| row.depth > 0 && folder(row));
        let close: Vec<_> = self
            .rows
            .iter()
            .filter(|row| match (hits, deeper) {
                (true, _) => row.item == Item::File,
                (false, true) => row.depth > 0,
                _ => row.item != Item::Hit,
            })
            .filter_map(|row| row.path(matches).map(Path::to_owned))
            .collect();
        self.open
            .extend(close.into_iter().map(|path| (path, false)));
        self.layout(matches);
        // The cursor stays in sight.
        if self.cursor.is_some() && self.at(matches).is_none() {
            let row = self.rows.iter().rposition(|row| {
                let key = self.cursor.as_ref().unwrap();
                let (Key::Path(path) | Key::Hit(path, _)) = key;
                match &row.item {
                    Item::Folder { path: folder, .. } => path.starts_with(folder),
                    Item::File => matches[row.hits.start].path == *path,
                    Item::Hit => false,
                }
            });
            match row.and_then(|row| self.rows[row].key(matches)) {
                Some(key) => self.choose(key),
                None => self.forget(),
            }
        }
    }

    /// Matches that moved in their file stay chosen.
    pub fn rename(&mut self, moved: &HashMap<Key, Key>) {
        let new = |key: Key| moved.get(&key).cloned().unwrap_or(key);
        self.cursor = self.cursor.take().map(new);
        self.anchor = self.anchor.take().map(new);
        self.chosen = self.chosen.drain().map(new).collect();
    }

    pub fn forget(&mut self) {
        self.cursor = None;
        self.anchor = None;
        self.chosen.clear();
    }

    /// The match before or after the cursor, around the ends of the list.
    pub fn step(&self, back: bool, matches: &[Match]) -> Option<usize> {
        let last = matches.len().checked_sub(1)?;
        let Some(row) = self.at(matches).map(|at| &self.rows[at]) else {
            return Some(if back { last } else { 0 });
        };
        let inside = row.item != Item::Hit;
        Some(match back {
            true => row.hits.start.checked_sub(1).unwrap_or(last),
            false if inside => row.hits.start,
            false if row.hits.end > last => 0,
            false => row.hits.end,
        })
    }

    /// Where the cursor goes when these matches disappear: on to the next row
    /// of its kind, or back to the last one.
    pub fn after(&self, gone: &[Range<usize>], matches: &[Match]) -> Option<Key> {
        let at = self.at(matches)?;
        let current = &self.rows[at];
        let stays = |ix: usize| !gone.iter().any(|range| range.contains(&ix));
        if current.item == Item::Hit {
            let from = current.hits.start;
            let next = (from..matches.len()).find(|ix| stays(*ix));
            let next = next.or_else(|| (0..from).rev().find(|ix| stays(*ix)));
            return next.map(|ix| Key::hit(&matches[ix]));
        }
        let fits = |row: &&Row| row.same_kind(current) && row.hits.clone().any(stays);
        let next = self.rows[at..].iter().find(fits);
        let next = next.or_else(|| self.rows[..at].iter().rev().find(fits));
        next.and_then(|row| row.key(matches))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::search::{Buffers, Query, find_all};
    use std::fs;

    struct Fixture {
        _dir: tempfile::TempDir,
        project: Project,
        matches: Vec<Match>,
        results: Results,
    }

    impl Fixture {
        fn new(roots: &[&str], files: &[(&str, &str)]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let base = crate::workspace::canonicalize(dir.path()).unwrap();
            for (path, text) in files {
                let path = base.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            let roots = roots.iter().map(|root| base.join(root)).collect();
            let project = Project::open(roots).unwrap();
            let query = Query {
                term: "x".into(),
                ..Default::default()
            };
            let found = find_all(
                &project,
                &Default::default(),
                &query,
                &Buffers::new(),
                |_| crate::document::Encoding::Utf8,
                || false,
            );
            let mut fixture = Self {
                _dir: dir,
                project,
                matches: found.unwrap().hits,
                results: Default::default(),
            };
            fixture.arrange(false, Order::Path);
            fixture
        }

        fn arrange(&mut self, tree: bool, order: Order) {
            self.results.options.tree = tree;
            self.results.options.order = order;
            self.results.arrange(&mut self.matches, &self.project);
        }

        /// Rows as indented text. Matches show their column.
        fn show(&self) -> Vec<String> {
            let line = |row: &Row| {
                let hit = &self.matches[row.hits.start];
                let text = match &row.item {
                    Item::Folder { name, files, .. } => {
                        format!("{}/ {files}", name.replace('\\', "/"))
                    }
                    Item::File => format!(
                        "{} {}",
                        hit.path.file_name().unwrap().to_string_lossy(),
                        row.hits.len()
                    ),
                    Item::Hit => format!("@{}", hit.start.character),
                };
                format!("{}{text}", " ".repeat(row.depth))
            };
            self.results.rows().iter().map(line).collect()
        }

        fn files(&self) -> Vec<String> {
            let rows = self.results.rows().iter();
            let files = rows.filter(|row| row.item == Item::File);
            files
                .map(|row| {
                    let path = &self.matches[row.hits.start].path;
                    path.file_name().unwrap().to_string_lossy().into_owned()
                })
                .collect()
        }

        fn go(&mut self, row: usize) {
            let key = self.results.rows()[row].key(&self.matches).unwrap();
            self.results.choose(key);
        }

        fn row(&self) -> Option<usize> {
            self.results.at(&self.matches)
        }
    }

    fn sample() -> Fixture {
        Fixture::new(
            &[""],
            &[
                ("src/deep/er/b2.rs", "x"),
                ("src/deep/er/b10.rs", "x x"),
                ("src/z.txt", "xxx"),
                ("docs/a.md", "x"),
                ("m.rs", "x"),
            ],
        )
    }

    #[test]
    fn a_list_shows_files_and_a_tree_joins_folders() {
        let mut found = sample();
        let list = [
            "m.rs 1", " @0", "a.md 1", " @0", "z.txt 3", " @0", " @1", " @2", "b2.rs 1", " @0",
            "b10.rs 2", " @0", " @2",
        ];
        assert_eq!(found.show(), list);
        found.arrange(true, Order::Path);
        let tree = [
            "docs/ 1",
            " a.md 1",
            "  @0",
            "src/ 3",
            " deep/er/ 2",
            "  b2.rs 1",
            "   @0",
            "  b10.rs 2",
            "   @0",
            "   @2",
            " z.txt 3",
            "  @0",
            "  @1",
            "  @2",
            "m.rs 1",
            " @0",
        ];
        assert_eq!(found.show(), tree);
        // Going back and forth loses nothing.
        found.arrange(false, Order::Path);
        assert_eq!(found.show(), list);
        assert_eq!(found.matches.len(), 8);
    }

    #[test]
    fn a_row_closes_and_opens_with_all_in_it() {
        let mut found = sample();
        found.arrange(true, Order::Path);
        found.results.turn_all(3, &found.matches);
        let closed = ["docs/ 1", " a.md 1", "  @0", "src/ 3", "m.rs 1", " @0"];
        assert_eq!(found.show(), closed);
        // Everything inside is closed as well.
        found.results.set_open(3, true, &found.matches);
        let folder = [&closed[..4], &[" deep/er/ 2", " z.txt 3"], &closed[4..]].concat();
        assert_eq!(found.show(), folder);
        found.results.set_open(3, false, &found.matches);
        found.results.turn_all(3, &found.matches);
        assert_eq!(found.show().len(), 16);
    }

    #[test]
    fn files_sort_by_name_type_count_or_time() {
        let mut found = sample();
        found.arrange(false, Order::Name);
        assert_eq!(found.files(), ["a.md", "b2.rs", "b10.rs", "m.rs", "z.txt"]);
        found.arrange(false, Order::Type);
        assert_eq!(found.files(), ["a.md", "b2.rs", "b10.rs", "m.rs", "z.txt"]);
        found.arrange(false, Order::Most);
        assert_eq!(found.files(), ["z.txt", "b10.rs", "m.rs", "a.md", "b2.rs"]);
        found.arrange(false, Order::Fewest);
        assert_eq!(found.files(), ["m.rs", "a.md", "b2.rs", "b10.rs", "z.txt"]);
        for (at, name) in [(1, "z.txt"), (3, "a.md"), (2, "m.rs")] {
            let hit = found.matches.iter().find(|hit| hit.path.ends_with(name));
            let path = hit.unwrap().path.clone();
            let at = UNIX_EPOCH + std::time::Duration::from_secs(at);
            found.results.modified.insert(path, at);
        }
        found.arrange(false, Order::Modified);
        assert_eq!(found.files(), ["a.md", "m.rs", "z.txt", "b2.rs", "b10.rs"]);
        // Folders stay above files in a tree.
        found.arrange(true, Order::Most);
        let depth = |depth| {
            let rows = found.show().into_iter();
            rows.filter(|row| row.len() - row.trim_start().len() == depth)
                .collect::<Vec<_>>()
        };
        assert_eq!(depth(0), ["src/ 3", "docs/ 1", "m.rs 1"]);
        let setting = |name| Order::parse(name);
        assert_eq!(setting("countAscending"), Order::Fewest);
        assert_eq!(setting("other"), Order::Path);
    }

    #[test]
    fn roots_show_only_when_several_have_matches() {
        let files = [("b/one", "x"), ("a/two", "x"), ("c/none", "y")];
        let found = Fixture::new(&["b", "a", "c"], &files);
        // Roots keep the order of the workspace.
        let expected = ["b/ 1", " one 1", "  @0", "a/ 1", " two 1", "  @0"];
        assert_eq!(found.show(), expected);
        let found = Fixture::new(&["c", "a"], &files);
        assert_eq!(found.show(), ["two 1", " @0"]);
    }

    #[test]
    fn settings_close_large_files_or_all() {
        let mut found = Fixture::new(&[""], &[("a", &"x".repeat(11)), ("b", &"x".repeat(10))]);
        found.results.options.collapse = Collapse::parse("auto");
        found.arrange(false, Order::Path);
        assert_eq!(found.show()[..3], ["a 11", "b 10", " @0"]);
        found.results.options.collapse = Collapse::parse("alwaysCollapse");
        found.arrange(false, Order::Path);
        assert_eq!(found.show(), ["a 11", "b 10"]);
        // An opened file stays open when the same search runs again.
        found.results.set_open(1, true, &found.matches);
        found.arrange(false, Order::Path);
        assert_eq!(found.show().len(), 12);
        found.results.reset();
        found.arrange(false, Order::Path);
        assert_eq!(found.show().len(), 2);
    }

    #[test]
    fn collapsing_goes_one_level_at_a_time() {
        let mut found = sample();
        found.arrange(true, Order::Path);
        let row = found.show().iter().position(|row| row == "   @2").unwrap();
        found.go(row);
        found.results.collapse(&found.matches);
        let files = [
            "docs/ 1",
            " a.md 1",
            "src/ 3",
            " deep/er/ 2",
            "  b2.rs 1",
            "  b10.rs 2",
            " z.txt 3",
            "m.rs 1",
        ];
        assert_eq!(found.show(), files);
        // The cursor went to the file of its match.
        assert_eq!(found.row(), Some(5));
        found.results.collapse(&found.matches);
        assert_eq!(found.show(), ["docs/ 1", "src/ 3", "m.rs 1"]);
        assert_eq!(found.row(), Some(1));
        assert!(!found.results.any_open());
        found.results.expand(0..found.matches.len(), &found.matches);
        assert_eq!(found.show().len(), 16);
        assert!(found.results.any_open());
        // A list closes in one step.
        found.arrange(false, Order::Path);
        found.results.collapse(&found.matches);
        assert_eq!(found.show().len(), 5);
    }

    #[test]
    fn stepping_goes_around_and_opens_closed_files() {
        let mut found = sample();
        let step = |found: &mut Fixture, back| {
            let hit = found.results.step(back, &found.matches).unwrap();
            found.results.expand(hit..hit + 1, &found.matches);
            found.results.choose(Key::hit(&found.matches[hit]));
            hit
        };
        assert_eq!(step(&mut found, false), 0);
        assert_eq!(step(&mut found, true), 7);
        assert_eq!(step(&mut found, false), 0);
        found.results.collapse(&found.matches);
        assert_eq!(found.row(), Some(0));
        assert_eq!(step(&mut found, false), 0);
        assert_eq!(step(&mut found, false), 1);
        assert_eq!(found.show()[2..4], ["a.md 1", " @0"]);
        // From a file, back is the match before it.
        found.go(2);
        assert_eq!(step(&mut found, true), 0);
        assert_eq!(Results::default().step(false, &[]), None);
    }

    #[test]
    fn commands_apply_to_the_selection_or_the_cursor() {
        let mut found = sample();
        let ranges = |found: &Fixture| {
            let rows = found.results.targets(&found.matches);
            rows.iter()
                .map(|row| (row.hits.start, row.hits.end))
                .collect::<Vec<_>>()
        };
        assert!(ranges(&found).is_empty());
        found.go(4);
        assert_eq!(ranges(&found), [(2, 5)]);
        // Matches inside a chosen file are part of it.
        found.results.up_to(8, &found.matches);
        assert_eq!(ranges(&found), [(2, 5), (5, 6)]);
        assert!(found.results.many());
        let key = found.results.rows()[0].key(&found.matches).unwrap();
        found.results.also(key.clone());
        assert_eq!(ranges(&found), [(0, 1), (2, 5), (5, 6)]);
        // Without the row of the cursor, only that row counts.
        found.results.also(key);
        assert_eq!(ranges(&found), [(0, 1)]);
        found.results.choose_all(&found.matches);
        assert_eq!(ranges(&found).last(), Some(&(6, 8)));
    }

    #[test]
    fn the_cursor_moves_on_when_its_row_goes() {
        let mut found = sample();
        let remove = |found: &mut Fixture| {
            let gone: Vec<_> = (found.results.targets(&found.matches).iter())
                .map(|row| row.hits.clone())
                .collect();
            let next = found.results.after(&gone, &found.matches);
            for range in gone.iter().rev() {
                found.matches.drain(range.clone());
            }
            if let Some(key) = next {
                found.results.choose(key);
            }
            found.arrange(false, Order::Path);
        };
        found.go(5);
        remove(&mut found);
        assert_eq!(found.show()[4..7], ["z.txt 2", " @1", " @2"]);
        assert_eq!(found.row(), Some(5));
        // The last match of a file takes the file along.
        found.results.up_to(6, &found.matches);
        remove(&mut found);
        assert_eq!(found.files(), ["m.rs", "a.md", "b2.rs", "b10.rs"]);
        assert_eq!(found.show()[found.row().unwrap()], " @0");
        found.go(6);
        remove(&mut found);
        assert_eq!(found.files(), ["m.rs", "a.md", "b2.rs"]);
        assert_eq!(found.row(), Some(4));
        found.results.choose_all(&found.matches);
        remove(&mut found);
        assert!(found.show().is_empty() && found.row().is_none());
    }
}
