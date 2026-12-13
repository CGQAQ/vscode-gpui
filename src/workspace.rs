//! The explorer reads only expanded folders. Quick Open and Search walk the
//! full workspace in background tasks with their own ignore rules.

mod excludes;
pub use excludes::Excludes;
pub mod operations;
mod project;
pub mod resource;
pub use project::{FolderChange, Project};
pub mod search;
pub mod transfer;

use ignore::WalkBuilder;
use std::{
    collections::HashSet,
    ffi::OsStr,
    fs,
    path::{Component, Path, PathBuf, absolute},
};

// Use the same file names in the workbench and Code - OSS. On Windows a
// verbatim drive prefix looks like a UNC authority to URI.file(), and the
// host keys open documents by URI.fsPath with a lowercase drive letter.
pub fn canonicalize(path: impl AsRef<Path>) -> std::io::Result<PathBuf> {
    fs::canonicalize(path).map(normalize)
}

// Save As and native dialogs can also return paths that do not exist yet.
pub fn normalize(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    if let Some(name) = dunce::simplified(&path).to_str()
        && name.as_bytes().get(1) == Some(&b':')
    {
        let mut name = name.to_owned();
        name[..1].make_ascii_lowercase();
        return name.into();
    }
    path
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

pub struct Workspace {
    pub root: PathBuf,
    pub project: Project,
    pub excludes: Excludes,
    expanded: HashSet<PathBuf>,
    rows: Vec<Entry>,
}

fn excluded(name: &OsStr) -> bool {
    matches!(name.to_str(), Some(".git" | ".svn" | ".hg" | ".DS_Store"))
}

impl Workspace {
    #[cfg(test)]
    pub fn new(root: PathBuf) -> Self {
        Self::from_project(Project::single(absolute(&root).unwrap_or(root)))
    }

    pub fn from_project(project: Project) -> Self {
        let mut workspace = Self {
            root: project.folders[0].path.clone(),
            expanded: if project.multi() {
                project.folders.iter().map(|f| f.path.clone()).collect()
            } else {
                HashSet::new()
            },
            project,
            excludes: Default::default(),
            rows: Vec::new(),
        };
        workspace.refresh();
        workspace
    }

    pub fn replace_project(&mut self, project: Project) {
        let was_multi = self.project.multi();
        self.expanded.retain(|path| project.folder(path).is_some());
        if project.multi() {
            for folder in &project.folders {
                if !was_multi || !self.project.is_root(&folder.path) {
                    self.expanded.insert(folder.path.clone());
                }
            }
        }
        self.root = project.folders[0].path.clone();
        self.project = project;
        self.refresh();
    }

    pub fn rows(&self) -> &[Entry] {
        &self.rows
    }

    pub fn refresh(&mut self) {
        self.rows.clear();
        let multi = self.project.multi();
        for folder in &self.project.folders {
            let root = &folder.path;
            if multi {
                let expanded = self.expanded.contains(root);
                self.rows.push(Entry {
                    path: root.clone(),
                    depth: 0,
                    is_dir: true,
                    expanded,
                });
                if !expanded {
                    continue;
                }
            }
            read_children(
                &self.project,
                &self.excludes,
                root,
                root,
                usize::from(multi),
                &self.expanded,
                &mut self.rows,
            );
        }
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

    pub fn collapse_all(&mut self) {
        self.expanded.clear();
        self.refresh();
    }

    /// Preserve expanded descendants across a rename, or forget a trashed subtree.
    pub fn remap(&mut self, old: &Path, new: Option<&Path>) {
        self.remap_expansion(old, new);
        self.refresh();
    }

    // A batch remaps all expanded subtrees before rereading the tree once.
    pub fn remap_expansion(&mut self, old: &Path, new: Option<&Path>) {
        self.expanded = self
            .expanded
            .drain()
            .filter_map(|path| match path.strip_prefix(old) {
                Ok(suffix) if suffix.as_os_str().is_empty() => new.map(Path::to_owned),
                Ok(suffix) => new.map(|to| to.join(suffix)),
                Err(_) => Some(path),
            })
            .collect();
    }

    pub fn toggle(&mut self, path: &Path) {
        let Some(index) = self.rows.iter().position(|e| e.path == path && e.is_dir) else {
            return;
        };
        let row = &mut self.rows[index];
        row.expanded = !row.expanded;
        let depth = row.depth;
        if row.expanded {
            self.expanded.insert(path.to_owned());
            let mut children = Vec::new();
            let root = &self.project.folder(path).unwrap().path;
            read_children(
                &self.project,
                &self.excludes,
                root,
                path,
                depth + 1,
                &self.expanded,
                &mut children,
            );
            self.rows.splice(index + 1..index + 1, children);
        } else {
            // Keep nested expansion state when collapsing a parent.
            self.expanded.remove(path);
            let start = index + 1;
            let count = self.rows[start..]
                .iter()
                .take_while(|e| e.depth > depth)
                .count();
            self.rows.drain(start..start + count);
        }
    }

    pub fn reveal(&mut self, path: &Path) {
        let Some(folder) = self.project.folder(path) else {
            return;
        };
        let relative = path.strip_prefix(&folder.path).unwrap();
        if relative.as_os_str().is_empty()
            || relative.components().any(|c| c == Component::ParentDir)
            || self.rows.iter().any(|row| row.path == path)
        {
            return;
        }
        for parent in path.ancestors().skip(1).take_while(|p| {
            p.starts_with(&folder.path) && (self.project.multi() || *p != folder.path)
        }) {
            self.expanded.insert(parent.to_owned());
        }
        self.refresh();
    }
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
    !relative.iter().any(excluded)
        && !path
            .ancestors()
            .skip(1)
            .take_while(|p| p.starts_with(root))
            .any(|p| p.canonicalize().is_ok_and(|ancestor| ancestor == target))
}

fn read_children(
    project: &Project,
    excludes: &Excludes,
    root: &Path,
    path: &Path,
    depth: usize,
    expanded: &HashSet<PathBuf>,
    rows: &mut Vec<Entry>,
) {
    let Ok(dir) = fs::read_dir(path) else { return };
    let mut children = Vec::new();
    let visible = excludes.folder(root).explorer(root, path);
    for entry in dir.flatten() {
        let path = entry.path();
        if project.is_root(&path) {
            continue;
        }
        let is_dir = entry
            .file_type()
            .is_ok_and(|t| t.is_dir() || t.is_symlink() && expandable_link(root, &path));
        if !visible(&path, is_dir) {
            continue;
        }
        children.push(Entry {
            expanded: is_dir && expanded.contains(&path),
            path,
            depth,
            is_dir,
        });
    }
    children.sort_by_cached_key(|entry| {
        let name = entry.path.file_name().unwrap_or_default();
        (
            !entry.is_dir,
            name.to_string_lossy().to_lowercase(),
            name.to_owned(),
        )
    });
    for entry in children {
        let child = entry.expanded.then(|| entry.path.clone());
        rows.push(entry);
        if let Some(child) = child {
            read_children(project, excludes, root, &child, depth + 1, expanded, rows);
        }
    }
}

fn search_files(
    project: &Project,
    excludes: &Excludes,
    root: &Path,
    limit: Option<u64>,
    bypass: bool,
    cancelled: impl Fn() -> bool,
) -> impl Iterator<Item = PathBuf> {
    let nested: HashSet<_> = project
        .folders
        .iter()
        .filter(|f| f.path != root && f.path.starts_with(root))
        .map(|f| f.path.clone())
        .collect();
    let folder = excludes.folder(root);
    // The ignore walker prunes ignored directories before its filter runs.
    // For exception keys, visit only paths leading to an exception in a
    // second, unfiltered walk. The first walk omits these files to avoid
    // duplicate results, even for a broad exception like !**/README.md.
    let walk = |exceptions: bool| {
        let root = absolute(root).unwrap_or_else(|_| root.to_owned());
        let nested = nested.clone();
        let folder = folder.clone();
        let mut walker = WalkBuilder::new(&root);
        folder.configure_walk(&mut walker, exceptions || bypass);
        walker
            .max_filesize(limit)
            .sort_by_file_name(OsStr::cmp)
            .filter_entry(move |entry| {
                if entry.depth() == 0 {
                    return true;
                }
                let path = entry.path();
                if nested.contains(path) {
                    return false;
                }
                if bypass {
                    // Do not let a broad Search toggle descend into repository internals.
                    return !excludes::VCS
                        .iter()
                        .any(|name| entry.file_name().eq_ignore_ascii_case(name));
                }
                let Ok(rel) = path.strip_prefix(&root) else {
                    return false;
                };
                let dir = entry.file_type().is_some_and(|ty| ty.is_dir());
                let rules = &folder.search;
                if exceptions {
                    rules.excepted(rel) || (dir && rules.can_descend(rel))
                } else {
                    !rules.excluded(&root, path) && (dir || !rules.excepted(rel))
                }
            })
            .build()
            .flatten()
    };
    let exceptions = (!bypass && folder.search.has_exceptions()).then(|| walk(true));
    walk(false)
        .chain(exceptions.into_iter().flatten())
        .take_while(move |_| !cancelled())
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
        .map(|entry| entry.into_path())
}

pub fn list_files(project: &Project, excludes: &Excludes) -> Vec<PathBuf> {
    project
        .folders
        .iter()
        .flat_map(|f| search_files(project, excludes, &f.path, None, false, || false))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use search::{MAX_MATCHES, Match, Query};

    fn search(root: &Path, term: &str) -> Vec<Match> {
        let query = Query {
            term: term.into(),
            ..Default::default()
        };
        search::find(root, &query, &Default::default(), || false)
            .unwrap()
            .hits
    }

    fn write(root: &Path, name: &str, text: &str) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn explorer_preserves_open_branches_and_reveals_new_files() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        write(root, "src/lib/mod.rs", "");
        write(root, "README.md", "");
        write(root, "Cargo.toml", "");
        write(root, ".git/index", "");
        let mut ws = Workspace::new(root.to_owned());
        let names = |ws: &Workspace| {
            ws.rows()
                .iter()
                .map(|e| {
                    (
                        e.path.file_name().unwrap().to_string_lossy().into_owned(),
                        e.depth,
                    )
                })
                .collect::<Vec<_>>()
        };
        let initial = names(&ws);
        assert_eq!(
            initial,
            [
                ("src".into(), 0),
                ("Cargo.toml".into(), 0),
                ("README.md".into(), 0)
            ]
        );
        ws.reveal(&root.join("src/lib/mod.rs"));
        assert_eq!(names(&ws)[2], ("mod.rs".into(), 2));
        let src = root.join("src");
        ws.toggle(&src);
        assert_eq!(names(&ws), initial);
        ws.toggle(&src);
        assert_eq!(names(&ws)[2], ("mod.rs".into(), 2));
        write(root, "src/lib/new.rs", "");
        ws.refresh();
        assert_eq!(names(&ws)[3], ("new.rs".into(), 2));
    }

    #[test]
    fn expansion_survives_rename_and_drops_only_the_removed_subtree() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path().join("project");
        write(&root, "src/nested/file", "");
        write(&root, "src-copy/other", "");
        let mut ws = Workspace::new(root.clone());
        let src = root.join("src");
        let other = root.join("src-copy");
        ws.expand(&src.join("nested"));
        ws.expand(&src.join("nested"));
        ws.expand(&other);
        assert!(ws.rows().iter().any(|r| r.path == src.join("nested/file")));
        ws.toggle(&src);
        let moved = root.join("source");
        fs::rename(&src, &moved).unwrap();
        ws.remap(&src, Some(&moved));
        ws.expand(&moved);
        assert!(
            ws.rows()
                .iter()
                .any(|r| r.path == moved.join("nested/file"))
        );
        assert!(!ws.expanded.iter().any(|p| p.starts_with(&src)));
        // Simulate a move out of the workspace without touching the system Trash.
        fs::rename(&moved, project.path().join("removed")).unwrap();
        ws.remap(&moved, None);
        assert_eq!(ws.expanded, HashSet::from([other.clone()]));
        assert!(ws.rows().iter().any(|r| r.path == other.join("other")));
        ws.collapse_all();
        assert!(ws.expanded.is_empty());
        assert_eq!(ws.rows().len(), 1);
        assert!(!ws.rows()[0].expanded);
    }

    #[cfg(unix)]
    #[test]
    fn explorer_does_not_descend_through_cycles_or_outside_links() {
        use std::os::unix::fs::symlink;
        let project = tempfile::tempdir().unwrap();
        let root = project.path().join("root");
        write(&root, "a/file", "");
        write(&root, "b/file", "");
        symlink(&root, root.join("self")).unwrap();
        symlink(project.path(), root.join("outside")).unwrap();
        symlink(root.join("b"), root.join("a/b")).unwrap();
        symlink(root.join("a"), root.join("b/a")).unwrap();
        let mut ws = Workspace::new(root.clone());
        ws.expand(&root.join("a/b"));
        assert!(ws.rows().iter().any(|r| r.path == root.join("a/b/file")));
        for name in ["self", "outside", "a/b/a"] {
            let path = root.join(name);
            ws.expand(&path);
            assert!(!ws.expanded.contains(&path));
            assert!(!ws.rows().iter().any(|r| r.path.parent() == Some(&path)));
        }
    }

    #[test]
    fn quick_open_and_search_respect_ignore_rules_and_dotfiles() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        write(root, ".gitignore", "ignored/\n");
        for name in ["ignored", ".git", "target", "node_modules", ".config"] {
            write(root, &format!("{name}/file"), "hello");
        }
        let files = list_files(&Project::single(root.to_owned()), &Default::default());
        assert_eq!(files, [root.join(".config/file"), root.join(".gitignore")]);
        let hits = search(root, "hello");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, canonicalize(&files[0]).unwrap());
    }

    #[test]
    fn search_uses_original_utf16_positions_and_limits_results() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        write(root, "bin", "a.b\0");
        write(root, "sample", "\u{feff}axb\r\n😀é A.B\r\n");
        assert_eq!(search(root, "axb")[0].start.character, 0);
        let hits = search(root, "a.b");
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].start.line, hits[0].start.character), (1, 4));
        assert_eq!(hits[0].text, "😀é A.B");
        write(root, "large", &"x\n".repeat(MAX_MATCHES + 1));
        assert_eq!(search(root, "x").len(), MAX_MATCHES);
        assert!(search(root, "").is_empty());
    }
}
