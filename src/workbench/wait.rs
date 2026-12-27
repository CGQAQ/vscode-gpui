//! The original launch owns its completion. Track real views, never tab indices,
//! the active editor, a later window, or every tab in a restored session.
use super::*;
use crate::cli::{StartupEditor, wait::Reply};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Files {
    pending: BTreeSet<PathBuf>,
    open: BTreeSet<PathBuf>,
    ids: BTreeMap<String, PathBuf>,
}

impl Files {
    fn update<'a>(&mut self, tabs: impl Iterator<Item = (String, &'a Path)>) -> bool {
        let tabs: Vec<_> = tabs.collect();
        // A workspace edit may rename the target and reuse its old path
        // within the same snapshot. Resolve stable IDs before paths. Keep a
        // path fallback for editor-type changes where the ID disappears.
        let moved: BTreeSet<_> = tabs
            .iter()
            .filter_map(|(id, path)| {
                let old = self.ids.get(id)?.as_path();
                (old != *path).then_some(old)
            })
            .collect();
        let open: BTreeSet<_> = tabs
            .iter()
            .filter(|(id, path)| {
                self.pending.contains(*path)
                    || self.ids.contains_key(id)
                    || (self.open.contains(*path) && !moved.contains(path))
            })
            .map(|(_, path)| path.to_path_buf())
            .collect();
        // Include every sibling, even one preceding the renamed editor.
        let mut ids = BTreeMap::new();
        for (id, path) in tabs {
            if open.contains(path) {
                self.pending.remove(path);
                ids.insert(id, path.to_owned());
            }
        }
        self.open = open;
        self.ids = ids;
        self.pending.is_empty() && self.open.is_empty()
    }
}

pub(super) enum Target {
    Window,
    Files(Files),
    Diff(Option<String>),
    Merge {
        editor: Option<u64>,
        published: bool,
    },
}

impl Target {
    pub(super) fn new(editors: &[StartupEditor]) -> Self {
        match editors {
            [] => Self::Window,
            [StartupEditor::Diff(..)] => Self::Diff(None),
            [StartupEditor::Merge(..)] => Self::Merge {
                editor: None,
                published: false,
            },
            _ => Self::Files(Files {
                pending: editors.iter().map(|e| e.path().to_owned()).collect(),
                ..Default::default()
            }),
        }
    }

    /// One file, which opens in a moment.
    pub(super) fn file(path: PathBuf) -> Self {
        Self::Files(Files {
            pending: BTreeSet::from([path]),
            ..Default::default()
        })
    }

    pub(super) fn has(&self, path: &Path) -> bool {
        matches!(self, Self::Files(files) if files.pending.contains(path) || files.open.contains(path))
    }

    pub(super) fn ready(&self) -> bool {
        match self {
            Self::Window => true,
            Self::Files(files) => files.pending.is_empty(),
            Self::Diff(id) => id.is_some(),
            Self::Merge { published, .. } => *published,
        }
    }

    pub(super) fn closed(&mut self, tabs: &[Tab]) -> bool {
        match self {
            Self::Window | Self::Diff(None) | Self::Merge { .. } => false,
            Self::Diff(Some(id)) => !tabs.iter().any(|tab| tab.tab_id() == *id),
            Self::Files(files) => files.update(tabs.iter().filter_map(|tab| {
                let path = match tab {
                    Tab::Doc(doc) if doc.preloaded => None,
                    Tab::Notebook(book) | Tab::Twin(book) => book.path.as_deref(),
                    Tab::Search(page) => page.path(),
                    _ => tab.path(),
                }?;
                Some((tab.tab_id(), path))
            })),
        }
    }
}

pub(super) struct Wait {
    target: Target,
    reply: Reply,
    /// The files of a comparison, or the result of a merge.
    about: Vec<PathBuf>,
}

impl Wait {
    pub(super) fn new(editors: &[StartupEditor], reply: Reply) -> Self {
        let about = match editors {
            [StartupEditor::Diff(left, right)] => vec![left.clone(), right.clone()],
            [StartupEditor::Merge(paths)] => vec![paths.result.clone()],
            _ => vec![],
        };
        Self {
            target: Target::new(editors),
            reply,
            about,
        }
    }

    fn is_about(&self, files: &[&Path]) -> bool {
        self.about
            .iter()
            .map(PathBuf::as_path)
            .eq(files.iter().copied())
    }

    fn needs_provider(&self) -> bool {
        // Another computer can take its time.
        let here = |path: &PathBuf| !crate::remote::is(path);
        matches!(&self.target,Target::Files(files) if files.pending.iter().any(here))
    }

    fn is_over(&mut self, tabs: &[Tab], merges: impl Fn(u64) -> bool) -> bool {
        match &self.target {
            Target::Merge {
                editor: Some(id), ..
            } => !merges(*id),
            _ => self.target.closed(tabs),
        }
    }

    fn finish(self) {
        if self.target.ready() {
            self.reply.complete();
        } else if matches!(self.target, Target::Merge { .. }) {
            self.reply.cancel_merge();
        }
    }
}

impl Workbench {
    /// Someone waits for these editors, which open in a moment.
    pub(super) fn wait_for(&mut self, editors: &[StartupEditor], reply: Option<Reply>) {
        let wait = reply.map(|reply| Wait::new(editors, reply));
        match wait {
            // Such a program doesn't wait for a window.
            Some(wait) if wait.reply.is_there() => {
                self.waits_there
                    .extend((!editors.is_empty()).then_some(wait));
            }
            wait => self.cli_wait = wait,
        }
    }

    fn waits(&mut self) -> impl Iterator<Item = &mut Wait> {
        self.cli_wait.iter_mut().chain(&mut self.waits_there)
    }

    /// The comparison of these files has a tab now.
    pub(super) fn comparison_opened(&mut self, ix: usize, files: [&Path; 2]) {
        let tab = self.tabs[ix].tab_id();
        for wait in self.waits().filter(|wait| wait.is_about(&files)) {
            if let Target::Diff(id) = &mut wait.target {
                *id = Some(tab.clone());
            }
        }
    }

    /// The merge for this file has an editor now.
    pub(super) fn merge_opened(&mut self, key: u64, result: &Path) {
        for wait in self.waits().filter(|wait| wait.is_about(&[result])) {
            if let Target::Merge { editor, .. } = &mut wait.target {
                *editor = Some(key);
            }
        }
    }

    /// A comparison or a merge of these files doesn't open.
    pub(super) fn wait_failed(&mut self, files: &[&Path]) {
        self.cli_wait.take_if(|wait| wait.is_about(files));
        self.waits_there.retain(|wait| !wait.is_about(files));
    }

    /// A file of another computer doesn't open. Nobody has to wait for it.
    pub(super) fn file_failed(&mut self, path: &Path) {
        let waits = |wait: &mut Wait| matches!(&wait.target, Target::Files(files) if files.pending.contains(path));
        self.cli_wait.take_if(waits);
        for wait in &mut self.waits_there {
            if let Target::Files(files) = &mut wait.target {
                files.pending.remove(path);
            }
        }
        self.sync_cli_wait();
    }

    // A merge-tool caller must only receive success after an explicit,
    // successful publish. Save As, Abort, tab and window close all cancel.
    pub(super) fn complete_cli_merge(&mut self, key: u64) {
        for wait in self.waits() {
            if let Target::Merge {
                editor: Some(id),
                published,
            } = &mut wait.target
                && key == *id
            {
                *published = true;
            }
        }
    }

    pub(super) fn sync_cli_wait(&mut self) {
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        self.routes.sync(&self.tabs);
        self.git_helpers.sync(&self.tabs);
        let (tabs, merges) = (&self.tabs, |id| self.git_merges.contains_key(&id));
        let over = |wait: &mut Wait| wait.is_over(tabs, merges);
        let own = self.cli_wait.take_if(over);
        let there = self.waits_there.extract_if(.., over);
        own.into_iter().chain(there).for_each(Wait::finish);
    }

    pub(super) fn finish_cli_wait(&mut self) {
        let there = self.waits_there.drain(..);
        self.cli_wait
            .take()
            .into_iter()
            .chain(there)
            .for_each(Wait::finish);
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        self.routes.finish();
    }

    pub(super) fn await_cli_providers(&mut self, cx: &mut Context<Self>) {
        self.sync_cli_wait();
        if !self.cli_wait.as_ref().is_some_and(Wait::needs_provider) {
            return;
        }
        // Non-text files can be resolved asynchronously by a custom editor.
        // There is no tab on cancellation or provider failure. Bound only the
        // initial resolution, never how long editing or a Save dialog takes.
        cx.spawn(async |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(60))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.cli_wait.as_ref().is_some_and(Wait::needs_provider) {
                    app.cli_wait = None;
                    app.message(
                        "warn",
                        "An editor did not open in time. The waiting command returned an error.",
                        cx,
                    );
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_splits_renames_duplicate_arguments_and_independent_reopening() {
        let a = Path::new("a");
        let b = Path::new("b");
        let c = Path::new("renamed");
        let mut files = Files {
            pending: [a, a, b].map(Path::to_owned).into_iter().collect(),
            ..Default::default()
        };
        let mut step = |tabs: &[(&str, &Path)]| {
            files.update(tabs.iter().map(|(id, path)| (id.to_string(), *path)))
        };
        assert!(!step(&[("restored", c)]));
        assert!(!step(&[("first", a)]));
        assert!(!step(&[("second", b), ("first", a), ("split", a)]));
        assert!(!step(&[("second", b), ("split", a)]));
        assert!(!step(&[("second", b)]));
        assert!(!step(&[("reopened", a), ("second", c)]));
        assert!(step(&[("reopened", a), ("different", b)]));
    }

    #[test]
    fn rename_and_reuse_in_one_snapshot_tracks_only_the_renamed_model() {
        let old = Path::new("old");
        let new = Path::new("new");
        for reversed in [false, true] {
            let mut files = Files {
                pending: BTreeSet::from([old.to_owned()]),
                ..Default::default()
            };
            assert!(!files.update([("owner".into(), old)].into_iter()));
            let mut moved = [
                ("replacement".into(), old),
                ("sibling".into(), new),
                ("owner".into(), new),
            ];
            if reversed {
                moved.reverse();
            }
            assert!(!files.update(moved.into_iter()));
            assert!(
                !files.update([("replacement".into(), old), ("sibling".into(), new)].into_iter())
            );
            assert!(files.update([("replacement".into(), old)].into_iter()));
        }
    }

    #[test]
    fn an_empty_window_does_not_release_a_pending_comparison_or_a_folder_wait() {
        let mut folder = Target::new(&[]);
        assert!(folder.ready() && !folder.closed(&[]));
        let mut diff = Target::new(&[StartupEditor::Diff("a".into(), "b".into())]);
        assert!(!diff.ready() && !diff.closed(&[]));
        let mut opened = Target::Diff(Some("diff:6".into()));
        assert!(opened.ready() && opened.closed(&[]));
        let mut draft = Target::Merge {
            editor: Some(12),
            published: false,
        };
        assert!(!draft.ready() && !draft.closed(&[]));
        let committed = Target::Merge {
            editor: Some(12),
            published: true,
        };
        assert!(committed.ready());
        let mut file = Target::new(&[PathBuf::from("test").into()]);
        assert!(!file.ready() && !file.closed(&[]));
    }
}
