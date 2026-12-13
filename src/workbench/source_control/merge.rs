//! Merge inputs are immutable index snapshots. The editable result is a
//! regular, untitled GPUI document, so typing, undo and cancellation have
//! no effects on the conflicted file until completion is confirmed.
mod complete;
mod view;
use super::*;
use repository::partial::merge::{MergeReview, markers};
use std::sync::Arc;

pub(in crate::workbench) const OPEN: &str = "git.openMergeEditor";
pub(in crate::workbench) const ACCEPT: &str = "mergeEditor.acceptMerge";
pub(in crate::workbench) const ABORT: &str = "mergeEditor.abort";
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

pub(in crate::workbench) struct MergeEditor {
    review: Arc<MergeReview>,
    panes: Vec<diff::DiffEditor>,
    pane: usize,
    conflicts: anyhow::Result<Vec<markers::Conflict>>,
}

impl MergeEditor {
    pub(super) fn in_project(&self, project: &workspace::Project) -> bool {
        project
            .folders
            .iter()
            .any(|folder| folder.path == self.review.root())
    }

    pub(in crate::workbench) fn changed(&mut self, text: &str) {
        self.conflicts = markers::parse(text, self.review.marker_size);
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
            return self.git.changes.iter().any(|c| c.conflict);
        }
        self.active_merge().is_some_and(|m| match id {
            BASE_CURRENT | BASE_INCOMING => m.panes.len() == 3,
            ACCEPT => m.conflicts.as_ref().is_ok_and(Vec::is_empty),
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
        if let Some(ix) = self.tabs.iter().position(|t| {
            t.doc()
                .and_then(|d| self.merge_for(d))
                .is_some_and(|m| m.review.path() == change.path)
        }) {
            self.activate(ix, true, w, cx);
            return;
        }
        let root = self.git_root().to_owned();
        let load = cx.background_spawn(async move {
            let review = MergeReview::open(&change, &root)?;
            let [base, Some(current), Some(incoming)] = review.inputs()? else {
                anyhow::bail!("Both input files are required.");
            };
            let mut panes = vec![(
                "Current",
                "Incoming",
                diff::Prepared::new(current.clone(), incoming.clone()),
            )];
            if let Some(base) = base {
                panes.push((
                    "Base",
                    "Current",
                    diff::Prepared::new(base.clone(), current),
                ));
                panes.push(("Base", "Incoming", diff::Prepared::new(base, incoming)));
            }
            anyhow::Ok((review, panes))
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
                if !app.merge_target_ready(&review, cx) {
                    return;
                }
                let panes = panes
                    .into_iter()
                    .map(|(left, right, prepared)| {
                        let mut diff = diff::DiffEditor::new(
                            String::new(),
                            String::new(),
                            String::new(),
                            prepared,
                        );
                        diff.merge_labels = Some((left, right));
                        diff
                    })
                    .collect();
                let saved = document::FileContents::from_disk(
                    review.original().to_owned(),
                    document::Encoding::Utf8,
                    None,
                );
                let conflicts = markers::parse(&saved.text, review.marker_size);
                let first = conflicts
                    .as_ref()
                    .ok()
                    .and_then(|list| list.first())
                    .map(|b| b.full.start);
                app.untitled += 1;
                let ix = app.add_doc(None, saved, w, cx);
                let doc = app.tabs[ix].doc_mut().unwrap();
                doc.title = format!("Merge Result · {}", name(review.path()));
                let editor = doc.editor.clone();
                let lang = document::language(review.path()).to_owned();
                app.git_merges.insert(
                    editor.entity_id().as_u64(),
                    MergeEditor {
                        review: Arc::new(review),
                        panes,
                        pane: 0,
                        conflicts,
                    },
                );
                app.set_mode(ix, lang, false, cx);
                app.activate(ix, true, w, cx);
                if let Some(offset) = first {
                    editor.update(cx, |s, cx| s.set_selected_range(offset..offset, cx));
                }
            });
        }));
    }

    pub(in crate::workbench) fn merge_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == OPEN {
            let mut conflicts = self.git.changes.iter().filter(|c| c.conflict);
            let active = self
                .active_path()
                .or_else(|| self.active_merge().map(|m| m.review.path()));
            let selected = conflicts
                .clone()
                .find(|c| Some(c.path.as_path()) == active)
                .or_else(|| {
                    let first = conflicts.next()?;
                    conflicts.next().is_none().then_some(first)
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
            let next = block.apply(&doc.text, id != INCOMING, id != CURRENT);
            let offset = block.full.start.min(next.len());
            let target = markers::parse(&next, merge.review.marker_size)
                .ok()
                .and_then(|remaining| {
                    remaining
                        .iter()
                        .find(|b| b.full.start >= offset)
                        .or_else(|| remaining.first())
                        .map(|b| b.full.start)
                })
                .unwrap_or(offset);
            editor.update(cx, |state, cx| {
                state.replace_all(next, w, cx);
                state.set_selected_range(target..target, cx);
            });
            self.changed(ix, w, cx);
        }
        self.focus_editor(w, cx);
        cx.notify();
    }
}
