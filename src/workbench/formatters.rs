//! Commands that depend on what can format the active file.
use crate::host::Formatters;

pub(super) const DOCUMENT_WITH: &str = "editor.action.formatDocument.multiple";
pub(super) const SELECTION_WITH: &str = "editor.action.formatSelection.multiple";

/// Whether the command asks for a formatter first.
pub(super) fn handles(id: &str) -> bool {
    [DOCUMENT_WITH, SELECTION_WITH].contains(&id)
}

impl Formatters {
    pub(super) fn hide(&self, id: &str) -> bool {
        (id == DOCUMENT_WITH && !self.documents) || (id == SELECTION_WITH && !self.selections)
    }

    /// The keys for the `when` of a shortcut.
    pub(super) fn get(&self, key: &str) -> Option<bool> {
        Some(match key {
            "editorHasDocumentFormattingProvider" => self.document,
            "editorHasMultipleDocumentFormattingProvider" => self.documents,
            "editorHasDocumentSelectionFormattingProvider" => self.selection,
            "editorHasMultipleDocumentSelectionFormattingProvider" => self.selections,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_needs_several_formatters() {
        let one = Formatters {
            document: true,
            selection: true,
            ..Default::default()
        };
        assert!(one.hide(DOCUMENT_WITH) && one.hide(SELECTION_WITH) && !one.hide("format"));
        let two = Formatters {
            documents: true,
            ..one
        };
        assert!(!two.hide(DOCUMENT_WITH) && two.hide(SELECTION_WITH));
        let get = |key| two.get(key);
        assert_eq!(
            get("editorHasMultipleDocumentFormattingProvider"),
            Some(true)
        );
        assert_eq!(
            get("editorHasMultipleDocumentSelectionFormattingProvider"),
            Some(false)
        );
        assert_eq!(get("editorHasSelection"), None);
    }
}
