//! The original launch owns its completion. Track real views, never tab indices,
//! the active editor, a later window, or every tab in a restored session.
use super::*;
use crate::cli::{StartupEditor, wait::Reply};
use std::collections::BTreeSet;

#[derive(Default)]
struct Files {
    pending: BTreeSet<PathBuf>,
    open: BTreeSet<PathBuf>,
    ids: BTreeSet<String>,
}

impl Files {
    fn update<'a>(&mut self, tabs: impl Iterator<Item = (String, &'a Path)>) -> bool {
        let mut open = BTreeSet::new();
        let mut ids = BTreeSet::new();
        for (id, path) in tabs {
            // Paths cover linked splits and switching editor types. A stable
            // view ID follows a rename or Save As without watching a new file
            // that later reuses the old name.
            if self.pending.remove(path)
                || self.open.contains(path)
                || self.ids.contains(&id)
                || open.contains(path)
            {
                open.insert(path.to_owned());
                ids.insert(id);
            }
        }
        self.open = open;
        self.ids = ids;
        self.pending.is_empty() && self.open.is_empty()
    }
}

enum Target {
    Window,
    Files(Files),
    Diff(Option<String>),
    Merge {
        editor: Option<u64>,
        published: bool,
    },
}

impl Target {
    fn new(editors: &[StartupEditor]) -> Self {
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

    fn ready(&self) -> bool {
        match self {
            Self::Window => true,
            Self::Files(files) => files.pending.is_empty(),
            Self::Diff(id) => id.is_some(),
            Self::Merge { published, .. } => *published,
        }
    }

    fn closed(&mut self, tabs: &[Tab]) -> bool {
        match self {
            Self::Window | Self::Diff(None) | Self::Merge { .. } => false,
            Self::Diff(Some(id)) => !tabs.iter().any(|tab| tab.tab_id() == *id),
            Self::Files(files) => files.update(tabs.iter().filter_map(|tab| {
                let path = match tab {
                    Tab::Doc(doc) if doc.preloaded => None,
                    Tab::Notebook(book) => book.path.as_deref(),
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
}

impl Wait {
    pub(super) fn new(editors: &[StartupEditor], reply: Reply) -> Self {
        Self {
            target: Target::new(editors),
            reply,
        }
    }
    pub(super) fn diff_opened(&mut self, tab: &Tab) {
        if let Target::Diff(id) = &mut self.target {
            *id = Some(tab.tab_id());
        }
    }
    pub(super) fn merge_opened(&mut self, key: u64) {
        if let Target::Merge { editor, .. } = &mut self.target {
            *editor = Some(key);
        }
    }
    fn needs_provider(&self) -> bool {
        matches!(&self.target,Target::Files(files) if !files.pending.is_empty())
    }
}

impl Workbench {
    // A merge-tool caller must only receive success after an explicit,
    // successful publish. Save As, Abort, tab and window close all cancel.
    pub(super) fn complete_cli_merge(&mut self, key: u64) {
        if let Some(Wait {
            target:
                Target::Merge {
                    editor: Some(id),
                    published,
                },
            ..
        }) = &mut self.cli_wait
            && key == *id
        {
            *published = true;
        }
    }

    pub(super) fn sync_cli_wait(&mut self) {
        if let Some(Wait {
            target: Target::Merge {
                editor: Some(id), ..
            },
            ..
        }) = &self.cli_wait
            && !self.git_merges.contains_key(id)
        {
            self.finish_cli_wait();
            return;
        }
        if self
            .cli_wait
            .as_mut()
            .is_some_and(|w| w.target.closed(&self.tabs))
        {
            self.finish_cli_wait();
        }
    }

    pub(super) fn finish_cli_wait(&mut self) {
        if let Some(wait) = self.cli_wait.take() {
            if wait.target.ready() {
                wait.reply.complete();
            } else if matches!(wait.target, Target::Merge { .. }) {
                wait.reply.cancel_merge();
            }
        }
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
