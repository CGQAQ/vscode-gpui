//! Where a file was scrolled to, what was selected and what was folded in it
//! when its editor closed. The next editor of the file starts there. Each
//! group remembers its own, as long as it is open.
use super::*;
use serde::{Deserialize, Serialize};

const RESTORE: &str = "workbench.editor.restoreViewState";
const SHARED: &str = "workbench.editor.sharedViewState";
/// So many files are remembered.
const MOST: usize = 100;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct State {
    selections: Vec<(Pos, Pos)>,
    left: f32,
    top: f64,
    #[serde(default)]
    folds: tracked::Folds,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    own_folds: Vec<(usize, usize)>,
    /// The folds fit only a text of this length.
    size: usize,
}

impl State {
    fn capture(editor: &EditorState) -> Self {
        let (first, others) = document::selections(editor);
        let mut selections = vec![first];
        selections.extend(others);
        Self {
            selections,
            left: f32::from(editor.scroll_offset().x),
            top: editor.scroll_y_f64(),
            folds: tracked::Folds::capture(editor),
            own_folds: vec![],
            size: editor.text().len(),
        }
    }

    fn restore(self, state: &mut EditorState, cx: &mut Context<EditorState>) {
        if self.size == state.text().len() {
            self.folds
                .restore(state, &document::Tracked::default(), None, cx);
        }
        let ranges = self.selections.iter().map(|(anchor, caret)| {
            let (a, b) = (anchor.byte(state.text()), caret.byte(state.text()));
            (a.min(b)..a.max(b), a > b)
        });
        state.set_selections(ranges.collect(), cx);
        state.set_scroll_offset(gpui::point(gpui::px(self.left), gpui::px(0.)), cx);
        state.set_scroll_y_f64(self.top, cx);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct File<S> {
    path: PathBuf,
    /// By the number of the group. The last one is the latest.
    states: Vec<(u64, S)>,
}

/// The file that was closed last is the last one. In a session the number of a
/// group is its place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Memory<S = State>(Vec<File<S>>);

impl<S> Default for Memory<S> {
    fn default() -> Self {
        Self(vec![])
    }
}

impl<S: Clone> Memory<S> {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn keep(&mut self, path: &Path, group: u64, state: S) {
        let at = self.0.iter().position(|file| file.path == path);
        let mut file = at.map(|at| self.0.remove(at)).unwrap_or_else(|| File {
            path: path.to_owned(),
            states: vec![],
        });
        file.states.retain(|(id, _)| *id != group);
        file.states.push((group, state));
        self.0.push(file);
        let many = self.0.len().saturating_sub(MOST);
        self.0.drain(..many);
    }

    fn find(&self, path: &Path, group: u64, shared: bool) -> Option<&S> {
        let states = &self.0.iter().find(|file| file.path == path)?.states;
        let own = states.iter().find(|(id, _)| *id == group);
        own.or_else(|| states.last().filter(|_| shared))
            .map(|(_, state)| state)
    }

    pub(super) fn remap(&mut self, old: &Path, new: Option<&Path>) {
        self.0.retain_mut(|file| {
            let Ok(rest) = file.path.strip_prefix(old) else {
                return true;
            };
            let Some(new) = new else { return false };
            file.path = match rest.as_os_str().is_empty() {
                true => new.to_owned(),
                false => new.join(rest),
            };
            true
        });
    }

    /// With other numbers for the groups. What belongs to none stays only for
    /// its file, if groups share what they remember.
    fn renumbered(&self, shared: bool, number: impl Fn(u64) -> Option<u64>) -> Self {
        let mut files = self.0.clone();
        files.retain_mut(|file| {
            let last = file.states.last().cloned();
            file.states
                .retain_mut(|(id, _)| number(*id).map(|new| *id = new).is_some());
            if file.states.is_empty() && shared {
                file.states.extend(last.map(|(_, state)| (u64::MAX, state)));
            }
            !file.states.is_empty()
        });
        Self(files)
    }
}

#[derive(Default)]
pub(super) struct Views {
    pub closed: Memory,
    /// The same for notebooks.
    pub books: Books,
    /// What a session knows, until its groups are there.
    pub stored: Option<(Memory, Books)>,
}

pub(super) type Books = Memory<notebook::Place>;

impl Workbench {
    fn shares_views(&self) -> bool {
        self.settings.get(SHARED, "") == true
    }

    /// Call this before an editor of a file goes away.
    pub(super) fn keep_view(&mut self, ix: usize, cx: &gpui::App) {
        // Quick Open closes what it only showed.
        // An editor in a comparison never had a place of its own.
        if self.quick.preview.active() || self.groups.is_inner(ix) {
            return;
        }
        if let Some(group) = self.groups.group_of(ix)
            && let Some((path, place)) = self.place_of_book(ix, cx)
        {
            let group = self.groups.id(group);
            return self.view_states.books.keep(&path, group, place);
        }
        let tab = &self.tabs[ix];
        let is_open = match tab {
            Tab::Doc(doc) => !doc.preloaded,
            Tab::Linked(_) => true,
            _ => false,
        };
        if let Some(path) = tab.path().filter(|_| is_open)
            && let Some(group) = self.groups.group_of(ix)
            && let Some(editor) = tab.editor()
            // One that was never drawn doesn't know where it is.
            && editor.read(cx).visible_row_range().is_some()
        {
            let mut state = State::capture(editor.read(cx));
            state.own_folds = self.own_folds(editor, cx);
            (self.view_states.closed).keep(path, self.groups.id(group), state);
        }
    }

    /// Whether a file that opens in this group now starts where it was.
    pub(super) fn knows_view(&self, path: &Path, group: usize) -> bool {
        let language = document::language(path);
        self.settings.at(Some(path), RESTORE, language) != false
            && (self.view_states.closed)
                .find(path, self.groups.id(group), self.shares_views())
                .is_some()
    }

    /// Show a new editor where the file was left, or from its start. A `copy`
    /// already shows the place of another editor of the file.
    pub(super) fn recall_view(&mut self, ix: usize, copy: bool, cx: &mut Context<Self>) {
        let Some(group) = self.groups.group_of(ix) else {
            return;
        };
        let tab = &self.tabs[ix];
        let (Some(path), Some(editor)) = (tab.path(), tab.editor()) else {
            return;
        };
        let known = self.knows_view(path, group);
        let shared = self.shares_views();
        let state = (self.view_states.closed)
            .find(path, self.groups.id(group), shared)
            .filter(|_| known)
            .cloned();
        if state.is_none() && copy && shared {
            return;
        }
        let (left, top) = state.as_ref().map_or((0., 0.), |s| (s.left, s.top));
        let editor = editor.clone();
        if let Some(state) = (state.as_ref()).filter(|s| s.size == editor.read(cx).text().len()) {
            self.recall_folds(&editor, &state.own_folds, cx);
        }
        editor.update(cx, |editor, cx| {
            // An editor that comes back with its undo steps still has them.
            editor.unfold_all(cx);
            match state {
                Some(state) => state.restore(editor, cx),
                None => {
                    editor.set_selections(vec![(0..0, false)], cx);
                    editor.set_scroll_offset(Default::default(), cx);
                    editor.set_scroll_y_f64(0., cx);
                }
            }
        });
        match &mut self.tabs[ix] {
            Tab::Doc(doc) => _ = doc.capture_selections(cx),
            Tab::Linked(view) => view.begin(left, top, cx),
            _ => {}
        }
    }

    /// Where the notebook of this tab was when it closed in a group.
    pub(super) fn known_place(&self, ix: usize, group: usize) -> Option<notebook::Place> {
        let group = self.groups.id(group);
        let book = self.tabs[ix].book().filter(|book| !book.is_interactive())?;
        let path = book.path.as_deref()?;
        let books = &self.view_states.books;
        books.find(path, group, self.shares_views()).cloned()
    }

    /// For the session, where groups have places instead of numbers.
    pub(super) fn stored_views(&self) -> (Memory, Books) {
        let place = |id| self.groups.with_id(id).map(|group| group as u64);
        let shared = self.shares_views();
        let Views { closed, books, .. } = &self.view_states;
        (
            closed.renumbered(shared, place),
            books.renumbered(shared, place),
        )
    }

    /// Call this when the groups of a session are there.
    pub(super) fn recall_views(&mut self) {
        let Some((stored, books)) = self.view_states.stored.take() else {
            return;
        };
        let ids: Vec<_> = (0..self.groups.len())
            .map(|group| self.groups.id(group))
            .collect();
        let id = |place| ids.get(usize::try_from(place).ok()?).copied();
        let shared = self.shares_views();
        self.view_states.closed = stored.renumbered(shared, id);
        self.view_states.books = books.renumbered(shared, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: usize) -> State {
        let caret = Pos { line, character: 0 };
        State {
            selections: vec![(caret, caret)],
            left: 0.,
            top: line as f64 * -20.,
            folds: Default::default(),
            own_folds: vec![],
            size: 7,
        }
    }

    #[test]
    fn each_group_remembers_its_own_place() {
        let mut views = Memory::default();
        let file = Path::new("/a/b.rs");
        views.keep(file, 1, at(10));
        views.keep(file, 2, at(20));
        assert_eq!(views.find(file, 1, false), Some(&at(10)));
        assert_eq!(views.find(file, 2, true), Some(&at(20)));
        assert_eq!(views.find(file, 3, false), None);
        assert_eq!(views.find(file, 3, true), Some(&at(20)));
        views.keep(file, 1, at(30));
        assert_eq!(views.find(file, 3, true), Some(&at(30)));
        assert_eq!(views.find(Path::new("/a"), 1, true), None);
    }

    #[test]
    fn only_the_latest_files_are_remembered() {
        let mut views = Memory::default();
        let name = |ix: usize| PathBuf::from(format!("/a/{ix}"));
        for ix in 0..MOST {
            views.keep(&name(ix), 1, at(ix));
        }
        views.keep(&name(0), 2, at(5));
        views.keep(&name(MOST), 1, at(1));
        assert!(views.find(&name(0), 1, false).is_some());
        assert!(views.find(&name(1), 1, false).is_none());
        assert_eq!(views.0.len(), MOST);
    }

    #[test]
    fn a_renamed_folder_takes_its_files_along() {
        let mut views = Memory::default();
        views.keep(Path::new("/a/b/c.rs"), 1, at(1));
        views.keep(Path::new("/a/bc.rs"), 1, at(2));
        views.remap(Path::new("/a/b"), Some(Path::new("/x")));
        assert_eq!(views.find(Path::new("/x/c.rs"), 1, false), Some(&at(1)));
        views.remap(Path::new("/x/c.rs"), None);
        assert_eq!(views.0.len(), 1);
    }

    #[test]
    fn a_session_knows_groups_by_their_place() {
        let mut views = Memory::default();
        let file = Path::new("/a/b.rs");
        views.keep(file, 41, at(1));
        views.keep(file, 77, at(2));
        views.keep(Path::new("/a/c.rs"), 5, at(3));
        let place = |id| [41, 77].iter().position(|open| *open == id);
        let stored = views.renumbered(false, |id| place(id).map(|ix| ix as u64));
        assert_eq!(stored.0.len(), 1);
        let text = serde_json::to_string(&stored).unwrap();
        let read: Memory = serde_json::from_str(&text).unwrap();
        let again = read.renumbered(false, |place| [8, 9].get(place as usize).copied());
        assert_eq!(again.find(file, 8, false), Some(&at(1)));
        assert_eq!(again.find(file, 9, false), Some(&at(2)));
        // A closed group still tells the others about the file.
        let shared = views.renumbered(true, |id| place(id).map(|ix| ix as u64));
        assert_eq!(shared.0.len(), 2);
        assert_eq!(shared.find(Path::new("/a/c.rs"), 0, true), Some(&at(3)));
    }
}
