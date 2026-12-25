//! How a file with a conflict gets to the merge editor.
use super::*;
use crate::workbench::view::floating_button;
use gpui::Div;

/// Whether a click in Source Control opens the merge editor. VS Code opens the
/// file at first, with the same setting.
pub(in crate::workbench) const SETTING: &str = "mergeEditor";

impl Workbench {
    fn conflict_in(&self, path: &Path) -> Option<&Change> {
        let mut changes = self.git.changes.iter();
        changes.find(|change| change.conflict && change.path == path)
    }

    /// Whether the text of a file has the button.
    pub(in crate::workbench) fn offers_merge(&self, path: &Path) -> bool {
        let both = |change: &Change| matches!(change.status.as_str(), "UU" | "AA");
        self.conflict_in(path).is_some_and(both)
    }

    pub(in crate::workbench) fn merge_button(
        &self,
        doc: &Document,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let path = doc.path.clone().filter(|path| self.offers_merge(path))?;
        Some(floating_button(
            "resolve-in-merge-editor",
            "Resolve in Merge Editor".into(),
            cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                if let Some(change) = app.conflict_in(&path).cloned() {
                    app.open_merge(change, w, cx);
                }
            }),
            cx,
        ))
    }
}
