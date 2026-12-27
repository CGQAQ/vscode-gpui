//! Explorer rows. Read only the open folders, then nest, sort and join their
//! entries for display. Paths stay stable while rows move around.
pub mod nesting;
mod order;
pub use nesting::Nesting;
pub use order::{
    Letters, NameKey, Order, PathKey, file_key, loose_key, name_key, path_key, plain_key, type_key,
};

use super::{Excludes, Project, names::Shown};
use crate::{
    disk::{self, modified},
    remote::provided::Schemes,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, HashSet},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
    /// Folders in front of this one that hold nothing else.
    pub above: Vec<PathBuf>,
    /// Files shown under this file.
    pub nested: Vec<PathBuf>,
}

impl Entry {
    pub fn branch(&self) -> bool {
        self.is_dir || !self.nested.is_empty()
    }

    pub fn holds(&self, path: &Path) -> bool {
        self.parts().any(|part| part == path)
    }

    /// Every folder in a joined row, outermost first. Usually only one.
    pub fn parts(&self) -> impl DoubleEndedIterator<Item = &PathBuf> {
        self.above.iter().chain([&self.path])
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub order: Order,
    pub letters: Letters,
    pub reverse: bool,
    pub compact: bool,
    pub open_nests: bool,
    /// Only folders of the workspace that nest files have an entry.
    pub nesting: HashMap<PathBuf, Nesting>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            order: Order::Default,
            letters: Letters::Default,
            reverse: false,
            compact: true,
            open_nests: true,
            nesting: HashMap::new(),
        }
    }
}

struct Listed {
    path: PathBuf,
    is_dir: bool,
    modified: Option<SystemTime>,
    nested: Vec<PathBuf>,
}

/// What to look at to notice changes by other programs.
#[derive(Clone, Default)]
pub struct Stamps(HashMap<PathBuf, Option<SystemTime>>);

impl Stamps {
    pub fn changed(&self) -> bool {
        self.0.iter().any(|(path, seen)| modified(path) != *seen)
    }

    pub fn retain(&mut self, watched: impl Fn(&Path) -> bool) {
        self.0.retain(|path, _| watched(path));
    }
}

/// Which folders and nests are open, as kept between sessions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    open: BTreeSet<PathBuf>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    turned: BTreeSet<PathBuf>,
}

const REMEMBERED: usize = 2048;

/// Checking every file is only worth it while their times decide the order.
const TIMED_FILES: usize = 2048;

pub struct Workspace {
    pub root: PathBuf,
    pub project: Project,
    /// Files with these schemes are files of this window.
    pub schemes: Schemes,
    pub excludes: Excludes,
    options: Options,
    expanded: HashSet<PathBuf>,
    /// Folders that were open before. They open again together with the one
    /// that they are in.
    seen: HashSet<PathBuf>,
    /// Files whose nest is not in the state that the settings ask for.
    turned: HashSet<PathBuf>,
    /// A folder that keeps a row of its own while its name is being edited.
    apart: Option<PathBuf>,
    rows: Vec<Entry>,
    /// Counts the changes of `rows`.
    version: u64,
    stamps: RefCell<Stamps>,
    filter: Option<Filter>,
}

/// The matches of a search, instead of everything there is.
#[derive(Clone)]
struct Filter {
    shown: Shown,
    /// Folders start open here, whatever they are otherwise.
    closed: HashSet<PathBuf>,
}

impl Workspace {
    #[cfg(test)]
    pub fn new(root: PathBuf) -> Self {
        Self::from_project(Project::single(std::path::absolute(&root).unwrap_or(root)))
    }

    pub fn from_project(mut project: Project) -> Self {
        let schemes = Schemes::default();
        schemes.adopt(&mut project);
        let mut workspace = Self {
            root: project.root(),
            expanded: if project.multi() {
                project.folders.iter().map(|f| f.path.clone()).collect()
            } else {
                HashSet::new()
            },
            project,
            schemes,
            excludes: Default::default(),
            options: Default::default(),
            seen: HashSet::new(),
            turned: HashSet::new(),
            apart: None,
            rows: Vec::new(),
            version: 0,
            stamps: Default::default(),
            filter: None,
        };
        workspace.refresh();
        workspace
    }

    /// The same tree without rows. Another thread can `refresh` it.
    pub fn unread(&self) -> Self {
        Self {
            root: self.root.clone(),
            project: self.project.clone(),
            schemes: self.schemes.clone(),
            excludes: self.excludes.clone(),
            options: self.options.clone(),
            expanded: self.expanded.clone(),
            seen: self.seen.clone(),
            turned: self.turned.clone(),
            apart: self.apart.clone(),
            rows: Vec::new(),
            version: self.version,
            stamps: Default::default(),
            filter: self.filter.clone(),
        }
    }

    /// Show what an `unread` tree has found. False if the rows have changed
    /// since then.
    pub fn swap_rows(&mut self, read: &mut Self) -> bool {
        let fits = read.version == self.version + 1;
        if fits {
            self.version = read.version;
            std::mem::swap(&mut self.rows, &mut read.rows);
            self.stamps.swap(&read.stamps);
        }
        fits
    }

    pub fn replace_project(&mut self, mut project: Project) {
        self.schemes.adopt(&mut project);
        let was_multi = self.project.multi();
        self.expanded.retain(|path| project.folder(path).is_some());
        self.turned.retain(|path| project.folder(path).is_some());
        if project.multi() {
            for folder in &project.folders {
                if !was_multi || !self.project.is_root(&folder.path) {
                    self.expanded.insert(folder.path.clone());
                }
            }
        }
        self.root = project.root();
        self.project = project;
        self.refresh();
    }

    pub fn memory(&self) -> Memory {
        let kept = |paths: &HashSet<PathBuf>| paths.iter().take(REMEMBERED).cloned().collect();
        Memory {
            open: kept(&self.expanded),
            turned: kept(&self.turned),
        }
    }

    /// `open_only` opens the folder of a workspace that has no other.
    pub fn recall(&mut self, memory: Memory, open_only: bool) {
        let known = |path: &PathBuf| self.project.folder(path).is_some();
        self.expanded = memory.open.into_iter().filter(known).collect();
        self.turned = memory.turned.into_iter().filter(known).collect();
        if let [only] = &self.project.folders[..]
            && open_only
            && self.project.multi()
        {
            self.expanded.insert(only.path.clone());
        }
        self.refresh();
    }

    /// Show only these files, or everything again as it was before.
    pub fn filter(&mut self, shown: Option<Shown>) {
        if shown.is_none() && self.filter.is_none() {
            return;
        }
        let closed = self.filter.take().map(|filter| filter.closed);
        self.filter = shown.map(|shown| Filter {
            shown,
            closed: closed.unwrap_or_default(),
        });
        self.refresh();
    }

    pub fn filtered(&self) -> bool {
        self.filter.is_some()
    }

    fn is_open(&self, folder: &Path) -> bool {
        match &self.filter {
            Some(filter) => filter.shown.contains_key(folder) && !filter.closed.contains(folder),
            None => self.expanded.contains(folder),
        }
    }

    /// Returns whether the rows need to be read again.
    pub fn configure(&mut self, options: Options) -> bool {
        if self.options == options {
            return false;
        }
        if self.options.open_nests != options.open_nests {
            self.turned.clear();
        }
        self.options = options;
        true
    }

    pub fn rows(&self) -> &[Entry] {
        &self.rows
    }

    /// The row that shows this path, also as a part of a joined row.
    pub fn position(&self, path: &Path) -> Option<usize> {
        let end = path.file_name().unwrap_or_default().as_encoded_bytes();
        // Paths are slow to compare, and most rows have another name.
        let fits = |part: &PathBuf| {
            let bytes = part.as_os_str().as_encoded_bytes();
            bytes.ends_with(end) || bytes.last().is_some_and(|c| b"/\\.".contains(c))
        };
        let holds = |row: &Entry| row.parts().any(|part| fits(part) && part == path);
        self.rows.iter().position(holds)
    }

    pub fn parent(&self, index: usize) -> Option<usize> {
        let depth = self.rows.get(index)?.depth;
        self.rows[..index].iter().rposition(|row| row.depth < depth)
    }

    pub fn stamps(&self) -> Stamps {
        self.stamps.borrow().clone()
    }

    pub fn refresh(&mut self) {
        self.version += 1;
        self.stamps.borrow_mut().0.clear();
        let mut rows = Vec::new();
        let multi = self.project.multi();
        for folder in &self.project.folders {
            let root = &folder.path;
            if multi {
                self.push_root(root, &mut rows);
            } else {
                for item in self.list(root, root) {
                    self.push(root, item, 0, &mut rows);
                }
            }
        }
        self.rows = rows;
    }

    fn push_root(&self, root: &Path, rows: &mut Vec<Entry>) {
        let expanded = self.is_open(root);
        rows.push(Entry {
            path: root.to_owned(),
            depth: 0,
            is_dir: true,
            expanded,
            above: vec![],
            nested: vec![],
        });
        if expanded {
            for item in self.list(root, root) {
                self.push(root, item, 1, rows);
            }
        }
    }

    /// Whether to show this folder and the only one inside it in one row.
    fn joins(&self, folder: &Path, inner: &[Listed]) -> bool {
        let apart = self.apart.as_deref();
        self.options.compact
            && matches!(inner, [only] if only.is_dir && apart != Some(only.path.as_path()))
            && apart != Some(folder)
    }

    fn push(&self, root: &Path, item: Listed, depth: usize, rows: &mut Vec<Entry>) {
        let Listed {
            mut path,
            is_dir,
            nested,
            ..
        } = item;
        let mut above = vec![];
        let mut children = None;
        while is_dir && self.is_open(&path) {
            let mut inner = self.list(root, &path);
            if !self.joins(&path, &inner) {
                children = Some(inner);
                break;
            }
            above.push(std::mem::replace(&mut path, inner.remove(0).path));
        }
        let open_nest =
            !nested.is_empty() && self.options.open_nests != self.turned.contains(&path);
        rows.push(Entry {
            path,
            depth,
            is_dir,
            expanded: children.is_some() || open_nest,
            above,
            nested,
        });
        if open_nest {
            let nested = rows.last().map(nest_rows).unwrap_or_default();
            rows.extend(nested);
        }
        for child in children.into_iter().flatten() {
            self.push(root, child, depth + 1, rows);
        }
    }

    fn list(&self, root: &Path, folder: &Path) -> Vec<Listed> {
        // Take the time before reading. A later change then shows up as one.
        let mut stamps = self.stamps.borrow_mut();
        stamps.0.insert(folder.to_owned(), modified(folder));
        if let Some(filter) = &self.filter {
            let shown = filter.shown.get(folder).into_iter().flatten();
            let mut items: Vec<_> = shown
                .filter(|(path, _)| {
                    // Nobody here can look whether that one still exists.
                    crate::remote::is(path) || path.symlink_metadata().is_ok()
                })
                .map(|(path, is_dir)| Listed {
                    path: path.clone(),
                    is_dir: *is_dir,
                    modified: modified(path),
                    nested: vec![],
                })
                .collect();
            self.sort(&mut items);
            return items;
        }
        let Ok(found) = disk::items(folder) else {
            return vec![];
        };
        let timed = self.options.order == Order::Modified;
        let visible = self.excludes.folder(root).explorer(root, folder);
        let mut items = Vec::new();
        for entry in found {
            let path = entry.path;
            if self.project.is_root(&path) {
                continue;
            }
            let is_dir = entry.folder || entry.link && expandable_link(root, &path);
            if !visible(&path, is_dir) {
                continue;
            }
            let modified = timed.then(|| modified(&path)).flatten();
            if timed && stamps.0.len() < TIMED_FILES {
                stamps.0.insert(path.clone(), modified);
            }
            items.push(Listed {
                path,
                is_dir,
                modified,
                nested: vec![],
            });
        }
        if let Some(nesting) = self.options.nesting.get(root) {
            items = nest(nesting, folder, items, |files| self.sort(files));
        }
        self.sort(&mut items);
        items
    }

    fn sort(&self, items: &mut [Listed]) {
        let options = &self.options;
        order::sort(items, options.order, options.letters, options.reverse);
    }

    pub fn expand(&mut self, folder: &Path) {
        self.reveal(folder);
        if self
            .rows
            .iter()
            .any(|r| r.path == folder && r.is_dir && !r.expanded)
        {
            self.toggle(folder);
        }
    }

    /// Close folders inside the workspace folders first, then those too.
    pub fn collapse_all(&mut self) {
        let roots = |path: &PathBuf| self.project.is_root(path);
        if let Some(filter) = &mut self.filter {
            let folders = || filter.shown.keys().filter(|path| !roots(path));
            let all = folders().all(|path| filter.closed.contains(path));
            filter.closed = if all {
                filter.shown.keys().cloned().collect()
            } else {
                folders().cloned().collect()
            };
        } else if self.expanded.iter().all(roots) {
            self.expanded.clear();
        } else {
            self.expanded.retain(roots);
        }
        self.refresh();
    }

    /// Give the folder a row of its own while its name or contents are typed.
    pub fn keep_apart(&mut self, folder: Option<PathBuf>) {
        if self.apart != folder {
            self.apart = folder;
            self.refresh();
        }
    }

    /// Preserve expanded descendants across a rename, or forget a trashed subtree.
    pub fn remap(&mut self, old: &Path, new: Option<&Path>) {
        self.remap_expansion(old, new);
        self.refresh();
    }

    // A batch remaps all expanded subtrees before rereading the tree once.
    pub fn remap_expansion(&mut self, old: &Path, new: Option<&Path>) {
        for paths in [&mut self.expanded, &mut self.seen, &mut self.turned] {
            *paths = paths
                .drain()
                .filter_map(|path| match path.strip_prefix(old) {
                    Ok(suffix) if suffix.as_os_str().is_empty() => new.map(Path::to_owned),
                    Ok(suffix) => new.map(|to| to.join(suffix)),
                    Err(_) => Some(path),
                })
                .collect();
        }
    }

    /// Open or close a folder with the folders in it. Those that were never
    /// open stay closed.
    pub fn toggle_all(&mut self, path: &Path) {
        let row = self.position(path).map(|ix| &self.rows[ix]);
        let Some(row) = row.filter(|row| row.is_dir) else {
            return self.toggle(path);
        };
        let (folder, open) = (row.path.clone(), row.expanded);
        let is_inside = |path: &PathBuf| path.starts_with(&folder);
        if let Some(filter) = &mut self.filter {
            let shown = filter.shown.keys().filter(|path| is_inside(path));
            match open {
                true => filter.closed.extend(shown.cloned()),
                false => filter.closed.retain(|path| !is_inside(path)),
            }
        } else if open {
            self.seen.extend(self.expanded.extract_if(is_inside));
        } else {
            self.expanded.extend(self.seen.extract_if(is_inside));
            self.expanded.insert(folder);
        }
        self.refresh();
    }

    pub fn toggle(&mut self, path: &Path) {
        let Some(index) = self.position(path).filter(|ix| self.rows[*ix].branch()) else {
            return;
        };
        if let Some(filter) = &mut self.filter {
            let row = &self.rows[index];
            let mut folder = row.path.clone();
            if row.expanded {
                filter.closed.insert(folder);
                return self.refresh();
            }
            // Open a chain of single folders in one go.
            loop {
                filter.closed.remove(&folder);
                folder = match filter.shown.get(&folder).map(Vec::as_slice) {
                    Some([(only, true)]) if self.options.compact => only.clone(),
                    _ => return self.refresh(),
                };
            }
        }
        let mut row = self.rows[index].clone();
        let end = self.rows[index + 1..]
            .iter()
            .position(|e| e.depth <= row.depth)
            .map_or(self.rows.len(), |count| index + 1 + count);
        if !row.is_dir && !self.turned.remove(&row.path) {
            self.turned.insert(row.path.clone());
        }
        let mut rows = Vec::new();
        if row.expanded {
            // Keep nested expansion state when collapsing a parent.
            if self.expanded.remove(&row.path) {
                self.seen.insert(row.path.clone());
            }
            row.expanded = false;
            rows.push(row);
        } else if !row.is_dir {
            row.expanded = true;
            rows.push(row);
            rows.extend(nest_rows(&rows[0]));
        } else if self.project.multi() && self.project.is_root(&row.path) {
            self.expanded.insert(row.path.clone());
            self.push_root(&row.path, &mut rows);
        } else {
            let root = self.project.folder(&row.path).unwrap().path.clone();
            // Open a chain of single folders in one go.
            let mut inner = row.path.clone();
            loop {
                let mut items = self.list(&root, &inner);
                let join = self.joins(&inner, &items);
                self.expanded.insert(inner);
                if !join {
                    break;
                }
                inner = items.remove(0).path;
            }
            let item = Listed {
                path: row.parts().next().unwrap().clone(),
                is_dir: true,
                modified: None,
                nested: vec![],
            };
            self.push(&root, item, row.depth, &mut rows);
        }
        self.version += 1;
        self.rows.splice(index..end, rows);
    }

    pub fn reveal(&mut self, path: &Path) {
        let Some(root) = self.project.folder(path).map(|f| f.path.clone()) else {
            return;
        };
        let relative = path.strip_prefix(&root).unwrap();
        if relative.as_os_str().is_empty()
            || relative.components().any(|c| c == Component::ParentDir)
            || self.position(path).is_some()
            || self.open_nest(path)
        {
            return;
        }
        for parent in path
            .ancestors()
            .skip(1)
            .take_while(|p| p.starts_with(&root) && (self.project.multi() || *p != root))
        {
            self.expanded.insert(parent.to_owned());
        }
        self.refresh();
        if self.position(path).is_none() {
            self.open_nest(path);
        }
    }

    fn open_nest(&mut self, path: &Path) -> bool {
        let Some(parent) = self
            .rows
            .iter()
            .find(|row| !row.expanded && row.nested.iter().any(|file| file == path))
            .map(|row| row.path.clone())
        else {
            return false;
        };
        self.toggle(&parent);
        true
    }
}

fn nest_rows(parent: &Entry) -> Vec<Entry> {
    parent
        .nested
        .iter()
        .map(|path| Entry {
            path: path.clone(),
            depth: parent.depth + 1,
            is_dir: false,
            expanded: false,
            above: vec![],
            nested: vec![],
        })
        .collect()
}

fn nest(
    nesting: &Nesting,
    folder: &Path,
    items: Vec<Listed>,
    sort: impl Fn(&mut [Listed]),
) -> Vec<Listed> {
    let text = |path: &Path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let (mut result, mut files): (Vec<_>, Vec<_>) = items.into_iter().partition(|item| item.is_dir);
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let names: Vec<_> = files.iter().map(|file| text(&file.path)).collect();
    let nests = nesting.arrange(&names, &text(folder));
    let mut files: Vec<_> = files.into_iter().map(Some).collect();
    for (index, nest) in nests.into_iter().enumerate() {
        let Some(nest) = nest else { continue };
        let mut nested: Vec<_> = nest.into_iter().filter_map(|n| files[n].take()).collect();
        sort(&mut nested);
        if let Some(mut file) = files[index].take() {
            file.nested = nested.into_iter().map(|file| file.path).collect();
            result.push(file);
        }
    }
    result
}

fn expandable_link(root: &Path, path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    let (Ok(base), Ok(target)) = (root.canonicalize(), path.canonicalize()) else {
        return false;
    };
    let Ok(relative) = target.strip_prefix(base) else {
        return false;
    };
    !relative.iter().any(super::excluded)
        && !path
            .ancestors()
            .skip(1)
            .take_while(|p| p.starts_with(root))
            .any(|p| p.canonicalize().is_ok_and(|ancestor| ancestor == target))
}

#[cfg(test)]
mod tests;
