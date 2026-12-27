//! Keys that work in one part of the window. Many of these parts read their
//! keys themselves. They stand here so that Keyboard Shortcuts shows them and
//! a user can give such a key to another command.
use super::*;
use gpui::{App, Keystroke};
use menus::user::Keys;
use page_keys::Entry;
use search::commands as found;

const fn key(id: &'static str, key: &'static str, when: &'static str) -> Entry {
    Entry::new(id, key, when)
}

const FIND: &str = "terminalFindVisible";
const FINDS: &str = "terminalFindInputFocused";
const TERMINAL: &str = "terminalFocusInAny";
const CONSOLE: &str = "inDebugRepl";
const PROBLEM: &str = "problemFocus";
const PROBLEM_FILTER: &str = "problemsFilterFocus";
const COMMENT_FILTER: &str = "commentsFilterFocus";
const RESULT: &str = "fileMatchOrMatchFocus && searchViewletVisible";
const SEARCH_EDITOR: &str = "inSearchEditor";
const SEARCH_FIELD: &str = "inSearchEditor && searchInputBoxFocus";
const TREE: &str = "listFocus && listSupportsFind";
const FILES: &str = "filesExplorerFocus && !inputFocus";
const FILE: &str = "filesExplorerFocus && !explorerResourceIsFolder && !inputFocus";
const PART_ABOVE: &str = "filesExplorerFocus && explorerViewletCompressedFocus \
    && !explorerViewletCompressedFirstFocus && !inputFocus";
const PART_BELOW: &str = "filesExplorerFocus && explorerViewletCompressedFocus \
    && !explorerViewletCompressedLastFocus && !inputFocus";
const STICKY: &str = "stickyScrollFocused";
const HINT: &str = "editorFocus && parameterHintsVisible";
const HINTS: &str = "editorFocus && parameterHintsMultipleSignatures && parameterHintsVisible";
const GHOST: &str = "inlineSuggestionVisible && !editorReadonly";
const COMMENT: &str = "commentEditorFocused";
const EDITS: &str = "refactorPreview.enabled && focusedView == 'refactorPreview'";
const EMPTY_GROUP: &str = "activeEditorGroupEmpty && multipleEditorGroups";
const BIG_BAR: &str = "auxiliaryBarMaximized";

const NEXT_CONSOLE: &str = "debug.nextConsole";
const PREVIOUS_CONSOLE: &str = "debug.prevConsole";
const FIND_NEXT: &str = "workbench.action.terminal.findNext";
const FIND_PREVIOUS: &str = "workbench.action.terminal.findPrevious";
const FIND_CASE: &str = "workbench.action.terminal.toggleFindCaseSensitive";
const FIND_WORD: &str = "workbench.action.terminal.toggleFindWholeWord";
const FIND_REGEX: &str = "workbench.action.terminal.toggleFindRegex";
const HIDE_FIND: &str = "workbench.action.terminal.hideFind";
const FIXES: &str = "workbench.action.terminal.showQuickFixes";
const RENAME_TAB: &str = "workbench.action.terminal.renameActiveTab";
const CLEAR_OUTPUT_FILTER: &str = "workbench.actions.workbench.panel.output.clearFilterText";
const HIDE_COMMENT: &str = "workbench.action.hideComment";

/// Read before the shortcuts of extensions and of GPUI.
const EARLY: &[Entry] = &[
    key(signatures::CLOSE, "escape", HINT),
    key(signatures::CLOSE, "shift-escape", HINT),
    key(signatures::NEXT, "down", HINTS),
    key(signatures::NEXT, "alt-down", HINTS),
    key(signatures::NEXT, "", HINTS).on_mac("ctrl-n"),
    key(signatures::PREVIOUS, "up", HINTS),
    key(signatures::PREVIOUS, "alt-up", HINTS),
    key(signatures::PREVIOUS, "", HINTS).on_mac("ctrl-p"),
    key(inline::COMMIT, "tab", GHOST),
    key(inline::WORD, "cmd-right", GHOST),
    key(inline::NEXT, "alt-]", GHOST),
    key(inline::PREVIOUS, "alt-[", GHOST),
    key(inline::HIDE, "escape", GHOST),
    key(
        inline::JUMP,
        "tab",
        "inlineEditIsVisible && tabShouldJumpToInlineEdit",
    ),
    key(
        inline::OTHER,
        "shift-tab",
        "inlineEditIsVisible && inlineSuggestionAlternativeActionVisible",
    ),
    key("editor.action.submitComment", "cmd-enter", COMMENT),
    key(HIDE_COMMENT, "escape", COMMENT),
    key(HIDE_COMMENT, "shift-escape", COMMENT),
    key("repl.action.acceptInput", "enter", CONSOLE),
    key(repl::FILTER, "cmd-f", CONSOLE),
    key(repl::FIND, "cmd-alt-f", CONSOLE),
    key(repl::FIND, "f3", CONSOLE),
    key(NEXT_CONSOLE, "ctrl-pagedown", CONSOLE).on_mac("cmd-shift-]"),
    key(PREVIOUS_CONSOLE, "ctrl-pageup", CONSOLE).on_mac("cmd-shift-["),
    key(
        "problems.action.focusFilter",
        "cmd-f",
        "focusedView == 'workbench.panel.markers.view'",
    ),
    key(
        "problems.action.focusProblemsFromFilter",
        "cmd-down",
        PROBLEM_FILTER,
    ),
    key("problems.action.clearFilterText", "escape", PROBLEM_FILTER),
    key("problems.action.open", "enter", PROBLEM),
    key("problems.action.open", "", PROBLEM).on_mac("cmd-down"),
    key("problems.action.openToSide", "ctrl-enter", PROBLEM),
    key("problems.action.showQuickFixes", "cmd-.", PROBLEM),
    key(
        "problems.action.copy",
        "cmd-c",
        "problemFocus && !relatedInformationFocus",
    ),
    key(
        "commentsFocusFilter",
        "cmd-f",
        "focusedView == 'workbench.panel.comments'",
    ),
    key("commentsFocusViewFromFilter", "cmd-down", COMMENT_FILTER),
    key("commentsClearFilterText", "escape", COMMENT_FILTER),
    key(CLEAR_OUTPUT_FILTER, "escape", "outputFilterFocus"),
    key("refactorPreview.apply", "cmd-enter", EDITS),
    key("refactorPreview.toggleCheckedState", "space", EDITS),
    key(
        "editor.closeTestPeek",
        "escape",
        "testing.isPeekVisible && editorFocus",
    ),
    key(search_editor::CONTEXT, "alt-l", SEARCH_EDITOR).on_mac("cmd-alt-l"),
    key(search_editor::MORE, "alt-=", SEARCH_EDITOR),
    key(search_editor::LESS, "alt--", SEARCH_EDITOR),
    key(search_editor::FOCUS, "escape", SEARCH_EDITOR),
    key(search_editor::ALL, "cmd-shift-l", SEARCH_EDITOR),
    key(search_editor::REMOVE, "cmd-shift-backspace", SEARCH_EDITOR),
    key("workbench.action.terminal.focusFind", "cmd-f", TERMINAL),
    key(FIND_NEXT, "f3", TERMINAL),
    key(FIND_NEXT, "", TERMINAL).on_mac("cmd-g"),
    key(FIND_NEXT, "shift-enter", FINDS),
    key(FIND_PREVIOUS, "shift-f3", TERMINAL),
    key(FIND_PREVIOUS, "", TERMINAL).on_mac("cmd-shift-g"),
    key(FIND_PREVIOUS, "enter", FINDS),
    key(FIND_CASE, "alt-c", FIND).on_mac("cmd-alt-c"),
    key(FIND_WORD, "alt-w", FIND).on_mac("cmd-alt-w"),
    key(FIND_REGEX, "alt-r", FIND).on_mac("cmd-alt-r"),
    key(HIDE_FIND, "escape", FIND),
    key(HIDE_FIND, "shift-escape", FIND),
    key(FIXES, "cmd-.", "terminalFocus"),
];

/// Read by a view when nothing else wanted them.
const VIEWS: &[Entry] = &[
    key(sticky::NEXT, "down", STICKY),
    key(sticky::PREV, "up", STICKY),
    key(sticky::GOTO, "enter", STICKY),
    key(sticky::BACK, "escape", STICKY),
    key("previousCompressedFolder", "left", PART_ABOVE),
    key("firstCompressedFolder", "home", PART_ABOVE),
    key("nextCompressedFolder", "right", PART_BELOW),
    key("lastCompressedFolder", "end", PART_BELOW),
    key(
        "explorer.cancelCut",
        "escape",
        "explorerResourceCut && filesExplorerFocus && !inputFocus",
    ),
    key("explorer.copy", "cmd-c", FILES),
    key("explorer.cut", "cmd-x", FILES),
    key("explorer.paste", "cmd-v", FILES),
    key("explorer.rename", "", FILES).on_mac("enter"),
    key(file_commands::OPEN_FOCUS, "enter", FILE).on_mac("cmd-down"),
    key(file_commands::OPEN_KEEP, "space", FILE),
    key(file_commands::TO_SIDE, "ctrl-enter", FILES),
    key(
        "search.cancel",
        "escape",
        "listFocus && searchViewletVisible",
    ),
    key(
        found::CLOSE_REPLACE,
        "escape",
        "replaceInputBoxFocus && searchViewletVisible",
    ),
    key(found::OPEN, "enter", RESULT),
    key(found::OPEN, "", RESULT).on_mac("cmd-down"),
    key(found::OPEN_SIDE, "ctrl-enter", RESULT),
    key(
        "editor.closeCallHierarchy",
        "escape",
        "callHierarchyVisible",
    ),
    key(
        "editor.closeTypeHierarchy",
        "escape",
        "typeHierarchyVisible",
    ),
    key(diff::commands::LEAVE_MOVE, "escape", "comparingMovedCode"),
    key("list.closeFind", "escape", "listFocus && treeFindOpen"),
    key(
        "list.clear",
        "escape",
        "listFocus && listHasSelectionOrFocus && !inputFocus",
    ),
    key(
        test_tree::GO_TO,
        "alt-enter",
        "focusedView == 'workbench.view.testing'",
    ),
    key(RENAME_TAB, "", "terminalTabsFocus").on_mac("enter"),
    key("workbench.action.exitZenMode", "escape escape", "inZenMode"),
];

/// Commands that get their key here.
const RUNS: &[Entry] = &[
    key(tree_find::FIND, "cmd-alt-f", TREE),
    key(tree_find::FIND, "f3", TREE),
    key(
        "debug.clearConsole",
        "",
        "focusedView == 'workbench.panel.repl.view'",
    )
    .on_mac("cmd-k"),
    key(
        "workbench.action.terminal.focus",
        "cmd-down",
        "accessibilityModeEnabled && accessibleViewOnLastLine && accessibleViewCurrentProviderId == 'terminal'",
    ),
    key(
        "workbench.action.terminal.openDetectedLink",
        "cmd-shift-g",
        "accessibleViewIsShown && accessibleViewCurrentProviderId == 'terminal'",
    ),
    key(signals::TOGGLE_READER, "cmd-e", "accessibilityHelpIsShown"),
    key(
        crumbs::TURN_ON,
        "cmd-shift-.",
        "!config.breadcrumbs.enabled",
    ),
    key(group_merge::REMOVE, "cmd-w", EMPTY_GROUP),
    key(group_merge::REMOVE, "ctrl-f4", EMPTY_GROUP)
        .on_mac("")
        .on_linux(""),
    key(maximized::RESTORE, "cmd-w", BIG_BAR),
    key(maximized::RESTORE, "ctrl-f4", BIG_BAR)
        .on_mac("")
        .on_linux(""),
    key(
        "editor.showIncomingCalls",
        "shift-alt-h",
        "callHierarchyVisible && callHierarchyDirection == 'outgoingCalls'",
    ),
    key(
        "editor.showOutgoingCalls",
        "shift-alt-h",
        "callHierarchyVisible && callHierarchyDirection == 'incomingCalls'",
    ),
    key(
        "editor.showSupertypes",
        "shift-alt-h",
        "typeHierarchyVisible && typeHierarchyDirection == 'subtypes'",
    ),
    key(
        "editor.showSubtypes",
        "shift-alt-h",
        "typeHierarchyVisible && typeHierarchyDirection == 'supertypes'",
    ),
    key(
        "editor.refocusCallHierarchy",
        "shift-enter",
        "callHierarchyVisible",
    ),
    key(
        "editor.refocusTypeHierarchy",
        "shift-enter",
        "typeHierarchyVisible",
    ),
    key(
        "editor.action.nextCommentThreadAction",
        "alt-f9",
        "!testing.hasCoverageInFile",
    ),
    key(
        "editor.action.previousCommentThreadAction",
        "shift-alt-f9",
        "!testing.hasCoverageInFile",
    ),
    key(
        comment_threads::NEXT_COMMENTED,
        "alt-f10",
        "activeEditorHasCommentingRange",
    ),
    key(
        comment_threads::PREVIOUS_COMMENTED,
        "shift-alt-f10",
        "activeEditorHasCommentingRange",
    ),
    key(search_editor::CASE, "alt-c", SEARCH_FIELD).on_mac("cmd-alt-c"),
    key(search_editor::WORD, "alt-w", SEARCH_FIELD).on_mac("cmd-alt-w"),
    key(search_editor::REGEX, "alt-r", SEARCH_FIELD).on_mac("cmd-alt-r"),
    key(
        found::REPLACE_FILE,
        "cmd-shift-1",
        "fileMatchFocus && replaceActive",
    ),
    key(
        found::REPLACE_FILE,
        "cmd-shift-enter",
        "fileMatchFocus && replaceActive",
    ),
    key(
        found::REPLACE_FOLDER,
        "cmd-shift-1",
        "folderMatchFocus && replaceActive",
    ),
    key(
        found::REPLACE_FOLDER,
        "cmd-shift-enter",
        "folderMatchFocus && replaceActive",
    ),
];

/// Commands with several strokes, which GPUI follows. The first one that
/// applies runs.
pub(super) const SEQUENCES: &[Entry] = &[
    key("group.pin", "cmd-k shift-enter", "!activeEditorIsPinned"),
    key("group.unpin", "cmd-k shift-enter", "activeEditorIsPinned"),
    key(
        "debug.showHover",
        "cmd-k cmd-i",
        "editorTextFocus && inDebugMode",
    ),
    key(
        list_extras::HOVER,
        "cmd-k cmd-i",
        "listFocus && !inputFocus",
    ),
    key(
        "workbench.action.addComment",
        "cmd-k cmd-alt-c",
        "activeCursorHasCommentingRange",
    ),
    key(
        comment_threads::NEXT_RANGE,
        "cmd-k cmd-alt-down",
        "accessibilityModeEnabled && editorFocus",
    ),
    key(
        comment_threads::PREVIOUS_RANGE,
        "cmd-k cmd-alt-up",
        "accessibilityModeEnabled && editorFocus",
    ),
];

/// All but the sequences, which `page_keys` has.
pub(super) fn all() -> impl Iterator<Item = &'static Entry> {
    EARLY.iter().chain(VIEWS).chain(RUNS)
}

impl Workbench {
    /// The user gave a key that a part of the window reads itself to another
    /// command, or took it away. Answers whether the key is used up.
    pub(super) fn given_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        if !self.contributions.has_user_keys() || self.picker.is_some() || self.in_chord(w, cx) {
            return None;
        }
        let os = cx.platform_info().os;
        let early = EARLY.iter().map(|entry| (entry, false));
        let mut pressed = early
            .chain(VIEWS.iter().map(|entry| (entry, true)))
            .filter(|(entry, _)| entry.is_pressed(key, os))
            .peekable();
        pressed.peek()?;
        let now = Keys::new(self, self.binding_focus(w, cx), w, cx);
        let (entry, late) = pressed.find(|(entry, _)| now.allows(entry.when))?;
        if !self.takes_key(entry.id, key, w, cx) {
            return None;
        }
        Some(self.extension_key(key, w, cx) || late)
    }

    pub(super) fn part_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() || w.has_pending_keystrokes() {
            return false;
        }
        let Some(id) = self.pressed_entry(RUNS, key, w, cx) else {
            return false;
        };
        self.command(&Cmd(id), w, cx);
        true
    }

    /// What the conditions of these keys ask for and nothing else tells.
    pub(super) fn part_facts(&self, w: &Window, cx: &App) -> Vec<(&'static str, &'static str)> {
        let selection = &self.explorer.selection;
        let part = |key| selection.beside(&self.workspace, key).is_some();
        let (above, below) = (part("left"), part("right"));
        let row = selection.cursor.as_ref();
        let entry = row.and_then(|path| self.workspace.position(path));
        let entry = entry.map(|at| &self.workspace.rows()[at]);
        let cut = self.explorer.clipboard.as_ref();
        let hint = self.signatures.visible.as_ref();
        let page = (self.hierarchy.as_ref())
            .filter(|view| view.focus.is_focused(w))
            .map(|view| &view.page);
        let calls = page.filter(|page| page.calls);
        let types = page.filter(|page| !page.calls);
        let direction = |page: Option<&host::Hierarchy>, names: [&'static str; 2]| {
            page.map_or("", |page| names[usize::from(page.reverse)])
        };
        let flags = [
            (
                "stickyScrollFocused",
                (self.sticky.panes.iter()).any(|pane| pane.focus.is_focused(w)),
            ),
            ("explorerViewletCompressedFocus", above || below),
            ("explorerViewletCompressedFirstFocus", below && !above),
            ("explorerViewletCompressedLastFocus", above && !below),
            (
                "explorerResourceIsFolder",
                entry.is_some_and(|entry| entry.is_dir),
            ),
            (
                "explorerResourceIsRoot",
                row.is_some_and(|path| self.workspace.project.is_root(path)),
            ),
            (
                "explorerResourceCut",
                row.is_some_and(|path| cut.is_some_and(|cut| cut.cut(path))),
            ),
            ("callHierarchyVisible", calls.is_some()),
            ("typeHierarchyVisible", types.is_some()),
            ("parameterHintsVisible", hint.is_some()),
            (
                "parameterHintsMultipleSignatures",
                hint.is_some_and(|hint| hint.help.signatures.len() > 1),
            ),
            ("inlineSuggestionVisible", self.inline.shown()),
            (
                "commentEditorFocused",
                self.comments.focused_input(w, cx).is_some(),
            ),
            (
                "config.breadcrumbs.enabled",
                self.settings.get("breadcrumbs.enabled", "") != false,
            ),
        ];
        (flags.into_iter())
            .map(|(name, on)| (name, if on { "true" } else { "false" }))
            .chain([
                (
                    "callHierarchyDirection",
                    direction(calls, ["incomingCalls", "outgoingCalls"]),
                ),
                (
                    "typeHierarchyDirection",
                    direction(types, ["supertypes", "subtypes"]),
                ),
            ])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::OperatingSystem::{Linux, Mac, Windows};

    #[test]
    fn every_key_and_condition_can_be_read() {
        for entry in all().chain(SEQUENCES) {
            assert!(Keys::reads(entry.when), "{}", entry.when);
            for os in [Mac, Windows, Linux] {
                let strokes = menus::user::native_keys(entry.key(os), os);
                for key in strokes.split_whitespace() {
                    assert!(Keystroke::parse_with_os(key, os).is_ok(), "{key}");
                }
            }
        }
    }

    #[test]
    fn a_key_is_for_some_systems_only() {
        let close = (RUNS.iter()).find(|entry| entry.key(Windows) == "ctrl-f4");
        let close = close.unwrap();
        let pressed = Keystroke::parse_with_os("ctrl-f4", Windows).unwrap();
        assert!(close.is_pressed(&pressed, Windows));
        assert!(!close.is_pressed(&pressed, Mac));
        assert_eq!(close.key(Linux), "");
    }

    #[test]
    fn the_commands_of_these_keys_can_run() {
        for entry in RUNS {
            assert!(
                COMMANDS.iter().any(|(id, _, _)| *id == entry.id),
                "{}",
                entry.id
            );
        }
    }
}
