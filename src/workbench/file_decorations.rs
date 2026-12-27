//! Marks beside the names of files, in every list that shows files: problems,
//! what extensions say, and what Git says. File decoration providers run in
//! the extension host. Only the names that lists show are asked for, and in
//! the Explorer a few more around them for smooth scrolling.
use super::{problems::Mark as Problems, source_control::marks::Mark as Change, *};
use gpui::App;
use std::{borrow::Cow, cell::RefCell, collections::BTreeSet};

/// How many names the extension host looks at.
const MOST: usize = 1024;

#[derive(Default)]
pub(super) struct Files {
    enabled: bool,
    version: u64,
    /// A file goes by its path, and anything else by its address.
    watched: BTreeSet<PathBuf>,
    /// What the lists have drawn in this frame.
    drawn: RefCell<BTreeSet<PathBuf>>,
    pub entries: BTreeMap<PathBuf, host::FileDecoration>,
}

impl Files {
    pub fn enable(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.entries.clear();
        self.watched.clear();
    }

    pub fn receive(&mut self, version: u64, entries: Vec<host::FileDecoration>) {
        if self.enabled && version == self.version {
            self.entries = entries
                .into_iter()
                .filter(|item| self.watched.contains(&item.path))
                .map(|item| (item.path.clone(), item))
                .collect();
        }
    }

    pub fn watched(&self) -> &BTreeSet<PathBuf> {
        &self.watched
    }

    /// Whether these are other names than before.
    fn watch(&mut self, paths: BTreeSet<PathBuf>) -> bool {
        if self.watched == paths {
            return false;
        }
        self.entries.retain(|path, _| paths.contains(path));
        self.watched = paths;
        self.version += 1;
        true
    }

    pub fn draws(&self, path: &Path) {
        let mut drawn = self.drawn.borrow_mut();
        if !drawn.contains(path) {
            drawn.insert(path.to_owned());
        }
    }
}

impl Tab {
    /// The file that an editor of any kind shows. `path` leaves out those that
    /// keep it in a way of their own.
    pub(super) fn file(&self) -> Option<&Path> {
        match self {
            Self::Notebook(book) | Self::Twin(book) => book.path.as_deref(),
            Self::Search(page) => page.path(),
            _ => self.path(),
        }
    }

    /// What the marks of a tab are about. A comparison has those of its new
    /// side.
    pub(super) fn marked(&self) -> Option<Cow<'_, Path>> {
        match self {
            Self::Diff(diff, _) => diff.modified_path().map(Cow::Owned),
            Self::Virtual(doc) if doc.debug_session.is_none() => {
                Some(Cow::Borrowed(Path::new(&doc.uri)))
            }
            _ => self.file().map(Cow::Borrowed),
        }
    }
}

/// Everything there is to say beside the name of a file or a folder.
#[derive(Default)]
pub(super) struct Face<'a> {
    pub problems: Option<Problems>,
    pub item: Option<&'a host::FileDecoration>,
    pub change: Option<Change>,
    pub ignored: bool,
}

impl Face<'_> {
    pub fn is_empty(&self) -> bool {
        self.problems.is_none() && self.item.is_none() && self.change.is_none() && !self.ignored
    }

    /// Something in the folder stands out. It has a dot then, and no letters.
    pub fn inside(&self) -> bool {
        self.problems.is_some_and(|mark| mark.count == 0)
            || self.item.is_some_and(|item| item.inside)
            || self.change.is_some_and(|mark| mark.inside)
    }

    /// Problems come first, then what extensions say, and Git at the end.
    pub fn letters(&self, git: bool) -> Vec<String> {
        if self.inside() {
            return vec![];
        }
        let number = self.problems.and_then(Problems::badge);
        let own = self.item.and_then(|item| item.badge.clone());
        let letter = self.change.filter(|_| git).and_then(|mark| mark.letter());
        let letters = [number, own, letter.map(str::to_owned)];
        letters.into_iter().flatten().collect()
    }

    /// The first one that has a color gives it to the name.
    pub fn color(&self, surface: u32, cx: &App) -> Option<u32> {
        let own = self.item.and_then(|item| item.color.as_deref());
        (self.problems.and_then(|mark| mark.color(surface, cx)))
            .or_else(|| theme::named_color(cx, own?, surface))
            .or_else(|| self.change?.look.color(surface, cx))
            .or_else(|| {
                let name = "gitDecoration.ignoredResourceForeground";
                let usual = theme::palette(cx).dim;
                (self.ignored).then(|| theme::color(cx, name, surface, usual))
            })
    }

    pub fn words(&self) -> Vec<String> {
        if self.inside() {
            return vec![Problems::default().words()];
        }
        let item = self.item.and_then(|item| item.tooltip.clone());
        let change = self.change.and_then(|mark| mark.word());
        let all = [
            self.problems.map(Problems::words),
            item,
            change.map(str::to_owned),
        ];
        let mut words: Vec<String> = vec![];
        for word in all.into_iter().flatten() {
            if !words.contains(&word) {
                words.push(word);
            }
        }
        words
    }
}

impl Workbench {
    pub(super) fn file_face(&self, path: &Path) -> Face<'_> {
        Face {
            problems: self.problem_mark(path),
            item: self.file_decorations.entries.get(path),
            change: self.git_mark(path),
            ignored: self.ignored_names.has(path),
        }
    }

    /// Before the lists draw their rows.
    pub(super) fn sync_file_decorations(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.sync_git_marks();
        self.file_decorations.drawn.get_mut().clear();
        cx.defer_here(window, |app, window, cx| {
            app.watch_names(f32::from(window.viewport_size().height), cx);
        });
    }

    /// After they have drawn them.
    pub(super) fn watch_names(&mut self, height: f32, cx: &mut Context<Self>) {
        let mut paths = self.file_decorations.drawn.borrow().clone();
        if self.side_visible(Sidebar::Explorer) {
            if !self.workspace.project.multi() && !self.workspace.project.is_empty() {
                paths.insert(self.workspace.root.clone());
            }
            if self.expanded {
                let offset = self.tree_scroll.0.borrow().base_handle.offset().y;
                let top = (-f32::from(offset) / 22.) as usize;
                let count = (height / 22.).ceil() as usize;
                let rows = self.workspace.rows();
                let start = top.min(rows.len().saturating_sub(count)).saturating_sub(16);
                paths.extend(
                    rows.iter()
                        .skip(start)
                        .take((count + 32).min(512))
                        .map(|row| row.path.clone()),
                );
            }
        }
        if let Some(path) = self.tabs.get(self.active).and_then(Tab::marked) {
            paths.insert(path.into_owned());
        }
        for path in self.tabs.iter().filter_map(Tab::marked) {
            if paths.len() >= MOST {
                break;
            }
            paths.insert(path.into_owned());
        }
        let files = &mut self.file_decorations;
        let news = files.watch(paths);
        if news && files.enabled {
            let event =
                json!({"type":"fileDecorations", "version":files.version, "paths":files.watched});
            self.send(event);
        }
        self.ask_ignored(news, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_are_scoped_to_watched_paths_and_provider_lifetimes() {
        let mut files = Files::default();
        files.enable(true);
        files.version = 3;
        let path = PathBuf::from("main.rs");
        files.watched.insert(path.clone());
        let entries = || {
            serde_json::from_value(json!([
                {"path":"main.rs", "badge":"M", "tooltip":"Modified"},
                {"path":"old.rs", "badge":"D"}
            ]))
            .unwrap()
        };
        files.receive(3, entries());
        files.receive(2, vec![]);
        assert_eq!(files.entries.len(), 1);
        assert_eq!(files.entries[&path].badge.as_deref(), Some("M"));
        // Names that no list shows any more are forgotten.
        assert!(!files.watch(files.watched.clone()));
        assert!(files.watch(BTreeSet::from([PathBuf::from("memo:/a")])));
        assert_eq!((files.version, files.entries.len()), (4, 0));
        files.enable(false);
        files.receive(4, entries());
        assert!(files.entries.is_empty());
    }

    #[test]
    fn marks_stand_in_one_order_and_a_folder_only_has_a_dot() {
        let item = |value| serde_json::from_value::<host::FileDecoration>(value).unwrap();
        let own = item(json!({"path":"a", "badge":"2, X", "tooltip":"Two • Ten"}));
        let mut face = Face {
            problems: Some(Problems {
                error: true,
                count: 12,
            }),
            item: Some(&own),
            ..Default::default()
        };
        assert_eq!(face.letters(true).join(", "), "9+, 2, X");
        assert_eq!(face.words(), ["12 problems in this file", "Two • Ten"]);
        assert!(!face.inside());
        let around = item(json!({"path":"a", "badge":"●", "inside":true}));
        face.item = Some(&around);
        assert!(face.inside() && face.letters(true).is_empty());
        assert_eq!(face.words(), ["Contains emphasized items"]);
        assert!(Face::default().is_empty() && Face::default().words().is_empty());
    }
}
