//! A save that another program got ahead of, or that failed: questions with
//! the ways out, and the comparison that settles a conflict.
use super::*;

pub(in crate::workbench) const ACCEPT: &str = "workbench.files.action.acceptLocalChanges";
pub(in crate::workbench) const DISCARD: &str = "workbench.files.action.revertLocalChanges";
pub(in crate::workbench) const HELP: &str = "Use the actions in the editor tool bar to either undo your changes or overwrite the content of the file with your changes.";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, ACCEPT | DISCARD)
}

/// Whether the disk, and not the editor, kept a file from being written.
fn from_disk(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| cause.is::<std::io::Error>())
}

impl Workbench {
    pub(super) fn ask_conflict(
        &mut self,
        ix: usize,
        reason: Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = self.tabs[ix].doc().unwrap();
        let (editor, version) = (doc.editor.clone(), doc.version);
        let ask = w.prompt(
            PromptLevel::Warning,
            &format!(
                "Failed to save '{}': The content of the file is newer.",
                doc.title
            ),
            Some("Please compare your version with the file contents or overwrite the content of the file with your changes."),
            &["Cancel", "Compare", "Overwrite", "Save As…", "Revert"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = ask.await;
            let _ = this.update_in(cx, |app, w, cx| {
                let Some(ix) = app.editor_index(&editor) else {
                    return;
                };
                let same = app.tabs[ix].doc().is_some_and(|doc| doc.version == version);
                match answer {
                    Ok(1) => {
                        app.activate(ix, w, cx);
                        app.compare_conflict(w, cx);
                    }
                    // The answer was about the text that was shown.
                    Ok(2) if same => {
                        let result = app.save_over(ix, None, document::Existing::Anything, w, cx);
                        app.wrote(ix, reason, result, w, cx);
                    }
                    Ok(3) => app.prompt_save(ix, reason, w, cx),
                    Ok(4) if same => app.revert_now(vec![ix], w, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    /// The disk is full, the file belongs to someone else, and the like.
    pub(super) fn ask_failed(
        &mut self,
        ix: usize,
        reason: Reason,
        error: anyhow::Error,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = self.tabs.get(ix).and_then(Tab::doc);
        let Some(doc) = doc.filter(|_| reason.asked() && from_disk(&error)) else {
            return self.message("error", error.to_string(), cx);
        };
        let editor = doc.editor.clone();
        let ask = w.prompt(
            PromptLevel::Warning,
            &format!("Failed to save '{}': {error:#}", doc.title),
            None,
            &["Cancel", "Retry", "Save As…", "Revert"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = ask.await;
            let _ = this.update_in(cx, |app, w, cx| {
                let Some(ix) = app.editor_index(&editor) else {
                    return;
                };
                match answer {
                    Ok(1) => app.request_save(ix, reason, w, cx),
                    Ok(2) => app.prompt_save(ix, reason, w, cx),
                    Ok(3) => app.revert_now(vec![ix], w, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    /// The file whose conflict the active comparison settles.
    pub(in crate::workbench) fn active_conflict(&self) -> Option<&Path> {
        match self.tabs.get(self.active)? {
            Tab::Diff(diff, _) => diff.conflict.as_deref(),
            _ => None,
        }
    }

    /// Keep one of the two versions, close the comparison and go back to the
    /// file. `version` names a comparison that isn't the active one.
    pub(in crate::workbench) fn settle_conflict(
        &mut self,
        id: &str,
        version: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let named = |tab: &Tab| matches!(tab, Tab::Diff(diff, _) if Some(diff.version) == version);
        let ix = self.tabs.iter().position(named).unwrap_or(self.active);
        let Some(Tab::Diff(diff, _)) = self.tabs.get(ix) else {
            return;
        };
        let Some(path) = diff.conflict.clone() else {
            return;
        };
        let comparison = self.tabs[ix].tab_id();
        if let Some(ix) = self.index(&path) {
            if id == ACCEPT {
                if let Err(error) = self.save_over(ix, None, document::Existing::Anything, w, cx) {
                    return self.message("error", format!("{error:#}"), cx);
                }
            } else {
                self.revert_now(vec![ix], w, cx);
            }
        }
        self.close_tabs(&[comparison], true, w, cx);
        if let Some(ix) = self.index(&path) {
            self.activate(ix, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context as _;

    #[test]
    fn only_errors_of_the_disk_can_be_tried_again() {
        let full = std::io::Error::from(std::io::ErrorKind::StorageFull);
        assert!(from_disk(&anyhow::Error::from(full)));
        let denied = Err::<(), _>(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(from_disk(&denied.context("Cannot write").unwrap_err()));
        assert!(!from_disk(&anyhow::anyhow!("Open in another tab")));
    }
}
