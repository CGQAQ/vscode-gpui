//! Merges after a restart. The window keeps the result and what is handled.
//! The texts come from Git again, as soon as it knows the conflict.
use super::*;
use crate::workbench::bound::UpdateHere as _;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench) struct Kept {
    root: PathBuf,
    path: PathBuf,
    handled: model::Handled,
    /// Whether anybody has changed the result.
    #[serde(default)]
    pub changed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    choice: Option<Side>,
}

/// A result that is a text without a merge so far.
pub(in crate::workbench) struct Waiting {
    kept: Kept,
    task: Option<Task<()>>,
}

enum Look {
    Later,
    Gone,
    Found(Box<Change>, Option<Arc<repository::renames::Rename>>),
}

pub(super) fn title(path: &Path) -> String {
    format!("Merging: {}", name(path))
}

/// The texts of Git, with a result that somebody has changed.
fn read(
    kept: &Kept,
    change: Change,
    rename: Option<Arc<repository::renames::Rename>>,
    text: Option<&str>,
    advanced: bool,
) -> anyhow::Result<(MergeReview, Start)> {
    let review = MergeReview::open_file(&change, &kept.root, rename)?;
    let mut start = Start::git(&review, advanced)?;
    if let Some(text) = text {
        start.model.open(text.to_owned());
    }
    start.model.recall(&kept.handled);
    Ok((review, start))
}

impl Workbench {
    /// What a restart needs. A merge of files belongs to the command that
    /// waits for it.
    pub(in crate::workbench) fn kept_merge(&self, doc: &Document) -> Option<Kept> {
        if let Some(waiting) = self.waiting_merges.get(&doc.editor.entity_id().as_u64()) {
            let mut kept = waiting.kept.clone();
            kept.changed |= doc.dirty();
            return doc.path.is_none().then_some(kept);
        }
        let merge = self.merge_for(doc)?;
        let git = merge.review.git()?;
        Some(Kept {
            root: git.root().to_owned(),
            path: git.path().to_owned(),
            handled: merge.model().handled.clone(),
            changed: doc.dirty(),
            choice: merge.choice,
        })
    }

    /// The tab with the result is there again.
    pub(in crate::workbench) fn await_merge(&mut self, ix: usize, kept: Kept) {
        let Some(doc) = self.tabs[ix].doc_mut() else {
            return;
        };
        doc.title = title(&kept.path);
        doc.address = None;
        let key = doc.editor.entity_id().as_u64();
        self.waiting_merges
            .insert(key, Waiting { kept, task: None });
    }

    fn look_for_conflict(&self, kept: &Kept) -> Look {
        if !self.git_may_run() {
            return Look::Later;
        }
        let known = self.repositories.around(&kept.path);
        let Some(known) = known.filter(|known| known.place.root == kept.root) else {
            let finding = &self.repositories.finding;
            let enabled = self.builtin_languages().git && self.git_enabled(&kept.path);
            return match enabled && (!finding.looked || finding.task.is_some()) {
                true => Look::Later,
                false => Look::Gone,
            };
        };
        let git = self.state_of(known);
        if *git == Default::default() || git.error.is_some() {
            return Look::Later;
        }
        let mut changes = git.changes.iter();
        match changes.find(|change| change.conflict && change.path == kept.path) {
            Some(change) => {
                let rename = git.rename_for(change).cloned();
                Look::Found(Box::new(change.clone()), rename)
            }
            None => Look::Gone,
        }
    }

    pub(in crate::workbench) fn read_kept_merges(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.waiting_merges.is_empty() {
            return;
        }
        // Somebody may have closed or saved the text.
        let docs = self.tabs.iter().filter_map(Tab::doc);
        let docs = docs.filter(|doc| doc.path.is_none());
        let keys: Vec<_> = docs.map(|doc| doc.editor.entity_id().as_u64()).collect();
        self.waiting_merges.retain(|key, _| keys.contains(key));
        let looks: Vec<_> = (self.waiting_merges.iter())
            .filter(|(_, waiting)| waiting.task.is_none())
            .map(|(&key, waiting)| (key, self.look_for_conflict(&waiting.kept)))
            .collect();
        for (key, look) in looks {
            match look {
                Look::Later => {}
                Look::Gone => self.end_waiting(key, "It has no conflict any more.", w, cx),
                Look::Found(change, rename) => self.read_kept_merge(key, *change, rename, w, cx),
            }
        }
    }

    fn waiting_doc(&self, key: u64) -> Option<usize> {
        let mut tabs = self.tabs.iter();
        tabs.position(|tab| {
            let doc = tab.doc().filter(|doc| doc.path.is_none());
            doc.is_some_and(|doc| doc.editor.entity_id().as_u64() == key)
        })
    }

    fn read_kept_merge(
        &mut self,
        key: u64,
        change: Change,
        rename: Option<Arc<repository::renames::Rename>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let advanced = options::advanced(&self.settings);
        let text = self.waiting_doc(key).and_then(|ix| {
            let doc = self.tabs[ix].doc()?;
            doc.dirty().then(|| doc.text.clone())
        });
        let Some(waiting) = self.waiting_merges.get_mut(&key) else {
            return;
        };
        let kept = waiting.kept.clone();
        let load =
            cx.background_spawn(
                async move { read(&kept, change, rename, text.as_deref(), advanced) },
            );
        waiting.task = Some(cx.spawn_in(w, async move |this, cx| {
            let result = load.await;
            let _ = this.update_here(cx, |app, w, cx| match result {
                Ok((review, start)) => app.show_kept_merge(key, review, start, w, cx),
                Err(why) => app.end_waiting(key, &format!("{why:#}"), w, cx),
            });
        }));
    }

    fn show_kept_merge(
        &mut self,
        key: u64,
        review: MergeReview,
        start: Start,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.waiting_doc(key) else {
            return;
        };
        let Some(doc) = self.tabs[ix].doc_mut() else {
            return;
        };
        if doc.saved.original != start.draft.original {
            if doc.dirty() {
                let why = "The file has another conflict now.";
                return self.end_waiting(key, why, w, cx);
            }
            doc.saved = start.draft.clone();
            doc.crlf = doc.saved.crlf;
            let text = doc.saved.text.clone();
            (doc.editor).update(cx, |state, cx| state.set_value(text, w, cx));
            self.changed(ix, w, cx);
        }
        let waiting = self.waiting_merges.remove(&key);
        let choice = waiting.and_then(|waiting| waiting.kept.choice);
        self.attach_merge(ix, Review::Git(Box::new(review)), start, w, cx);
        // More may have been typed while the texts were compared.
        let text = self.tabs[ix].doc().map(|doc| doc.text.clone());
        if let Some(merge) = self.git_merges.get_mut(&key) {
            merge.choice = choice;
            if let Some(text) = text.filter(|text| text.as_ref() != merge.model().result.raw()) {
                (merge.panes).edit(|model| model.edited(text.to_string(), false));
                merge.refresh(cx);
            }
        }
        cx.notify();
    }

    /// The text stays, unless it has nothing of its own.
    fn end_waiting(&mut self, key: u64, why: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(waiting) = self.waiting_merges.remove(&key) else {
            return;
        };
        let file = name(&waiting.kept.path);
        let mut text = format!("Cannot open the merge of {file} again. {why}");
        if let Some(ix) = self.waiting_doc(key) {
            if self.tabs[ix].dirty() {
                text.push_str(" Its result is an untitled text now.");
            } else {
                self.discard_tab(ix, w, cx);
            }
        }
        self.message("info", text, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use repository::{Repository, partial::merge::fixture};

    #[test]
    fn a_merge_goes_on_with_its_result() {
        let temp = tempfile::tempdir().unwrap();
        let root = workspace::canonicalize(temp.path()).unwrap();
        let path = root.join("notes.txt");
        fixture::seed(&root, &path, "merge");
        let kept = Kept {
            root: root.clone(),
            path: path.clone(),
            handled: vec![[true; 2], [false, true]],
            changed: true,
            choice: Some(Side::Incoming),
        };
        let text = serde_json::to_string(&kept).unwrap();
        assert_eq!(serde_json::from_str::<Kept>(&text).unwrap(), kept);

        let status = Repository::load(&root);
        let change = status.changes.iter().find(|change| change.conflict);
        let change = change.unwrap();
        let read = |kept: &Kept, text: Option<&str>| {
            read(kept, change.clone(), None, text, true).unwrap().1
        };
        let start = read(&kept, None);
        assert_eq!(start.model.handled, kept.handled);
        assert_eq!(start.draft.text.as_ref(), start.model.result.raw());
        let own = start.draft.text.replace("base one", "current one");
        let start = read(&kept, Some(&own));
        assert_eq!(start.model.result.raw(), own);
        assert_eq!(start.model.states, [State::One(1), State::Base]);
        assert_eq!(start.model.handled, kept.handled);
        // What is not changed is known from the draft.
        assert_ne!(start.draft.text.as_ref(), own);
        // Another version of the file has other places.
        let other = Kept {
            handled: vec![[true; 2]],
            ..kept
        };
        assert_eq!(read(&other, None).model.open_count(), 2);
    }
}
