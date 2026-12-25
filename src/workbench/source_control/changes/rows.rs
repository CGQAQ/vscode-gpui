//! The rows of changes in Source Control: groups with files, or with folders
//! and the files in them.
use super::super::repositories::Id;
use crate::workbench::tree_find::{Names, Query, fold};
use crate::workspace::tree::{NameKey, file_key, path_key};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    List,
    Tree,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Path,
    Name,
    Status,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub mode: Mode,
    pub sort: Sort,
    /// Folders with nothing but another folder share its row.
    pub compact: bool,
}

pub struct Item<'a> {
    /// Finds the change again.
    pub ix: usize,
    pub path: &'a Path,
    pub status: &'a str,
}

/// Names a row while others come and go. The number is that of the group.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    /// The name of a repository, above all that belongs to it.
    Repository,
    /// A part of the field for a message and its button, from the top.
    Message(usize),
    Group(usize),
    Folder(usize, PathBuf),
    File(usize, PathBuf),
}

impl Key {
    pub fn group(&self) -> usize {
        match self {
            Self::Group(group) | Self::Folder(group, _) | Self::File(group, _) => *group,
            Self::Repository | Self::Message(_) => usize::MAX,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Whose change it is, if the list has several repositories.
    pub repo: Option<Id>,
    pub key: Key,
    pub depth: usize,
    /// Whether a group or a folder shows what is in it.
    pub open: Option<bool>,
    /// The change of a file.
    pub item: usize,
    /// Names of folders that share this row.
    pub names: String,
}

pub fn parts(path: &Path) -> Vec<NameKey> {
    let names = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy());
    names.map(|name| file_key(&name)).collect()
}

fn sorted(items: &[Item], sort: Sort) -> Vec<usize> {
    let mut order: Vec<_> = (0..items.len()).collect();
    match sort {
        Sort::Name => order.sort_by_cached_key(|&ix| {
            let name = items[ix].path.file_name().unwrap_or_default();
            file_key(&name.to_string_lossy())
        }),
        Sort::Path => order.sort_by_cached_key(|&ix| path_key(items[ix].path)),
        Sort::Status => {
            order.sort_by_cached_key(|&ix| (items[ix].status, path_key(items[ix].path)))
        }
    }
    order
}

#[derive(Default)]
struct Folder {
    folders: BTreeMap<NameKey, (String, Folder)>,
    files: Vec<usize>,
}

impl Folder {
    fn add(&mut self, folders: &[String], item: usize) {
        match folders {
            [] => self.files.push(item),
            [name, rest @ ..] => {
                let entry = self.folders.entry(file_key(name));
                let entry = entry.or_insert_with(|| (name.clone(), Folder::default()));
                entry.1.add(rest, item);
            }
        }
    }

    fn rows(&self, at: &Place, look: Look, rows: &mut Vec<Row>) {
        for (name, folder) in self.folders.values() {
            let (mut folder, mut names) = (folder, name.clone());
            let mut path = at.path.join(name);
            while look.compact && folder.files.is_empty() && folder.folders.len() == 1 {
                let Some((name, inner)) = folder.folders.values().next() else {
                    break;
                };
                names = format!("{names}{}{name}", std::path::MAIN_SEPARATOR);
                path.push(name);
                folder = inner;
            }
            let key = Key::Folder(at.group, path.clone());
            let open = !at.closed.contains(&key);
            rows.push(Row {
                repo: None,
                key,
                depth: at.depth,
                open: Some(open),
                item: 0,
                names,
            });
            if open {
                let inside = Place {
                    path: &path,
                    depth: at.depth + 1,
                    ..*at
                };
                folder.rows(&inside, look, rows);
            }
        }
        let name = |ix: &usize| {
            let name = at.items[*ix].path.file_name().unwrap_or_default();
            file_key(&name.to_string_lossy())
        };
        let mut files = self.files.clone();
        files.sort_by_cached_key(name);
        rows.extend(files.into_iter().map(|ix| at.file(ix)));
    }
}

#[derive(Clone, Copy)]
struct Place<'a> {
    group: usize,
    items: &'a [Item<'a>],
    closed: &'a BTreeSet<Key>,
    path: &'a Path,
    depth: usize,
}

impl Place<'_> {
    fn file(&self, item: usize) -> Row {
        Row {
            repo: None,
            key: Key::File(self.group, self.items[item].path.to_owned()),
            depth: self.depth,
            open: None,
            item: self.items[item].ix,
            names: String::new(),
        }
    }
}

/// The folders of a file below the root, or all of them if it is elsewhere.
fn folders(root: &Path, path: &Path) -> Vec<String> {
    let inside = path.strip_prefix(root).unwrap_or(path);
    let parent = inside.parent().unwrap_or(Path::new(""));
    let names = parent.components().filter_map(|part| match part {
        Component::RootDir => None,
        part => Some(part.as_os_str().to_string_lossy().into_owned()),
    });
    names.collect()
}

/// What is left of the rows while someone looks for some of them. All of them
/// are open at first, so that closed ones stay for what is in them.
pub fn found(
    rows: Vec<Row>,
    query: &Query,
    closed: &BTreeSet<Key>,
    names: impl Fn(&Row) -> Names,
) -> Vec<Row> {
    let mut rows = query.sift(rows, |row| row.depth, names);
    for row in &mut rows {
        if closed.contains(&row.key) {
            row.open = Some(false);
        }
    }
    fold(rows, |row| row.depth, |row| row.open == Some(false))
}

pub fn rows(
    root: &Path,
    groups: &[(usize, Vec<Item>)],
    look: Look,
    closed: &BTreeSet<Key>,
) -> Vec<Row> {
    let mut rows = vec![];
    for (group, items) in groups {
        let key = Key::Group(*group);
        let open = !closed.contains(&key);
        rows.push(Row {
            repo: None,
            key,
            depth: 0,
            open: Some(open),
            item: 0,
            names: String::new(),
        });
        if !open {
            continue;
        }
        let place = Place {
            group: *group,
            items,
            closed,
            path: root,
            depth: 1,
        };
        if look.mode == Mode::List {
            rows.extend(
                sorted(items, look.sort)
                    .into_iter()
                    .map(|ix| place.file(ix)),
            );
            continue;
        }
        let mut tree = Folder::default();
        for (ix, item) in items.iter().enumerate() {
            tree.add(&folders(root, item.path), ix);
        }
        tree.rows(&place, look, &mut rows);
    }
    rows
}

/// What is closed around a row.
pub fn around(key: &Key, closed: &BTreeSet<Key>) -> Vec<Key> {
    let inside = |outer: &&Key| match (outer, key) {
        (Key::Group(outer), Key::Folder(group, _) | Key::File(group, _)) => outer == group,
        (Key::Folder(outer, folder), Key::Folder(group, path) | Key::File(group, path)) => {
            outer == group && path != folder && path.starts_with(folder)
        }
        _ => false,
    };
    closed.iter().filter(inside).cloned().collect()
}

/// The next group in one direction, or the first if none is selected.
pub fn next_group(groups: &[usize], current: Option<usize>, back: bool) -> Option<usize> {
    let at = current.and_then(|current| groups.iter().position(|group| *group == current));
    let count = groups.len();
    match at {
        None => groups.first().copied(),
        Some(_) if count < 2 => None,
        Some(at) => Some(groups[(at + if back { count - 1 } else { 1 }) % count]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: Look = Look {
        mode: Mode::List,
        sort: Sort::Path,
        compact: true,
    };
    const TREE: Look = Look {
        mode: Mode::Tree,
        ..LIST
    };

    fn root() -> PathBuf {
        PathBuf::from(if cfg!(windows) {
            r"C:\project"
        } else {
            "/project"
        })
    }

    fn shown(files: &[(&str, &str)], look: Look, closed: &BTreeSet<Key>) -> Vec<String> {
        let paths: Vec<_> = files.iter().map(|(path, _)| root().join(path)).collect();
        let items = paths.iter().zip(files);
        let items = items.map(|(path, (_, status))| Item {
            ix: 0,
            path,
            status,
        });
        let rows = rows(&root(), &[(7, items.collect())], look, closed);
        let text = |row: &Row| {
            let name = match &row.key {
                Key::Group(group) => group.to_string(),
                Key::Folder(..) => row.names.replace('\\', "/") + "/",
                Key::Repository | Key::Message(_) => unreachable!(),
                Key::File(_, path) => {
                    let path = path.strip_prefix(root()).unwrap();
                    path.to_string_lossy().replace('\\', "/")
                }
            };
            let mark = match row.open {
                Some(false) => "+",
                _ => "",
            };
            format!("{}{mark}{name}", " ".repeat(row.depth))
        };
        rows.iter().map(text).collect()
    }

    const FILES: [(&str, &str); 6] = [
        ("src/view/list.rs", "Modified"),
        ("readme.md", "Modified"),
        ("src/main.rs", "Added"),
        ("docs/guide/part10.md", "Deleted"),
        ("docs/guide/part9.md", "Modified"),
        ("src/View.rs", "Modified"),
    ];

    #[test]
    fn a_list_sorts_by_path_name_or_status() {
        let sorted = |sort| shown(&FILES, Look { sort, ..LIST }, &BTreeSet::new());
        assert_eq!(
            sorted(Sort::Path),
            [
                "7",
                " readme.md",
                " docs/guide/part9.md",
                " docs/guide/part10.md",
                " src/main.rs",
                " src/View.rs",
                " src/view/list.rs",
            ]
        );
        assert_eq!(
            sorted(Sort::Name)[1..4],
            [" src/view/list.rs", " src/main.rs", " docs/guide/part9.md"]
        );
        assert_eq!(
            sorted(Sort::Status)[1..4],
            [" src/main.rs", " docs/guide/part10.md", " readme.md"]
        );
    }

    #[test]
    fn a_tree_shows_folders_first_and_joins_lonely_ones() {
        let none = BTreeSet::new();
        assert_eq!(
            shown(&FILES, TREE, &none),
            [
                "7",
                " docs/guide/",
                "  docs/guide/part9.md",
                "  docs/guide/part10.md",
                " src/",
                "  view/",
                "   src/view/list.rs",
                "  src/main.rs",
                "  src/View.rs",
                " readme.md",
            ]
        );
        let look = Look {
            compact: false,
            ..TREE
        };
        let rows = shown(&FILES, look, &none);
        assert_eq!(rows[1..4], [" docs/", "  guide/", "   docs/guide/part9.md"]);
    }

    #[test]
    fn closed_groups_and_folders_hide_what_is_in_them() {
        let folder = Key::Folder(7, root().join("src"));
        let mut closed = BTreeSet::from([folder.clone()]);
        let rows = shown(&FILES, TREE, &closed);
        assert_eq!(rows[4..], [" +src/", " readme.md"]);
        // The other view does not know this folder.
        assert_eq!(shown(&FILES, LIST, &closed).len(), 7);
        let file = Key::File(7, root().join("src/view/list.rs"));
        assert_eq!(around(&file, &closed), std::slice::from_ref(&folder));
        assert_eq!(around(&folder, &closed), []);
        closed.insert(Key::Group(7));
        assert_eq!(shown(&FILES, TREE, &closed), ["+7"]);
        assert_eq!(around(&file, &closed), [Key::Group(7), folder]);
        assert_eq!(around(&Key::File(8, root().join("src/a")), &closed), []);
    }

    #[test]
    fn files_outside_the_repository_keep_all_their_folders() {
        let path = root().with_file_name("other").join("a.txt");
        let items = vec![Item {
            ix: 5,
            path: &path,
            status: "",
        }];
        let rows = rows(&root(), &[(0, items)], TREE, &BTreeSet::new());
        assert_eq!(rows.len(), 3);
        assert!(rows[1].names.ends_with("other"));
        assert_eq!((rows[2].depth, rows[2].item), (2, 5));
    }

    #[test]
    fn groups_follow_each_other_in_a_circle() {
        let groups = [4, 9, 2];
        assert_eq!(next_group(&groups, None, false), Some(4));
        assert_eq!(next_group(&groups, None, true), Some(4));
        assert_eq!(next_group(&groups, Some(9), false), Some(2));
        assert_eq!(next_group(&groups, Some(2), false), Some(4));
        assert_eq!(next_group(&groups, Some(4), true), Some(2));
        assert_eq!(next_group(&[4], Some(4), true), None);
        assert_eq!(next_group(&[], None, true), None);
    }

    /// What VS Code makes of the same files, from `scripts/conform-parts.mjs`.
    #[test]
    fn files_have_the_order_of_vs_code() {
        let all: serde_json::Value = serde_json::from_str(include_str!("cases.json")).unwrap();
        let texts = |value: &serde_json::Value| -> Vec<String> {
            let texts = value.as_array().unwrap().iter();
            texts.map(|text| text.as_str().unwrap().into()).collect()
        };
        let mut wrong = vec![];
        for case in all["cases"].as_array().unwrap() {
            let files: Vec<_> = case["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(texts)
                .collect();
            let files: Vec<_> = files.iter().map(|file| (&*file[0], &*file[1])).collect();
            let look = |sort| Look { sort, ..LIST };
            for (part, look) in [
                ("path", look(Sort::Path)),
                ("name", look(Sort::Name)),
                ("status", look(Sort::Status)),
                ("tree", TREE),
            ] {
                let shown = shown(&files, look, &BTreeSet::new());
                let own = shown[1..].iter().map(|row| {
                    let name = row.trim_start();
                    // The rows of files have the whole path in this test.
                    let depth = row.len() - name.len() - 1;
                    match name.strip_suffix('/').is_none() && part == "tree" {
                        true => " ".repeat(depth) + name.rsplit('/').next().unwrap(),
                        false => " ".repeat(depth) + name,
                    }
                });
                let own: Vec<_> = own.collect();
                let theirs = texts(&case[part]);
                if own != theirs {
                    wrong.push(format!("{part}\n  VS Code {theirs:?}\n  app     {own:?}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
