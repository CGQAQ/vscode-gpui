//! What conditions ask about the text, the comparison or the page in front,
//! and about the project.
use super::{
    super::items::{Fact, flag},
    *,
};
use gpui_kit::component::input::RopeExt;

impl Workbench {
    pub(super) fn page_facts(&self, cx: &App) -> Vec<Fact> {
        let tab = self.tabs.get(self.active);
        let editor = tab.and_then(Tab::editor).map(|editor| editor.read(cx));
        let indented = editor.is_some_and(|state| {
            let text = state.text();
            let start = text.line_start_offset(text.offset_to_point(state.cursor()).row);
            (text.slice(start..state.cursor()).chars()).all(char::is_whitespace)
        });
        let size = tab.and_then(Tab::text).map_or(4, |doc| doc.indent.tab_size);
        let ghost = self.inline.indent(size, cx);
        let renames = self.rename_session().is_some();
        let project = &self.workspace.project;
        let [original, modified] = match self.front_tab() {
            Some(Tab::Diff(page, _)) => [page.original.clone(), page.modified.clone()],
            _ => Default::default(),
        };
        let merged = (self.active_merge().and(self.active_path()))
            .and_then(|path| url::Url::from_file_path(path).ok())
            .map(String::from);
        let platform = match () {
            _ if cfg!(target_os = "macos") => "mac",
            _ if cfg!(target_os = "windows") => "windows",
            _ => "linux",
        };
        let flags = [
            ("cursorInIndentation", indented),
            ("cursorBeforeGhostText", self.inline.shown()),
            ("inlineSuggestionHasIndentation", ghost.is_some()),
            (
                "inlineSuggestionHasIndentationLessThanTabSize",
                ghost.is_none_or(|width| width < size),
            ),
            ("renameInputVisible", renames),
            ("renameInputFocused", renames),
            (
                "editor.hasSelection",
                editor.is_some_and(|editor| !editor.selected_range().is_empty()),
            ),
            ("isTopRightEditorGroup", self.groups.is_in_corner()),
            ("allWalkthroughsHidden", self.guides.all_hidden()),
            (
                "hasMultipleNewFileEntries",
                (self.contributions.menus()).is_some_and(|menus| !menus.create.is_empty()),
            ),
            ("customExecutionSupported", true),
            ("shellExecutionSupported", true),
            ("processExecutionSupported", true),
            ("taskCommandsRegistered", true),
            (
                "hasWorkspaceSettings",
                project.file.is_some() || !project.folders.is_empty(),
            ),
            ("updateTitleBar", self.update_button(cx).is_some()),
        ];
        let texts = [
            ("diffEditorOriginalUri", original),
            ("diffEditorModifiedUri", modified),
            ("mergeEditorResultUri", merged.unwrap_or_default()),
            ("workspacePlatform", platform.to_owned()),
            ("workbenchMode", "editor".to_owned()),
        ];
        (flags.into_iter().map(|(name, on)| (name, flag(on))))
            .chain(texts.map(|(name, text)| (name, text.into())))
            .collect()
    }
}
