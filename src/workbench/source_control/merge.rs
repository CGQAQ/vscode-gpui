//! Merge inputs are immutable file or index snapshots. The editable result is a
//! regular, untitled GPUI document, so typing, undo and cancellation have
//! no effects on the conflicted file until completion is confirmed.
mod complete;
mod local;
mod rename;
mod view;
use super::*;
use repository::partial::merge::{MergeReview, Resolution, Side, markers};
use std::sync::Arc;

pub(in crate::workbench) const OPEN: &str = "git.openMergeEditor";
pub(in crate::workbench) const ACCEPT: &str = "mergeEditor.acceptMerge";
pub(in crate::workbench) const ABORT: &str = "mergeEditor.abort";
pub(in crate::workbench) const KEEP: &str = "mergeEditor.keepFile";
pub(in crate::workbench) const DELETE: &str = "mergeEditor.acceptDeletion";
pub(in crate::workbench) const CURRENT_MODE: &str = "mergeEditor.useCurrentMode";
pub(in crate::workbench) const INCOMING_MODE: &str = "mergeEditor.useIncomingMode";
pub(in crate::workbench) const CURRENT: &str = "merge-conflict.accept.current";
pub(in crate::workbench) const INCOMING: &str = "merge-conflict.accept.incoming";
pub(in crate::workbench) const BOTH: &str = "merge-conflict.accept.both";
pub(in crate::workbench) const NEXT: &str = "merge-conflict.next";
pub(in crate::workbench) const PREVIOUS: &str = "merge-conflict.previous";
pub(in crate::workbench) const INPUTS: &str = "mergeEditor.showInputs";
pub(in crate::workbench) const BASE_CURRENT: &str = "mergeEditor.compareCurrentWithBase";
pub(in crate::workbench) const BASE_INCOMING: &str = "mergeEditor.compareIncomingWithBase";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(
        id,
        OPEN | ACCEPT
            | ABORT
            | KEEP
            | DELETE
            | CURRENT_MODE
            | INCOMING_MODE
            | CURRENT
            | INCOMING
            | BOTH
            | NEXT
            | PREVIOUS
            | INPUTS
            | BASE_CURRENT
            | BASE_INCOMING
    )
}

type Pane = (&'static str, &'static str, diff::Prepared);

fn panes(base: Option<String>, current: String, incoming: String) -> Vec<Pane> {
    named_panes(base, current, incoming, "Current", "Incoming")
}

fn named_panes(
    base: Option<String>,
    current: String,
    incoming: String,
    left: &'static str,
    right: &'static str,
) -> Vec<Pane> {
    let mut views = vec![(
        left,
        right,
        diff::Prepared::new(current.clone(), incoming.clone()),
    )];
    if let Some(base) = base {
        views.push(("Base", left, diff::Prepared::new(base.clone(), current)));
        views.push(("Base", right, diff::Prepared::new(base, incoming)));
    }
    views
}

enum Review {
    Git(Box<MergeReview>),
    Local(Box<local::Local>),
}

impl Review {
    fn git(&self) -> Option<&MergeReview> {
        match self {
            Self::Git(review) => Some(review),
            Self::Local(_) => None,
        }
    }

    fn path(&self) -> &Path {
        match self {
            Self::Git(review) => review.path(),
            Self::Local(review) => review.path(),
        }
    }
    fn marker_size(&self) -> usize {
        match self {
            Self::Git(review) => review.marker_size,
            Self::Local(_) => 7,
        }
    }
}

pub(in crate::workbench) struct MergeEditor {
    review: Arc<Review>,
    choice: Option<Side>,
    panes: Vec<diff::DiffEditor>,
    pane: usize,
    conflicts: anyhow::Result<Vec<markers::Conflict>>,
}

impl MergeEditor {
    pub(super) fn in_project(&self, project: &workspace::Project) -> bool {
        match self.review.as_ref() {
            Review::Local(_) => true,
            Review::Git(review) => project
                .folders
                .iter()
                .any(|folder| folder.path == review.root()),
        }
    }

    pub(in crate::workbench) fn is_local(&self) -> bool {
        matches!(self.review.as_ref(), Review::Local(_))
    }

    pub(in crate::workbench) fn changed(&mut self, text: &str) {
        self.conflicts = markers::parse(text, self.review.marker_size());
        if self.deleting() {
            self.choice = None;
        }
    }

    fn deleting(&self) -> bool {
        self.review
            .git()
            .is_some_and(|git| git.resolve(self.choice) == Some(Resolution::Delete))
    }

    fn ready(&self) -> bool {
        self.deleting()
            || (self
                .review
                .git()
                .is_none_or(|git| git.resolve(self.choice).is_some())
                && self.conflicts.as_ref().is_ok_and(Vec::is_empty))
    }

    fn at(&self, cursor: usize) -> Option<&markers::Conflict> {
        self.conflicts
            .as_ref()
            .ok()?
            .iter()
            .find(|b| b.full.contains(&cursor))
    }
}

impl Workbench {
    pub(in crate::workbench) fn merge_for(&self, doc: &Document) -> Option<&MergeEditor> {
        if doc.path.is_some() {
            return None;
        }
        self.git_merges.get(&doc.editor.entity_id().as_u64())
    }

    pub(in crate::workbench) fn active_merge(&self) -> Option<&MergeEditor> {
        self.merge_for(self.tabs.get(self.active)?.doc()?)
    }

    pub(in crate::workbench) fn merge_available(&self, id: &str) -> bool {
        if !handles(id) {
            return true;
        }
        if id == OPEN {
            return !self.active_merge().is_some_and(MergeEditor::is_local)
                && self.git.changes.iter().any(|c| c.conflict);
        }
        self.active_merge().is_some_and(|m| match id {
            BASE_CURRENT | BASE_INCOMING => m.panes.len() == 3,
            ACCEPT => m.ready(),
            KEEP | DELETE => m.review.git().is_some_and(|git| git.deleted().is_some()),
            CURRENT_MODE | INCOMING_MODE => m
                .review
                .git()
                .is_some_and(|git| git.deleted().is_none() && git.needs_choice()),
            CURRENT | INCOMING | BOTH | NEXT | PREVIOUS => {
                m.conflicts.as_ref().is_ok_and(|v| !v.is_empty())
            }
            _ => true,
        })
    }

    pub(super) fn open_merge(&mut self, change: Change, w: &mut Window, cx: &mut Context<Self>) {
        if self.git_update.is_some()
            || self.git_commit.running
            || !self.require_trust(cx)
            || !self.git.changes.contains(&change)
            || !change.conflict
        {
            return;
        }
        let rename = self.git.rename_for(&change).cloned();
        if let Some(group) = rename.as_ref().filter(|g| g.both()) {
            return self.review_rename(group.clone(), w, cx);
        }
        if let Some(ix) = self.tabs.iter().position(|t| {
            t.doc()
                .and_then(|d| self.merge_for(d))
                .is_some_and(|m| m.review.path() == change.path)
        }) {
            self.activate(ix, w, cx);
            return;
        }
        let root = self.git_root().to_owned();
        let load = cx.background_spawn(async move {
            let review = MergeReview::open_file(&change, &root, rename)?;
            let [base, current, incoming] = review.inputs()?;
            let label = |side| match (side, review.side(side)) {
                (Side::Current, Resolution::Delete) => "Current · Deleted",
                (Side::Incoming, Resolution::Delete) => "Incoming · Deleted",
                (Side::Current, Resolution::Keep { executable: true }) => "Current · 100755",
                (Side::Incoming, Resolution::Keep { executable: true }) => "Incoming · 100755",
                (Side::Current, _) => "Current · 100644",
                (Side::Incoming, _) => "Incoming · 100644",
            };
            let (current, incoming) = (current.unwrap_or_default(), incoming.unwrap_or_default());
            let views = named_panes(
                base,
                current,
                incoming,
                label(Side::Current),
                label(Side::Incoming),
            );
            anyhow::Ok((review, views))
        });
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let result = load.await;
            let _ = this.update_in(cx, |app, w, cx| {
                if !app.require_trust(cx) {
                    return;
                }
                let (review, panes) = match result {
                    Ok(pair) => pair,
                    Err(e) => {
                        return app.message("warn", format!("Cannot open Merge Editor. {e}"), cx);
                    }
                };
                if app.git_root() != review.root()
                    || app.git_update.is_some()
                    || app.git_commit.running
                {
                    return;
                }
                let saved = document::FileContents::from_disk(
                    review.original().to_owned(),
                    document::Encoding::Utf8,
                    None,
                );
                app.show_merge(Review::Git(Box::new(review)), panes, saved, w, cx);
            });
        }));
    }

    pub(in crate::workbench) fn open_cli_merge(
        &mut self,
        paths: crate::cli::MergePaths,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Independent of Git diff cancellation and provider startup.
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_spawn(async move { local::Local::open(paths) })
                .await;
            let _ = this.update_in(cx, |app, w, cx| match result {
                Ok((review, views, draft)) => {
                    app.show_merge(Review::Local(Box::new(review)), views, draft, w, cx)
                }
                Err(error) => {
                    app.cli_wait = None;
                    app.message("error", format!("Cannot open --merge. {error:#}"), cx);
                }
            });
        })
        .detach();
    }

    fn show_merge(
        &mut self,
        review: Review,
        panes: Vec<Pane>,
        saved: document::FileContents,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let local = matches!(review, Review::Local(_));
        if !self.merge_target_ready(&review, cx) {
            if local {
                self.cli_wait = None;
            }
            return;
        }
        let panes = panes
            .into_iter()
            .map(|(left, right, prepared)| {
                let mut diff =
                    diff::DiffEditor::new(String::new(), String::new(), String::new(), prepared);
                diff.merge_labels = Some((left, right));
                diff
            })
            .collect();
        let conflicts = markers::parse(&saved.text, review.marker_size());
        let first = conflicts
            .as_ref()
            .ok()
            .and_then(|list| list.first())
            .map(|b| b.full.start);
        self.untitled += 1;
        let ix = self.add_doc(None, saved, w, cx);
        let doc = self.tabs[ix].doc_mut().unwrap();
        doc.title = format!("Merge Result · {}", name(review.path()));
        let editor = doc.editor.clone();
        let lang = document::language(review.path()).to_owned();
        self.git_merges.insert(
            editor.entity_id().as_u64(),
            MergeEditor {
                review: Arc::new(review),
                choice: None,
                panes,
                pane: 0,
                conflicts,
            },
        );
        self.set_mode(ix, lang, false, cx);
        self.activate(ix, w, cx);
        if let Some(offset) = first {
            editor.update(cx, |s, cx| s.set_selected_range(offset..offset, cx));
        }
        if local && let Some(wait) = &mut self.cli_wait {
            wait.merge_opened(editor.entity_id().as_u64());
        }
    }

    pub(in crate::workbench) fn merge_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == OPEN {
            if self.active_merge().is_some_and(MergeEditor::is_local) {
                return;
            }
            let conflicts = self.git.changes.iter().filter(|c| c.conflict);
            let active = self
                .active_path()
                .or_else(|| self.active_merge().map(|m| m.review.path()));
            let selected = conflicts
                .clone()
                .find(|c| Some(c.path.as_path()) == active)
                .or_else(|| {
                    let mut groups = conflicts.filter(|c| self.git.visible_change(c));
                    let first = groups.next()?;
                    groups.next().is_none().then_some(first)
                });
            if let Some(change) = selected.cloned() {
                self.open_merge(change, w, cx);
            } else {
                self.show_side(Sidebar::Git, w, cx);
                self.message("info", "Select a conflicted file in Source Control.", cx);
            }
            return;
        }
        let Some(merge) = self.active_merge() else {
            return;
        };
        let ix = self.active;
        let doc = self.tabs[ix].doc().unwrap();
        let editor = doc.editor.clone();
        let key = editor.entity_id().as_u64();
        if matches!(id, KEEP | DELETE | CURRENT_MODE | INCOMING_MODE) {
            let Some(git) = merge.review.git() else {
                return;
            };
            if self.git_update.is_some() || !self.merge_available(id) {
                return;
            }
            if id == DELETE && doc.dirty() {
                return self.message(
                    "warn",
                    "Undo or save the draft elsewhere before choosing deletion.",
                    cx,
                );
            }
            let choice = match id {
                DELETE => git.deleted(),
                KEEP if git.deleted() == Some(Side::Current) => Some(Side::Incoming),
                KEEP | CURRENT_MODE => Some(Side::Current),
                _ => Some(Side::Incoming),
            };
            self.git_merges.get_mut(&key).unwrap().choice = choice;
            cx.notify();
            return;
        }
        if matches!(id, ACCEPT | ABORT) {
            return self.finish_merge(id == ABORT, w, cx);
        }
        if matches!(id, INPUTS | BASE_CURRENT | BASE_INCOMING) {
            let pane = match id {
                BASE_CURRENT => 1,
                BASE_INCOMING => 2,
                _ => 0,
            };
            if pane < merge.panes.len() {
                self.git_merges.get_mut(&key).unwrap().pane = pane;
                cx.notify();
            }
            return;
        }
        let state = editor.read(cx);
        if state.is_composing() || state.value() != doc.text || !state.is_editable() {
            return;
        }
        let cursor = state.selected_range().start;
        let blocks = match &merge.conflicts {
            Ok(list) if !list.is_empty() => list,
            Ok(_) => return self.message("info", "No remaining conflict markers.", cx),
            Err(e) => return self.message("warn", e.to_string(), cx),
        };
        if id == NEXT || id == PREVIOUS {
            let block = if id == NEXT {
                blocks
                    .iter()
                    .find(|c| c.full.start > cursor)
                    .unwrap_or(&blocks[0])
            } else {
                blocks
                    .iter()
                    .rev()
                    .find(|c| c.full.start < cursor)
                    .unwrap_or(blocks.last().unwrap())
            };
            let start = block.full.start;
            editor.update(cx, |s, cx| s.set_selected_range(start..start, cx));
        } else {
            let Some(block) = merge.at(cursor) else {
                return self.message(
                    "info",
                    "Place the cursor inside a conflict or press F7.",
                    cx,
                );
            };
            let next = match merge.review.as_ref() {
                Review::Local(review) => {
                    review.accept(block, &doc.text, id != INCOMING, id != CURRENT)
                }
                Review::Git(_) => block.apply(&doc.text, id != INCOMING, id != CURRENT),
            };
            let offset = block.full.start.min(next.len());
            let target = markers::parse(&next, merge.review.marker_size())
                .ok()
                .and_then(|remaining| {
                    remaining
                        .iter()
                        .find(|b| b.full.start >= offset)
                        .or_else(|| remaining.first())
                        .map(|b| b.full.start)
                })
                .unwrap_or(offset);
            let edits = document::Tracked::between(&doc.text, &next);
            let (ranges, keep) = (vec![(target..target, false)], tracked::Keep::Reveal);
            self.edit_text(&editor, &edits, &next, ranges, keep, w, cx);
            self.changed(ix, w, cx);
        }
        self.focus_editor(w, cx);
        cx.notify();
    }
}
