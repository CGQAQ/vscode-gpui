//! What the conditions of the menus of VS Code ask about the window.
use super::{
    super::items::{Fact, flag},
    *,
};

/// Whether something can find the places that these names speak of.
pub(in crate::workbench) const PLACES: [&str; 14] = [
    "editorHasDefinitionProvider",
    "editorHasDeclarationProvider",
    "editorHasTypeDefinitionProvider",
    "editorHasImplementationProvider",
    "editorHasReferenceProvider",
    "editorHasRenameProvider",
    "editorHasCallHierarchyProvider",
    "editorHasTypeHierarchyProvider",
    "editorHasCompletionItemProvider",
    "editorHasCodeLensProvider",
    "editorHasDocumentHighlightProvider",
    "editorHasDocumentSymbolProvider",
    "editorHasInlayHintsProvider",
    "editorHasSignatureHelpProvider",
];

/// Views that are always there, wherever the user has put them.
const VIEWS: [&str; 11] = [
    "viewContainer.workbench.view.explorer.enabled",
    "viewContainer.workbench.view.debug.enabled",
    "viewContainer.workbench.view.extensions.enabled",
    "viewContainer.workbench.view.extension.test.enabled",
    "workbench.view.search.active",
    "workbench.scm.active",
    "workbench.panel.markers.view.active",
    "workbench.panel.output.active",
    "workbench.panel.repl.view.active",
    "terminal.active",
    "timelineHasProvider",
];

/// Editors of extensions don't compare texts here, and no file is known to have
/// long lines before all others.
const NOTHING: [&str; 4] = [
    "activeCustomEditorDiffCanToggleLayout",
    "activeCustomEditorTextDiff",
    "isDominatedByLongLines",
    "isWordWrapMinified",
];

impl Workbench {
    pub(super) fn window_facts(&self) -> Vec<Fact> {
        let project = &self.workspace.project;
        let folders = project.folders.len();
        let workspace = match folders {
            _ if project.file.is_some() || folders > 1 => "workspace",
            0 => "empty",
            _ => "folder",
        };
        let frame = (self.debug.frames.iter()).find(|frame| Some(frame.id) == self.debug.selected);
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        let frame_style = if self.frame.native {
            "native"
        } else {
            "custom"
        };
        let flags = [
            (
                "autoSaveAfterShortDelayContext",
                doc.is_some_and(|doc| self.has_short_delay(doc)),
            ),
            ("resourceSelectedForCompare", self.comparing.first.is_some()),
            (
                "foldersViewVisible",
                self.sidebar_visible && self.sidebar == Sidebar::Explorer,
            ),
            (
                "inCompositeEditor",
                matches!(self.tabs.get(self.active), Some(Tab::Notebook(_))),
            ),
            ("secondarySideBarVisible", self.secondary.visible),
            (
                "threadHasMultipleStackFrames",
                self.debug.frames.len() > 1 || self.debug.more_frames,
            ),
            (
                "focusedStackFrameHasInstructionReference",
                frame.is_some_and(|frame| frame.instruction.is_some()),
            ),
            (
                "languageSupportsDisassembleRequest",
                self.debug.supports_disassembly,
            ),
            (
                "debugSetDataBreakpointAddressSupported",
                self.debug.supports_bytes,
            ),
        ];
        let places = &self.code_actions.places;
        let texts = [
            ("workbenchState", workspace.into()),
            ("workspaceFolderCount", folders.to_string().into()),
            ("titleBarStyle", frame_style.into()),
            ("debugUx", "default".into()),
        ];
        (flags.map(|(name, on)| (name, flag(on))).into_iter())
            .chain(PLACES.map(|name| (name, flag(places.iter().any(|place| place == name)))))
            .chain(VIEWS.map(|name| (name, flag(true))))
            .chain(NOTHING.map(|name| (name, flag(false))))
            .chain(texts)
            .collect()
    }
}
