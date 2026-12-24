//! Each branch can remember the editors that were open on it.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Branches<T> {
    current: String,
    sets: BTreeMap<String, T>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench) struct WorkingSets(BTreeMap<PathBuf, Branches<Editors>>);

impl WorkingSets {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<T: Clone> Branches<T> {
    /// Keep what was open for the branch before, and find what belongs to this one.
    fn switch(&mut self, branch: String, open: T) -> Option<T> {
        let before = std::mem::replace(&mut self.current, branch);
        self.sets.insert(before, open);
        self.sets.get(&self.current).cloned()
    }
}

impl Workbench {
    pub(in crate::workbench) fn keeps_working_sets(&self) -> bool {
        self.settings.get("scm.workingSets.enabled", "") == true
    }

    /// Called for each frame, to notice another branch.
    pub(in crate::workbench) fn sync_working_sets(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.keeps_working_sets() {
            // Nothing stays behind once this is off. Without trust the
            // settings of the folder are not known yet.
            if self.trust.trusted {
                self.working_sets.0.clear();
            }
            return;
        }
        let Some(branch) = self.git.checked_out() else {
            return;
        };
        match self.working_sets.0.get(self.git_root()) {
            Some(known) if known.current == branch => {}
            Some(_) => cx.defer_here(w, Self::switch_working_set),
            None => {
                let first = Branches {
                    current: branch,
                    sets: BTreeMap::new(),
                };
                let root = self.git_root().to_owned();
                self.working_sets.0.insert(root, first);
            }
        }
    }

    fn switch_working_set(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(branch), root) = (self.git.checked_out(), self.git_root().to_owned()) else {
            return;
        };
        let open = self.snapshot_session(true).editors();
        let known = self.working_sets.0.get_mut(&root);
        let Some(known) = known.filter(|known| known.current != branch) else {
            return;
        };
        let next = known.switch(branch, open);
        if next.is_none() && self.settings.get("scm.workingSets.default", "") != "empty" {
            return;
        }
        // Someone who switches in the terminal goes on typing there.
        let panel = self.bottom_visible && self.parts.panel.contains_focused(w, cx);
        let focus = w.focused(cx).filter(|_| panel);
        let closing = (0..self.tabs.len()).filter(|ix| self.comes_back(*ix));
        let closing: Vec<_> = closing.collect();
        // Editors in other windows come back first. While someone composes
        // text in one of them, everything stays open.
        if !self.return_tabs(&closing, w, cx) {
            return;
        }
        // One of them can bring text that is not saved yet.
        let closing = closing.into_iter().filter(|ix| self.comes_back(*ix));
        self.remove_tabs(closing.collect(), &[], true, w, cx);
        match next {
            Some(next) => {
                let kept = self.groups.clear();
                self.restore_editors(next, kept, w, cx);
            }
            None => self.groups.merge(),
        }
        if let Some(focus) = focus {
            w.focus(&focus, cx);
        }
        cx.notify();
    }

    /// Only editors that a set can open again are closed for another one.
    fn comes_back(&self, ix: usize) -> bool {
        // The editor in a comparison goes where that goes.
        let ix = self.groups.outer(ix);
        match &self.tabs[ix] {
            Tab::Diff(diff, _) => diff.kept().is_some() && !self.has_changes(ix),
            Tab::Linked(_) => self.model_index(ix).is_some(),
            Tab::Doc(doc) => doc.path.is_some() && !doc.dirty(),
            Tab::Search(page) => page.path().is_some() && !self.tabs[ix].dirty(),
            Tab::Browser(_) => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::dirty_snapshot;
    use super::*;

    #[test]
    fn sets_come_back_with_the_window() {
        let editors = dirty_snapshot().editors();
        let known = Branches {
            current: "main".into(),
            sets: [("topic".to_owned(), editors)].into(),
        };
        let mut state = dirty_snapshot();
        let empty = serde_json::to_string(&state).unwrap();
        assert!(!empty.contains("working_sets"));
        state.working_sets.0.insert("repo".into(), known);
        let saved = serde_json::to_string(&state).unwrap();
        assert!(serde_json::from_str::<Snapshot>(&saved).unwrap() == state);
    }

    #[test]
    fn a_branch_finds_its_editors_again() {
        let mut known = Branches {
            current: "main".into(),
            sets: BTreeMap::new(),
        };
        assert_eq!(known.switch("topic".into(), "a b"), None);
        assert_eq!(known.switch("main".into(), "c"), Some("a b"));
        assert_eq!(known.switch("topic".into(), "a"), Some("c"));
        assert_eq!(known.switch("new".into(), "d"), None);
        assert_eq!(known.switch("main".into(), "e"), Some("a"));
        assert_eq!(known.sets.len(), 3);
    }
}
