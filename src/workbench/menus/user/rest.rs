//! What conditions ask about the list with the keyboard, and about parts of
//! the window that have only one or two names.
use super::{
    super::items::{Fact, flag},
    *,
};

impl Workbench {
    pub(super) fn rest_facts(&self, w: &Window, cx: &App) -> Vec<Fact> {
        let front = self.front_tab();
        let project = &self.workspace.project;
        let open = |row: &workspace::tree::Entry| row.depth == 0 && row.expanded;
        let base = self.active_merge().and_then(|merge| merge.addresses());
        let terminal = self.focused_terminal(w, cx).map(|term| term.read(cx));
        let peek = self.results.peek.as_ref();
        let (scrolled, apart) = self.list_state(w);
        let flags = [
            ("listSelectionNavigation", apart),
            ("listSupportsKeyboardNavigation", true),
            ("listSupportsTypeNavigation", true),
            (
                "viewHasSomeCollapsibleItem",
                match project.multi() {
                    true => self.workspace.rows().iter().any(open),
                    false => !project.folders.is_empty(),
                },
            ),
            (
                "focusedCustomEditorIsEditable",
                matches!(front, Some(Tab::Custom(_))),
            ),
            (
                "terminalShellIntegrationEnabled",
                terminal.is_some_and(|term| term.is_integrated()),
            ),
            ("inTerminalRunCommandPicker", self.picks_recent_command()),
            (
                "testing.isInPeek",
                peek.is_some_and(|peek| peek.focus.contains_focused(w, cx)),
            ),
            // Nothing in VS Code ever sets these two.
            ("testing.cursorInsideTestRange", false),
            ("notebookBreakpointMargin", false),
        ];
        let launch = self.debug.launch.as_ref();
        let texts = [
            ("listScrollAtBoundary", scrolled.to_owned()),
            (
                "mergeEditorBaseUri",
                base.map(|[base, ..]| base).unwrap_or_default(),
            ),
            (
                "debugConfigurationType",
                launch
                    .and_then(|launch| launch.kind.clone())
                    .unwrap_or_default(),
            ),
            ("timelineExcludeSources", self.timeline.hidden_sources()),
        ];
        (flags.into_iter().map(|(name, on)| (name, flag(on))))
            .chain(texts.map(|(name, text)| (name, text.into())))
            .collect()
    }
}
