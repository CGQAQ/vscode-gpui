//! The explorer reads only expanded folders. Quick Open and Search walk the
//! full workspace in background tasks with their own ignore rules.

pub mod operations;

use ignore::WalkBuilder;
use regex::RegexBuilder;
use std::{
    collections::HashSet,
    ffi::OsStr,
    fs,
    io::Read,
    path::{Component, Path, PathBuf, absolute},
};

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

pub struct Workspace {
    pub root: PathBuf,
    expanded: HashSet<PathBuf>,
    rows: Vec<Entry>,
}

fn excluded(name: &OsStr) -> bool {
    matches!(name.to_str(), Some(".git" | ".svn" | ".hg" | ".DS_Store"))
}

impl Workspace {
    pub fn new(root: PathBuf) -> Self {
        let mut workspace = Self {
            root: absolute(&root).unwrap_or(root),
            expanded: HashSet::new(),
            rows: Vec::new(),
        };
        workspace.refresh();
        workspace
    }

    pub fn rows(&self) -> &[Entry] {
        &self.rows
    }

    pub fn refresh(&mut self) {
        self.rows.clear();
        read_children(&self.root, &self.root, 0, &self.expanded, &mut self.rows);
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
        self.expanded = self
            .expanded
            .drain()
            .filter_map(|path| match path.strip_prefix(old) {
                Ok(suffix) if suffix.as_os_str().is_empty() => new.map(Path::to_owned),
                Ok(suffix) => new.map(|to| to.join(suffix)),
                Err(_) => Some(path),
            })
            .collect();
        self.refresh();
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
            read_children(&self.root, path, depth + 1, &self.expanded, &mut children);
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
        let Ok(relative) = path.strip_prefix(&self.root) else {
            return;
        };
        if relative.as_os_str().is_empty()
            || relative.components().any(|c| c == Component::ParentDir)
            || self.rows.iter().any(|row| row.path == path)
        {
            return;
        }
        for parent in path.ancestors().skip(1).take_while(|p| *p != self.root) {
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
    root: &Path,
    path: &Path,
    depth: usize,
    expanded: &HashSet<PathBuf>,
    rows: &mut Vec<Entry>,
) {
    let Ok(dir) = fs::read_dir(path) else { return };
    let mut children = Vec::new();
    for entry in dir.flatten() {
        if excluded(&entry.file_name()) {
            continue;
        }
        let path = entry.path();
        let is_dir = entry
            .file_type()
            .is_ok_and(|t| t.is_dir() || t.is_symlink() && expandable_link(root, &path));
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
            read_children(root, &child, depth + 1, expanded, rows);
        }
    }
}

fn files(root: &Path, limit: Option<u64>) -> impl Iterator<Item = PathBuf> {
    WalkBuilder::new(absolute(root).unwrap_or_else(|_| root.to_owned()))
        .hidden(false)
        .require_git(false)
        .max_filesize(limit)
        .sort_by_file_name(OsStr::cmp)
        .filter_entry(|entry| {
            let generated = entry.file_type().is_some_and(|t| t.is_dir())
                && matches!(
                    entry.file_name().to_str(),
                    Some("node_modules" | "target" | ".venv" | "__pycache__")
                );
            entry.depth() == 0 || !(excluded(entry.file_name()) || generated)
        })
        .build()
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
        .map(|entry| entry.into_path())
}

pub fn list_files(root: &Path) -> Vec<PathBuf> {
    files(root, None).collect()
}

#[derive(Clone, Debug)]
pub struct Match {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub text: String,
}

const MAX_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_MATCHES: usize = 500;

/// Literal, case-insensitive search. The first hit per line is reported using
/// VS Code positions (zero-based lines and UTF-16 code units in the source).
pub fn search(root: &Path, query: &str) -> Vec<Match> {
    let mut hits = Vec::new();
    if query.is_empty() {
        return hits;
    }
    let Ok(pattern) = RegexBuilder::new(&regex::escape(query))
        .case_insensitive(true)
        .build()
    else {
        return hits;
    };
    let mut contents = String::new();
    for path in files(root, Some(MAX_BYTES)) {
        let Ok(file) = fs::File::open(&path) else {
            continue;
        };
        contents.clear();
        if file
            .take(MAX_BYTES + 1)
            .read_to_string(&mut contents)
            .is_err()
            || contents.len() as u64 > MAX_BYTES
            || contents.contains('\0')
        {
            continue;
        }
        let source = contents.strip_prefix('\u{feff}').unwrap_or(&contents);
        for (line, text) in source.lines().enumerate() {
            let Some(found) = pattern.find(text) else {
                continue;
            };
            let prefix = &text[..found.start()];
            // Don't copy entire minified lines into the sidebar.
            let start = prefix.char_indices().rev().nth(60).map_or(0, |(i, _)| i);
            hits.push(Match {
                path: path.clone(),
                line,
                column: prefix.encode_utf16().count(),
                text: text[start..].chars().take(240).collect(),
            });
            if hits.len() == MAX_MATCHES {
                return hits;
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let files = list_files(root);
        assert_eq!(files, [root.join(".config/file"), root.join(".gitignore")]);
        let hits = search(root, "hello");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, files[0]);
    }

    #[test]
    fn search_uses_original_utf16_positions_and_limits_results() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        write(root, "bin", "a.b\0");
        write(root, "sample", "\u{feff}axb\r\n😀é A.B\r\n");
        assert_eq!(search(root, "axb")[0].column, 0);
        let hits = search(root, "a.b");
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].line, hits[0].column), (1, 4));
        assert_eq!(hits[0].text, "😀é A.B");
        write(root, "large", &"x\n".repeat(MAX_MATCHES + 1));
        assert_eq!(search(root, "x").len(), MAX_MATCHES);
        assert!(search(root, "").is_empty());
    }
}
