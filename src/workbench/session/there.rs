//! The editors of a folder on another computer come back when its files are
//! here. Until then the window writes nothing, so nobody loses a draft.
use super::*;
use crate::{disk, remote};

/// How long the editors for files of this computer wait for an extension that
/// has other ones.
const PATIENCE: Duration = Duration::from_secs(10);

pub(in crate::workbench) struct Earlier {
    pub store: Store,
    editors: Editors,
    /// Their files, while some editors still wait for their shells.
    files: Option<Vec<disk::Loaded>>,
}

impl Earlier {
    /// The numbers of the shells in editors, here and over there.
    pub fn shells(&self) -> impl Iterator<Item = (u64, Option<u64>)> {
        let entries = self.editors.entries();
        entries.filter_map(|entry| Some((entry.terminal?, entry.process)))
    }
}

impl Editors {
    /// The tabs in all windows.
    fn entries(&self) -> impl Iterator<Item = &Entry> {
        let others = self.windows.iter().flat_map(|window| &window.editors.panes);
        self.panes.iter().chain(others).flatten()
    }

    fn entries_mut(&mut self) -> impl Iterator<Item = &mut Entry> {
        let others = self.windows.iter_mut();
        let others = others.flat_map(|window| &mut window.editors.panes);
        self.panes.iter_mut().chain(others).flatten()
    }
}

/// The files that these editors need, and how much of them. A picture is read
/// by its viewer.
fn needed(editors: &Editors) -> BTreeMap<PathBuf, u64> {
    let mut all = BTreeMap::new();
    for entry in editors.entries() {
        if let Some(path) = entry.path.as_ref().filter(|path| remote::is(path)) {
            // Players and extensions read their files themselves.
            let kept = entry.custom.as_ref().is_some_and(|page| page.bytes);
            let bytes = match kept || entry.image.is_some() {
                true => 0,
                false => document::MOST as u64,
            };
            let most = all.entry(path.clone()).or_default();
            *most = bytes.max(*most);
        }
    }
    all
}

/// How a tab that is open already goes together with a draft of its file.
#[derive(Debug, PartialEq)]
enum Meet {
    /// The draft takes its place.
    Give,
    /// Both have changes. The draft gets a tab without a file.
    Both,
}

fn meet(entry: &mut Entry, changed: Option<bool>) -> Option<Meet> {
    entry.draft.as_ref()?;
    let changed = changed?;
    if changed {
        entry.path = None;
        entry.compared = None;
    }
    Some(if changed { Meet::Both } else { Meet::Give })
}

impl Workbench {
    /// Whether some of these files come from an extension, while the window has
    /// other folders on a disk.
    pub(super) fn awaits_files_of(&self, editors: &Editors) -> bool {
        self.workspace.project.has_provided() && !needed(editors).is_empty()
    }

    pub(super) fn restore_later(
        &mut self,
        store: Store,
        editors: Editors,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let waits = !needed(&editors).is_empty();
        self.distant.earlier = Some(Earlier {
            store,
            editors,
            files: None,
        });
        if !waits {
            return self.restored_there(vec![], w, cx);
        }
        if self.is_off_disk() {
            return;
        }
        cx.spawn_in(w, async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update_here(cx, |app, w, cx| app.restore_anyway(w, cx));
        })
        .detach();
    }

    /// Nobody has told about the files of the extension yet. Their editors say
    /// so, and get them later.
    fn restore_anyway(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(earlier) = &self.distant.earlier else {
            return;
        };
        let files = needed(&earlier.editors).into_iter();
        let files: Vec<_> = files
            .map(|(path, limit)| cx.background_spawn(disk::load(path, limit)))
            .collect();
        cx.spawn_in(w, async move |this, cx| {
            let mut all = vec![];
            for file in files {
                all.push(file.await);
            }
            let _ = this.update_here(cx, |app, w, cx| app.restored_there(all, w, cx));
        })
        .detach();
    }

    /// The window has reached its computer.
    pub(in crate::workbench) fn restore_there(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(earlier) = &self.distant.earlier else {
            return;
        };
        let files = needed(&earlier.editors);
        let paths: Vec<_> = files.keys().cloned().collect();
        let files = files
            .into_iter()
            .map(|(path, limit)| cx.background_spawn(disk::load(path, limit)));
        let files: Vec<_> = files.collect();
        cx.spawn_in(w, async move |this, cx| {
            let mut all = vec![];
            for file in files {
                all.push(file.await);
            }
            let _ = this.update_here(cx, |app, w, cx| {
                // Otherwise the next connection tries again.
                let here = |path: &PathBuf| app.reach_of(path) == distant::Reach::Here;
                if paths.iter().all(here) {
                    app.restored_there(all, w, cx);
                }
            });
        })
        .detach();
    }

    /// The shells have come back, or nobody can tell about them.
    pub(in crate::workbench) fn restore_with_shells(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let earlier = self.distant.earlier.as_mut();
        if let Some(files) = earlier.and_then(|earlier| earlier.files.take()) {
            self.restore_all_there(files, w, cx);
        }
        self.place_shells();
    }

    fn restored_there(&mut self, files: Vec<disk::Loaded>, w: &mut Window, cx: &mut Context<Self>) {
        let waits = self.awaits_shells();
        if let Some(earlier) = &mut self.distant.earlier
            && waits
            && earlier.shells().next().is_some()
        {
            earlier.files = Some(files);
            return;
        }
        self.restore_all_there(files, w, cx);
        self.place_shells();
    }

    fn restore_all_there(
        &mut self,
        files: Vec<disk::Loaded>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut earlier) = self.distant.earlier.take() else {
            return;
        };
        // The user can have opened some files meanwhile.
        let mut closing = vec![];
        for entry in earlier.editors.entries_mut() {
            let open = entry.path.as_deref().and_then(|path| self.index(path));
            let changed = open.map(|ix| self.tabs[ix].dirty());
            if meet(entry, changed) == Some(Meet::Give) {
                closing.extend(open);
            }
        }
        self.remove_tabs(closing, &[], true, w, cx);
        let active = self.tabs.get(self.active).map(Tab::tab_id);
        let kept = match self.tabs.is_empty() {
            true => vec![],
            false => self.groups.clear(),
        };
        self.awaited.wait_for_drafts();
        // An editor would bring the groups in front of the panel.
        let maximized = std::mem::take(&mut self.panel_placement.maximized);
        disk::with_all(files, || self.restore_editors(earlier.editors, kept, w, cx));
        self.recall_drafts(w, cx);
        self.panel_placement.maximized = maximized;
        let active = active.and_then(|id| self.tabs.iter().position(|tab| tab.tab_id() == id));
        if let Some(ix) = active {
            self.activate(ix, w, cx);
        }
        self.attach_session(earlier.store, cx);
        if self.host.is_some() {
            self.ask_for_notebooks(cx);
            self.recover_custom(cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_never_gives_way() {
        let path = remote::path("test+box", "/work/a.txt").unwrap();
        let draft: Draft = serde_json::from_value(json!({"original": "a", "text": "b"})).unwrap();
        let entry = Entry {
            path: Some(path.clone()),
            draft: Some(draft),
            ..Default::default()
        };
        let met = |changed| {
            let mut entry = entry.clone();
            (meet(&mut entry, changed), entry.path)
        };
        assert_eq!(met(None), (None, Some(path.clone())));
        assert_eq!(met(Some(false)), (Some(Meet::Give), Some(path.clone())));
        assert_eq!(met(Some(true)), (Some(Meet::Both), None));
        let mut saved = Entry {
            draft: None,
            ..entry.clone()
        };
        assert_eq!(meet(&mut saved, Some(true)), None);
        assert_eq!(saved.path, Some(path));
    }

    #[test]
    fn the_session_of_another_computer_survives_the_file() {
        let path = remote::path("test+box", "/work/a b.txt").unwrap();
        let mut state = super::super::tests::dirty_snapshot();
        state.place = Some("test+box".into());
        state.panes[0][0].path = Some(path.clone());
        let local = Entry {
            path: Some(PathBuf::from("/here.txt")),
            ..Default::default()
        };
        state.panes[1].push(local);
        let text = serde_json::to_string(&state).unwrap();
        let read: Snapshot = serde_json::from_str(&text).unwrap();
        assert!(read == state);
        let files = BTreeMap::from([(path, document::MOST as u64)]);
        assert_eq!(needed(&read.editors()), files);
    }
}
