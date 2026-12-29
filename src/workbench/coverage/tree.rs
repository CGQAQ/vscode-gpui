//! The rows of the Test Coverage view: folders, files and their functions.
use super::*;
use crate::workbench::locale::say;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use tree_find::{Names, Query};

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) enum Order {
    #[default]
    Location,
    Coverage,
    Name,
}

impl Order {
    pub const ALL: [(Self, &str, &str); 3] = [
        (
            Self::Location,
            "Sort by Location",
            "Files are sorted alphabetically, declarations are sorted by position",
        ),
        (
            Self::Coverage,
            "Sort by Coverage",
            "Files and declarations are sorted by total coverage",
        ),
        (
            Self::Name,
            "Sort by Name",
            "Files and declarations are sorted alphabetically",
        ),
    ];

    pub fn index(self) -> usize {
        (Self::ALL.iter())
            .position(|(order, ..)| *order == self)
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Kind {
    Folder(PathBuf),
    File(usize),
    /// The file and the place in its list of functions.
    Function(usize, usize),
    Note,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Row {
    pub kind: Kind,
    pub key: String,
    pub label: String,
    pub depth: usize,
    /// None if nothing is below it.
    pub open: Option<bool>,
    /// None while the list shows only what one test ran.
    pub sums: Option<Sums>,
}

impl Row {
    /// The texts that a search looks at.
    pub fn names(&self) -> Names {
        match self.kind {
            Kind::Note => vec![],
            _ => vec![self.label.clone()],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Function {
    pub name: String,
    pub start: Pos,
    pub end: Pos,
    pub count: u64,
    /// What ran inside it, if the report has its range.
    pub sums: Option<Sums>,
    /// The function around it.
    parent: Option<usize>,
}

/// Functions inside each other, and how much of each one ran.
pub(super) fn functions(entries: &[CoverageEntry]) -> Vec<Function> {
    let mut statements: Vec<_> = entries.iter().filter(|e| !e.declaration).collect();
    statements.sort_by_key(|e| e.start);
    let mut declared: Vec<_> = entries.iter().filter(|e| e.declaration).collect();
    // The outer one of two comes first.
    declared.sort_by_key(|e| (e.start, std::cmp::Reverse(e.end)));
    let mut all: Vec<Function> = Vec::new();
    let mut around: Vec<usize> = Vec::new();
    // Functions inside each other look at the same statements again.
    let mut budget = 2_000_000usize;
    for entry in declared {
        while around.last().is_some_and(|ix| all[*ix].end < entry.end) {
            around.pop();
        }
        let ranged = entry.start < entry.end;
        let from = statements.partition_point(|e| e.start < entry.start);
        let to = statements.partition_point(|e| e.start < entry.end);
        let sums = (ranged && entry.count > 0 && budget >= to - from).then(|| {
            budget -= to - from;
            let mut sums = Sums {
                branches: Some(Default::default()),
                ..Default::default()
            };
            for inner in statements[from..to].iter().filter(|e| e.end <= entry.end) {
                sums.add(&Sums {
                    statements: CoverageCount {
                        covered: u64::from(inner.count > 0),
                        total: 1,
                    },
                    functions: None,
                    branches: Some(CoverageCount {
                        covered: inner.arms.iter().filter(|arm| arm.count > 0).count() as u64,
                        total: inner.arms.len() as u64,
                    }),
                });
            }
            sums
        });
        let parent = around.last().copied();
        if ranged {
            around.push(all.len());
        }
        all.push(Function {
            name: entry.name.clone(),
            start: entry.start,
            end: entry.end,
            count: entry.count,
            sums,
            parent,
        });
    }
    all
}

#[derive(Debug)]
pub(super) enum Functions {
    Loading(u64),
    Known(Vec<Function>),
    Failed(String),
}

#[derive(Default)]
struct Folder {
    folders: BTreeMap<OsString, Folder>,
    files: Vec<usize>,
}

#[derive(Default)]
pub(in crate::workbench) struct Tree {
    pub rows: Vec<Row>,
    pub selected: Option<String>,
    pub(super) functions: HashMap<String, Functions>,
    /// Rows that aren't as they start out: folders open, everything else closed.
    toggled: HashSet<String>,
    /// Whether the names of tasks tell two rows of a file apart.
    pub several_tasks: bool,
    /// What rows need to have, while a search hides the others.
    pub wanted: Option<Query>,
    /// Totals of all files and of the folders around them.
    sums: HashMap<PathBuf, Sums>,
}

struct Builder<'a> {
    tree: &'a Tree,
    files: &'a [Report],
    order: Order,
    /// Whether the rows are those of one test. They have no totals.
    filtered: bool,
    rows: Vec<Row>,
}

impl Tree {
    pub fn sums(&self, path: &Path) -> Option<&Sums> {
        self.sums.get(path)
    }

    pub(super) fn count(&mut self, files: &[Report]) {
        self.sums.clear();
        self.several_tasks = files.windows(2).any(|w| w[0].file.task != w[1].file.task);
        for report in files {
            let own = Sums::from(&report.file);
            for path in report.file.path.ancestors() {
                self.sums.entry(path.to_owned()).or_default().add(&own);
            }
        }
    }

    pub(super) fn rebuild(
        &mut self,
        files: &[Report],
        shown: &[usize],
        filtered: bool,
        order: Order,
    ) {
        let mut top = Folder::default();
        for ix in shown {
            let mut folder = &mut top;
            if let Some(parent) = files[*ix].file.path.parent() {
                for part in parent.iter() {
                    folder = folder.folders.entry(part.to_owned()).or_default();
                }
            }
            folder.files.push(*ix);
        }
        let mut builder = Builder {
            tree: self,
            files,
            order,
            filtered,
            rows: Vec::new(),
        };
        // Start where the paths of the files are no longer the same.
        let (mut folder, mut path) = (&top, PathBuf::new());
        while folder.files.is_empty() && folder.folders.len() == 1 {
            let (name, only) = folder.folders.iter().next().unwrap();
            path.push(name);
            folder = only;
        }
        let alone = folder.files.len() == 1 && folder.folders.is_empty();
        if alone || path.file_name().is_none() {
            builder.children(folder, &path, 0);
        } else {
            let label = name(&path);
            builder.folder(folder, path, label, 0);
        }
        let rows = builder.rows;
        self.rows = match &self.wanted {
            Some(query) => {
                let mut rows = query.sift(rows, |row| row.depth, Row::names);
                for row in rows.iter_mut().filter(|row| row.open.is_some()) {
                    row.open = Some(self.is_open(&row.kind, &row.key));
                }
                tree_find::fold(rows, |row| row.depth, |row| row.open == Some(false))
            }
            None => rows,
        };
    }

    fn is_open(&self, kind: &Kind, key: &str) -> bool {
        Self::usual(kind) != self.toggled.contains(key)
    }

    fn usual(kind: &Kind) -> bool {
        matches!(kind, Kind::Folder(_))
    }

    pub fn position(&self) -> Option<usize> {
        let key = self.selected.as_ref()?;
        self.rows.iter().position(|row| row.key == *key)
    }

    /// The caller has to rebuild the rows.
    pub(super) fn set(&mut self, ix: usize, open: bool) {
        let Some(row) = self.rows.get(ix).filter(|row| row.open.is_some()) else {
            return;
        };
        if Self::usual(&row.kind) == open {
            self.toggled.remove(&row.key);
        } else {
            self.toggled.insert(row.key.clone());
        }
    }

    pub(super) fn close_all(&mut self) {
        // Closing a folder leaves out what is below it, so ask the totals.
        self.toggled = self
            .sums
            .keys()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
    }
}

impl Builder<'_> {
    /// A search looks into closed rows, too, as far as they are known.
    fn open(&self, kind: &Kind, key: &str) -> bool {
        let known = || match kind {
            Kind::File(_) => matches!(self.tree.functions.get(key), Some(Functions::Known(_))),
            _ => true,
        };
        self.tree.wanted.is_some() && known() || self.tree.is_open(kind, key)
    }

    fn folder(&mut self, folder: &Folder, path: PathBuf, label: String, depth: usize) {
        let key = path.to_string_lossy().into_owned();
        let kind = Kind::Folder(path.clone());
        let open = self.open(&kind, &key);
        self.rows.push(Row {
            kind,
            key,
            label,
            depth,
            open: Some(open),
            sums: self.sums(&path),
        });
        if open {
            self.children(folder, &path, depth + 1);
        }
    }

    fn sums(&self, path: &Path) -> Option<Sums> {
        self.tree.sums(path).copied().filter(|_| !self.filtered)
    }

    fn children(&mut self, folder: &Folder, path: &Path, depth: usize) {
        enum Child<'a> {
            Folder(&'a Folder, String),
            File(usize),
        }
        let mut children = Vec::new();
        for (part, mut inner) in &folder.folders {
            // A folder with nothing but another folder shares its row.
            let mut path = path.join(part);
            let mut label = part.to_string_lossy().into_owned();
            while inner.files.is_empty() && inner.folders.len() == 1 {
                let (part, only) = inner.folders.iter().next().unwrap();
                path.push(part);
                label.push(std::path::MAIN_SEPARATOR);
                label.push_str(&part.to_string_lossy());
                inner = only;
            }
            children.push((path, Child::Folder(inner, label)));
        }
        for ix in &folder.files {
            children.push((self.files[*ix].file.path.clone(), Child::File(*ix)));
        }
        let total = |path: &Path, child: &Child| match child {
            Child::File(ix) => Sums::from(&self.files[*ix].file).total(),
            Child::Folder(..) => self.tree.sums(path).map_or(1., Sums::total),
        };
        let by_coverage = self.order == Order::Coverage && !self.filtered;
        let mut children: Vec<_> = children
            .into_iter()
            .map(|(path, child)| {
                let rank = if by_coverage {
                    -total(&path, &child)
                } else {
                    0.
                };
                let name = path.to_string_lossy().to_lowercase();
                (rank, name, path, child)
            })
            .collect();
        children.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, _, path, child) in children {
            match child {
                Child::Folder(folder, label) => self.folder(folder, path, label, depth),
                Child::File(ix) => self.file(ix, depth),
            }
        }
    }

    fn file(&mut self, ix: usize, depth: usize) {
        let file = &self.files[ix].file;
        let kind = Kind::File(ix);
        let expands = !self.filtered && file.functions.is_some_and(|count| count.total > 0);
        let open = expands.then(|| self.open(&kind, &file.id));
        self.rows.push(Row {
            kind,
            key: file.id.clone(),
            label: name(&file.path),
            depth,
            open,
            sums: (!self.filtered).then(|| file.into()),
        });
        if open != Some(true) {
            return;
        }
        let tree = self.tree;
        let note = match tree.functions.get(&file.id) {
            Some(Functions::Known(list)) if list.is_empty() => "No functions in the report.",
            Some(Functions::Known(list)) => return self.functions(ix, list, depth + 1),
            Some(Functions::Failed(error)) => error,
            Some(Functions::Loading(_)) | None => say("Loading Coverage Details..."),
        };
        self.rows.push(Row {
            kind: Kind::Note,
            key: format!("{}#", file.id),
            label: note.to_owned(),
            depth: depth + 1,
            open: None,
            sums: None,
        });
    }

    fn functions(&mut self, file: usize, list: &[Function], depth: usize) {
        let mut below: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
        for (ix, function) in list.iter().enumerate() {
            below.entry(function.parent).or_default().push(ix);
        }
        for siblings in below.values_mut() {
            siblings.sort_by(|a, b| self.compare(&list[*a], &list[*b]));
        }
        self.nested(file, list, &below, None, depth);
    }

    fn compare(&self, a: &Function, b: &Function) -> std::cmp::Ordering {
        let by_name = || a.name.to_lowercase().cmp(&b.name.to_lowercase());
        match self.order {
            Order::Location => a.start.cmp(&b.start),
            Order::Name => by_name(),
            Order::Coverage => {
                // Without a range, a function is covered as soon as it ran.
                let total = |function: &Function| match function.sums {
                    Some(sums) => sums.total(),
                    None => f64::from(u8::from(function.count > 0)),
                };
                (total(b).total_cmp(&total(a)))
                    .then_with(|| b.count.cmp(&a.count))
                    .then_with(by_name)
            }
        }
    }

    fn nested(
        &mut self,
        file: usize,
        list: &[Function],
        below: &HashMap<Option<usize>, Vec<usize>>,
        parent: Option<usize>,
        depth: usize,
    ) {
        for ix in below.get(&parent).into_iter().flatten().copied() {
            let kind = Kind::Function(file, ix);
            let key = format!("{}#{ix}", self.files[file].file.id);
            let open = (below.contains_key(&Some(ix))).then(|| self.open(&kind, &key));
            self.rows.push(Row {
                kind,
                key,
                label: list[ix].name.clone(),
                depth,
                open,
                sums: list[ix].sums,
            });
            if open == Some(true) {
                self.nested(file, list, below, Some(ix), depth + 1);
            }
        }
    }
}
