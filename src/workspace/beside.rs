//! What is in the folder of a file, for the lists of breadcrumbs. Folders
//! open in place, and every file has a row of its own.
use super::{Excludes, Project, tree::file_key};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    pub depth: usize,
    /// `None` for a file.
    pub open: Option<bool>,
}

/// The rows in a folder, or the folders of the workspace without one.
pub fn rows(
    project: &Project,
    excludes: &Excludes,
    folder: Option<&Path>,
    open: &HashSet<PathBuf>,
) -> Vec<Row> {
    let mut rows = vec![];
    let top = match folder {
        Some(folder) => list(project, excludes, folder),
        None => (project.folders.iter())
            .map(|folder| (folder.path.clone(), true))
            .collect(),
    };
    for item in top {
        push(project, excludes, item, 0, open, &mut rows);
    }
    rows
}

fn push(
    project: &Project,
    excludes: &Excludes,
    (path, is_dir): (PathBuf, bool),
    depth: usize,
    open: &HashSet<PathBuf>,
    rows: &mut Vec<Row>,
) {
    let opened = is_dir && open.contains(&path);
    let inside = match opened {
        true => list(project, excludes, &path),
        false => vec![],
    };
    rows.push(Row {
        path,
        depth,
        open: is_dir.then_some(opened),
    });
    for item in inside {
        push(project, excludes, item, depth + 1, open, rows);
    }
}

fn list(project: &Project, excludes: &Excludes, folder: &Path) -> Vec<(PathBuf, bool)> {
    let Ok(dir) = fs::read_dir(folder) else {
        return vec![];
    };
    let root = project.folder(folder).map(|root| root.path.as_path());
    let rules = root.map(|root| excludes.folder(root));
    let visible = rules
        .zip(root)
        .map(|(rules, root)| rules.explorer(root, folder));
    let mut items: Vec<_> = dir
        .flatten()
        .map(|entry| {
            let path = entry.path();
            let is_dir = entry
                .file_type()
                .is_ok_and(|kind| kind.is_dir() || kind.is_symlink() && path.is_dir());
            (path, is_dir)
        })
        .filter(|(path, is_dir)| {
            visible
                .as_ref()
                .is_none_or(|visible| visible(path, *is_dir))
        })
        .collect();
    items.sort_by_cached_key(|(path, is_dir)| {
        let name = path.file_name().unwrap_or_default();
        (!is_dir, file_key(&name.to_string_lossy()))
    });
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_come_first_and_open_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let root = super::super::canonicalize(dir.path()).unwrap();
        for folder in ["b", "a/inner", ".git"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in ["c10.txt", "c9.txt", "a/z.txt"] {
            fs::write(root.join(file), "").unwrap();
        }
        let project = Project::single(root.clone());
        let mut open = HashSet::new();
        let shown = |folder: Option<&Path>, open: &HashSet<PathBuf>| {
            rows(&project, &Excludes::default(), folder, open)
                .iter()
                .map(|row| {
                    let name = row.path.file_name().unwrap().to_string_lossy();
                    format!("{}{name}", " ".repeat(row.depth))
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(Some(&root), &open), ["a", "b", "c9.txt", "c10.txt"]);
        open.insert(root.join("a"));
        assert_eq!(
            shown(Some(&root), &open),
            ["a", " inner", " z.txt", "b", "c9.txt", "c10.txt"]
        );
        assert_eq!(shown(None, &open).len(), 1);
        open.insert(root.clone());
        assert_eq!(shown(None, &open).len(), 7);
        assert!(shown(Some(&root.join("missing")), &open).is_empty());
    }
}
