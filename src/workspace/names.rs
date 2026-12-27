//! Find files and folders by name for the search field in Explorer.
use super::{Excludes, Project, Visit};
use crate::remote;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};

/// More matches than this do not help anyone.
const MOST: usize = 512;

fn fold(text: &str) -> Vec<char> {
    text.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

/// Where the letters of the query are in the name. Letters next to each other
/// win over ones that are spread out.
pub fn letters(name: &str, query: &str, fuzzy: bool) -> Option<Vec<usize>> {
    let (name, query) = (fold(name), fold(query));
    if query.is_empty() {
        return None;
    }
    if let Some(start) = name.windows(query.len()).position(|part| part == query) {
        return Some((start..start + query.len()).collect());
    }
    if !fuzzy {
        return None;
    }
    let mut letters = name.iter().enumerate();
    query
        .iter()
        .map(|wanted| letters.find(|(_, c)| *c == wanted).map(|(ix, _)| ix))
        .collect()
}

/// What a workspace shows while everything else is hidden: each folder with
/// what is in it, and whether that is a folder too.
pub type Shown = HashMap<PathBuf, Vec<(PathBuf, bool)>>;

#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// Each match, and whether it is a folder.
    matches: HashMap<PathBuf, bool>,
    /// How many matches are somewhere inside a folder.
    inside: HashMap<PathBuf, usize>,
    /// There are others.
    pub more: bool,
}

/// Files and folders that aren't on this computer, as somebody else has listed
/// them, and whether each is a folder.
pub type Listed = BTreeMap<PathBuf, bool>;

/// A list of files has no folders, but each file is in some.
pub fn listed(project: &Project, files: impl IntoIterator<Item = PathBuf>) -> Listed {
    let mut all = Listed::new();
    for file in files {
        let Some(root) = project.folder(&file) else {
            continue;
        };
        let around = file.ancestors().skip(1);
        for folder in around.take_while(|path| *path != root.path) {
            if all.insert(folder.to_owned(), true).is_some() {
                break;
            }
        }
        all.entry(file).or_insert(false);
    }
    all
}

impl Found {
    fn extend(&mut self, root: &Path, matches: impl Iterator<Item = (PathBuf, bool)>) {
        let mut count = 0;
        for (path, folder) in matches {
            if count == MOST {
                self.more = true;
                break;
            }
            count += usize::from(self.add(root, &path, folder));
        }
    }

    /// Returns whether this is a new match.
    fn add(&mut self, root: &Path, path: &Path, folder: bool) -> bool {
        if self.matches.insert(path.to_owned(), folder).is_some() {
            return false;
        }
        for parent in path.ancestors().skip(1) {
            *self.inside.entry(parent.to_owned()).or_default() += 1;
            if parent == root {
                break;
            }
        }
        true
    }

    pub fn is_match(&self, path: &Path) -> bool {
        self.matches.contains_key(path)
    }

    pub fn inside(&self, folder: &Path) -> usize {
        self.inside.get(folder).copied().unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.matches.is_empty()
    }

    pub fn len(&self) -> usize {
        self.matches.len()
    }

    pub fn shown(&self) -> Shown {
        let mut children = Shown::new();
        let folders = self
            .inside
            .keys()
            .filter(|path| !self.matches.contains_key(*path))
            .map(|path| (path, true));
        let all = self.matches.iter().map(|(path, folder)| (path, *folder));
        for (path, folder) in all.chain(folders) {
            if let Some(parent) = path.parent()
                && self.inside.contains_key(parent)
            {
                let entry = (path.clone(), folder);
                children.entry(parent.to_owned()).or_default().push(entry);
            }
        }
        children
    }
}

/// Search every folder of the workspace. `None` means that it was cancelled.
pub fn find(
    project: &Project,
    excludes: &Excludes,
    elsewhere: &Listed,
    query: &str,
    fuzzy: bool,
    cancelled: impl Fn() -> bool,
) -> Option<Found> {
    let mut found = Found::default();
    let fits = |name: &std::ffi::OsStr| letters(&name.to_string_lossy(), query, fuzzy).is_some();
    for folder in &project.folders {
        let root = &folder.path;
        if remote::is(root) {
            let matches = elsewhere.iter().filter(|(path, _)| {
                path.file_name().is_some_and(fits)
                    && project.folder(path).is_some_and(|own| own.path == *root)
            });
            found.extend(root, matches.map(|(path, folder)| (path.clone(), *folder)));
        } else {
            let entries = super::walk(project, excludes, root, Visit::Names, &cancelled);
            let matches = entries.filter(|entry| entry.depth() > 0 && fits(entry.file_name()));
            let matches = matches.map(|entry| {
                let kind = entry.file_type();
                let is_folder = kind.is_some_and(|kind| {
                    kind.is_dir() || kind.is_symlink() && entry.path().is_dir()
                });
                (entry.into_path(), is_folder)
            });
            found.extend(root, matches);
        }
        if cancelled() {
            return None;
        }
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn letters_next_to_each_other_come_first() {
        let find = |name, query, fuzzy| letters(name, query, fuzzy);
        assert_eq!(find("readFileSync", "file", true), Some(vec![4, 5, 6, 7]));
        assert_eq!(find("readFileSync", "rfs", true), Some(vec![0, 4, 8]));
        assert_eq!(find("readFileSync", "rfs", false), None);
        assert_eq!(find("readFileSync", "sf", true), None);
        assert_eq!(find("ÉTAT", "état", false), Some(vec![0, 1, 2, 3]));
        assert_eq!(find("a", "", true), None);
    }

    #[test]
    fn matches_come_with_the_folders_around_them() {
        let dir = tempfile::tempdir().unwrap();
        let root = super::super::canonicalize(dir.path()).unwrap();
        for file in [
            "src/view/view.rs",
            "src/model.rs",
            "docs/overview.md",
            "node_modules/view/index.js",
            "ignored/view.txt",
            ".gitignore",
        ] {
            fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            fs::write(root.join(file), "ignored\n").unwrap();
        }
        let project = Project::open(vec![root.clone()]).unwrap();
        let none = Listed::new();
        let search = |query, fuzzy| {
            find(&project, &Excludes::default(), &none, query, fuzzy, || {
                false
            })
            .unwrap()
        };
        let found = search("VIEW", false);
        let at = |path: &str| root.join(path);
        for path in [
            "src/view",
            "src/view/view.rs",
            "docs/overview.md",
            "ignored/view.txt",
        ] {
            assert!(found.is_match(&at(path)), "{path}");
        }
        assert!(!found.is_match(&at("src")) && !found.is_match(&at("node_modules/view")));
        assert_eq!(found.inside(&at("src")), 2);
        assert_eq!(found.inside(&at("src/view")), 1);
        assert_eq!(found.inside(&root), 4);
        let mut top = found.shown().remove(&root).unwrap();
        top.sort();
        assert_eq!(
            top,
            [(at("docs"), true), (at("ignored"), true), (at("src"), true)]
        );
        assert!(search("mdl", false).is_empty());
        assert!(search("mdl", true).is_match(&at("src/model.rs")));
        assert!(find(&project, &Excludes::default(), &none, "v", true, || true).is_none());
        for n in 0..MOST {
            fs::write(root.join(format!("view{n}")), "").unwrap();
        }
        assert!(search("view", false).more);
    }

    #[test]
    fn a_list_from_elsewhere_has_the_folders_around_its_files() {
        let at = |path: &str| remote::path("test+box", path).unwrap();
        let project = Project::single(at("/work"));
        let files = ["/work/src/view/a.rs", "/work/src/b.rs", "/other/view.rs"];
        let all = listed(&project, files.map(at));
        let found = |query| {
            let excludes = Excludes::default();
            find(&project, &excludes, &all, query, false, || false).unwrap()
        };
        let view = found("view");
        assert!(view.is_match(&at("/work/src/view")) && view.len() == 1);
        assert_eq!(view.inside(&at("/work/src")), 1);
        assert_eq!(view.shown()[&at("/work")], [(at("/work/src"), true)]);
        assert!(found("work").is_empty());
        assert_eq!(found("rs").len(), 2);
    }
}
