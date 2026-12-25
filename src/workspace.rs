//! The explorer reads only expanded folders. Quick Open and Search walk the
//! full workspace in background tasks with their own ignore rules.

pub mod beside;
pub mod carry;
#[cfg(test)]
mod conform;
mod excludes;
pub mod kept;
mod labels;
pub mod names;
pub use excludes::{Excludes, PathGlobs};
pub use labels::{full_label, shorten};
pub mod operations;
mod project;
pub mod resource;
pub use project::{Folder, FolderChange, Project, escape_glob, folder_entry, is_workspace};
pub mod search;
pub mod transfer;
pub mod tree;
pub use tree::Workspace;

use ignore::WalkBuilder;
use std::{
    collections::HashSet,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf, absolute},
};

// Use the same file names in the workbench and Code - OSS. On Windows a
// verbatim drive prefix looks like a UNC authority to URI.file(), and the
// host keys open documents by URI.fsPath with a lowercase drive letter.
pub fn canonicalize(path: impl AsRef<Path>) -> std::io::Result<PathBuf> {
    let path = path.as_ref();
    if crate::remote::is(path) {
        return Ok(path.to_owned());
    }
    let real = fs::canonicalize(path).map(normalize)?;
    crate::unc::follow(path, &real);
    Ok(real)
}

// Save As and native dialogs can also return paths that do not exist yet.
pub fn normalize(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    if let Some(name) = crate::long_path::simplified(&path).to_str()
        && name.as_bytes().get(1) == Some(&b':')
    {
        let mut name = name.to_owned();
        name[..1].make_ascii_lowercase();
        return name.into();
    }
    path
}

fn excluded(name: &OsStr) -> bool {
    matches!(name.to_str(), Some(".git" | ".svn" | ".hg" | ".DS_Store"))
}

#[derive(Clone, Copy, PartialEq)]
enum Visit {
    /// Search leaves out what ignore files name, as its settings say.
    Search,
    /// The names of files and folders, with the ignore rules of Explorer.
    Names,
    Everything,
}

/// Every file and folder below the root, in no other folder of the workspace.
fn walk(
    project: &Project,
    excludes: &Excludes,
    root: &Path,
    visit: Visit,
    cancelled: impl Fn() -> bool,
) -> impl Iterator<Item = ignore::DirEntry> {
    let bypass = visit == Visit::Everything;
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
        let visit = if exceptions { Visit::Everything } else { visit };
        folder.configure_walk(&mut walker, visit);
        walker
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
}

fn search_files(
    project: &Project,
    excludes: &Excludes,
    root: &Path,
    bypass: bool,
    cancelled: impl Fn() -> bool,
) -> impl Iterator<Item = PathBuf> {
    let visit = if bypass {
        Visit::Everything
    } else {
        Visit::Search
    };
    walk(project, excludes, root, visit, cancelled)
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
        .map(|entry| entry.into_path())
}

pub fn list_files(project: &Project, excludes: &Excludes) -> Vec<PathBuf> {
    some_files(project, excludes, usize::MAX)
}

/// The same, but no more than `most`.
pub fn some_files(project: &Project, excludes: &Excludes, most: usize) -> Vec<PathBuf> {
    project
        .folders
        .iter()
        .flat_map(|f| search_files(project, excludes, &f.path, false, || false))
        .take(most)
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
    fn quick_open_and_search_respect_ignore_rules_and_dotfiles() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        write(root, ".gitignore", "ignored/\n");
        for name in ["ignored", ".git", "target", "node_modules", ".config"] {
            write(root, &format!("{name}/file"), "hello");
        }
        let files = list_files(&Project::single(root.to_owned()), &Default::default());
        assert_eq!(files, [root.join(".config/file"), root.join(".gitignore")]);
        let some = some_files(&Project::single(root.to_owned()), &Default::default(), 1);
        assert_eq!(some, files[..1]);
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
