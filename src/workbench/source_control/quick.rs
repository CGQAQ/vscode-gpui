//! Stage one change from the comparison below its lines.
use super::*;
use crate::workbench::scm_gutter::Mark;
use anyhow::{Context as _, Result};
use repository::partial::{Operation, Update};
use std::sync::Arc;

/// The same change in the list of a whole comparison. Both count the end of a
/// file differently.
fn find(changes: &[[usize; 4]], mark: &Mark, index: usize, count: usize) -> Option<usize> {
    let lines = [
        mark.old.start + 1,
        mark.old.end + 1,
        mark.new.start + 1,
        mark.new.end + 1,
    ];
    let same = changes.iter().position(|change| *change == lines);
    same.or_else(|| (changes.len() == count && index + 1 == count).then_some(index))
}

struct Request {
    root: PathBuf,
    path: PathBuf,
    text: SharedString,
    mark: Mark,
    index: usize,
    count: usize,
    unsaved: bool,
    fallback: document::Encoding,
    reading: repository::Reading,
}

impl Request {
    fn prepare(&self) -> Result<Update> {
        let git = Repository::load_as(&self.root, self.reading);
        let changes = git.changes.iter();
        let change = changes
            .filter(|change| change.path == self.path)
            .find(|change| !change.staged)
            .context("The file has no unstaged changes.")?;
        let (before, after, _) = change.compare_as(None, self.fallback)?;
        let prepared = diff::Prepared::new(before, after);
        let index = find(&prepared.line_changes(), &self.mark, self.index, self.count);
        let selection = index
            .and_then(|index| prepared.selection(index))
            .context("The change is no longer there.")?;
        let review = change.partial_review(&self.root)?;
        review.prepare(&selection, Operation::Stage)
    }
}

impl Workbench {
    pub(in crate::workbench) fn can_stage_change(&self) -> bool {
        let quick = self.quick_diff.as_ref();
        let session = quick.and_then(|quick| self.gutters.of(quick.file()));
        self.git_may_run() && session.is_some_and(|session| session.is_git())
    }

    fn stage_request(&self) -> std::result::Result<Request, &'static str> {
        const CHANGED: &str = "The file changed. Open its changes again.";
        let quick = self.quick_diff.as_ref().ok_or(CHANGED)?;
        let path = quick.file().to_owned();
        let root = self.repository_of(&path).ok_or(CHANGED)?;
        let doc = self.index(&path).and_then(|ix| self.tabs[ix].doc());
        let doc = doc.ok_or(CHANGED)?;
        if doc.disk_warning {
            return Err("The file has other changes on the disk. Save it first.");
        }
        let session = self.gutters.of(&path).ok_or(CHANGED)?;
        if session.stale || *session.text() != doc.text {
            return Err(CHANGED);
        }
        Ok(Request {
            root: root.to_owned(),
            path,
            text: doc.text.clone(),
            mark: quick.mark.clone(),
            index: quick.index,
            count: quick.count,
            unsaved: doc.dirty(),
            fallback: doc.saved.format().fallback(),
            reading: self.reading(root),
        })
    }

    /// The same with the text in the editor, which is not saved.
    fn stage_unsaved(&mut self, request: &Arc<Request>, w: &mut Window, cx: &mut Context<Self>) {
        let request = request.clone();
        if !self.enter_root(&request.root, w, cx) {
            return;
        }
        let shown = self.whole_text(&request.path, cx);
        let Some(shown) = shown else { return };
        self.git_flow(w, cx, async move |flow| {
            let Request {
                mark, index, count, ..
            } = &*request;
            flow.stage_one(&shown, |all| find(all, mark, *index, *count))
                .await?;
            flow.app(|app, w, cx| app.close_quick_diff(w, cx))
        });
    }

    /// Add the change in the comparison to the staged ones.
    pub(in crate::workbench) fn stage_shown_change(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_stage_change()
            || !self.require_git(cx)
            || self.git_update.is_some()
            || self.git_commit.running
        {
            return;
        }
        let request = match self.stage_request() {
            Ok(request) => Arc::new(request),
            Err(text) => return self.message("warn", text, cx),
        };
        if request.unsaved {
            return self.stage_unsaved(&request, w, cx);
        }
        self.git_update = Some(request.path.clone());
        self.git_task = None;
        cx.spawn_in(w, async move |this, cx| {
            let work = request.clone();
            let update = cx.background_spawn(async move { work.prepare() }).await;
            let _ = this.update_here(cx, |app, w, cx| {
                let doc = app.index(&request.path).and_then(|ix| app.tabs[ix].doc());
                let same = doc.is_some_and(|doc| !doc.dirty() && doc.text == request.text);
                let done = update
                    .and_then(|update| {
                        anyhow::ensure!(same, "The file changed.");
                        update.publish()
                    })
                    .map(|_| app.close_quick_diff(w, cx));
                if let Err(error) = done {
                    app.message("warn", format!("Could not stage the change. {error:#}"), cx);
                }
            });
            let (root, reading) = (request.root.clone(), request.reading);
            let git = cx
                .background_spawn(async move { Repository::load_as(&root, reading) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.git_update = None;
                cx.notify();
                if !app.require_git(cx) {
                    return;
                }
                if request.root == app.git_root() {
                    app.git = git;
                    app.update_git_lists(cx);
                }
                app.send(json!({"type":"gitUpdated"}));
                app.refresh_git_gutters(cx);
                app.sync_blame(true, cx);
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_change_is_found_in_the_whole_comparison() {
        let mark = |lines| Mark::from_lines(lines, &"a\nb\nc".into()).unwrap();
        let changes = [[1, 2, 1, 2], [4, 4, 3, 4]];
        assert_eq!(find(&changes, &mark([4, 4, 3, 4]), 1, 2), Some(1));
        assert_eq!(find(&changes, &mark([1, 2, 1, 2]), 0, 2), Some(0));
        // Only a line break at the end is missing.
        assert_eq!(find(&changes, &mark([4, 5, 4, 4]), 1, 2), Some(1));
        assert_eq!(find(&changes, &mark([2, 3, 2, 3]), 0, 2), None);
        assert_eq!(find(&changes, &mark([4, 5, 4, 4]), 2, 3), None);
    }
}
