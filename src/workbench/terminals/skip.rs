//! Which keys stay away from the shell. A terminal takes every key that means
//! something to a shell, except for those of the commands listed here.
use super::*;
use crate::workbench::menus::user::canonical;
use gpui::{App, Keystroke};

/// As in VS Code. Commands that this app does not have are left out.
const SKIP: &[&str] = &[
    "workbench.action.terminal.clearSelection",
    "workbench.action.terminal.clear",
    "workbench.action.terminal.copyAndClearSelection",
    "workbench.action.terminal.copySelection",
    "workbench.action.terminal.copyLastCommand",
    "workbench.action.terminal.copyLastCommandOutput",
    "workbench.action.terminal.copyLastCommandAndLastCommandOutput",
    "workbench.action.terminal.deleteToLineStart",
    "workbench.action.terminal.deleteWordLeft",
    "workbench.action.terminal.deleteWordRight",
    "workbench.action.terminal.focusNextPane",
    "workbench.action.terminal.focusNext",
    "workbench.action.terminal.focusPreviousPane",
    "workbench.action.terminal.focusPrevious",
    "workbench.action.terminal.focus",
    "workbench.action.terminal.kill",
    "workbench.action.terminal.killEditor",
    "workbench.action.terminal.moveToEditor",
    "workbench.action.terminal.moveToLineEnd",
    "workbench.action.terminal.moveToLineStart",
    "workbench.action.terminal.moveToTerminalPanel",
    "workbench.action.terminal.new",
    "workbench.action.terminal.newInActiveWorkspace",
    "workbench.action.terminal.newInNewWindow",
    "workbench.action.terminal.paste",
    "workbench.action.terminal.pasteSelection",
    "workbench.action.terminal.resizePaneDown",
    "workbench.action.terminal.resizePaneLeft",
    "workbench.action.terminal.resizePaneRight",
    "workbench.action.terminal.resizePaneUp",
    "workbench.action.terminal.runActiveFile",
    "workbench.action.terminal.runSelectedText",
    "workbench.action.terminal.scrollDown",
    "workbench.action.terminal.scrollDownPage",
    "workbench.action.terminal.scrollToBottom",
    "workbench.action.terminal.scrollToNextCommand",
    "workbench.action.terminal.scrollToPreviousCommand",
    "workbench.action.terminal.scrollToTop",
    "workbench.action.terminal.scrollUp",
    "workbench.action.terminal.scrollUpPage",
    "workbench.action.terminal.sendSequence",
    "workbench.action.terminal.sizeToContentWidth",
    "workbench.action.terminal.copySelectionAsHtml",
    "workbench.action.terminal.selectAll",
    "workbench.action.terminal.selectToNextCommand",
    "workbench.action.terminal.selectToNextLine",
    "workbench.action.terminal.selectToPreviousCommand",
    "workbench.action.terminal.selectToPreviousLine",
    "workbench.action.terminal.splitInActiveWorkspace",
    "workbench.action.terminal.focusHover",
    "workbench.action.terminal.pastePwsh",
    "workbench.action.terminal.split",
    "workbench.action.terminal.toggleTerminal",
    "workbench.action.terminal.focusFind",
    "workbench.action.terminal.hideFind",
    "workbench.action.terminal.findNext",
    "workbench.action.terminal.findPrevious",
    "workbench.action.terminal.toggleFindRegex",
    "workbench.action.terminal.toggleFindWholeWord",
    "workbench.action.terminal.toggleFindCaseSensitive",
    "workbench.action.terminal.searchWorkspace",
    "workbench.action.terminal.goToRecentDirectory",
    "workbench.action.terminal.runRecentCommand",
    "workbench.action.terminal.triggerSuggest",
    "workbench.action.terminal.focusAccessibleBuffer",
    "editor.action.accessibleView",
    "editor.action.accessibilityHelp",
    "workbench.action.terminal.selectPrevSuggestion",
    "workbench.action.terminal.selectPrevPageSuggestion",
    "workbench.action.terminal.selectNextSuggestion",
    "workbench.action.terminal.selectNextPageSuggestion",
    "workbench.action.terminal.acceptSelectedSuggestion",
    "workbench.action.terminal.acceptSelectedSuggestionEnter",
    "workbench.action.terminal.hideSuggestWidget",
    "workbench.action.terminal.hideSuggestWidgetAndNavigateHistory",
    "workbench.action.terminal.suggestToggleDetails",
    "workbench.action.terminal.suggestToggleDetailsFocus",
    "editor.action.toggleTabFocusMode",
    "notifications.hideList",
    "notifications.hideToasts",
    "workbench.action.closeQuickOpen",
    "workbench.action.quickOpen",
    "workbench.action.quickOpenPreviousEditor",
    "workbench.action.showCommands",
    "workbench.action.tasks.build",
    "workbench.action.tasks.restartTask",
    "workbench.action.tasks.runTask",
    "workbench.action.tasks.reRunTask",
    "workbench.action.tasks.showLog",
    "workbench.action.tasks.showTasks",
    "workbench.action.tasks.terminate",
    "workbench.action.tasks.test",
    "workbench.action.toggleFullScreen",
    "workbench.action.terminal.focusAtIndex1",
    "workbench.action.terminal.focusAtIndex2",
    "workbench.action.terminal.focusAtIndex3",
    "workbench.action.terminal.focusAtIndex4",
    "workbench.action.terminal.focusAtIndex5",
    "workbench.action.terminal.focusAtIndex6",
    "workbench.action.terminal.focusAtIndex7",
    "workbench.action.terminal.focusAtIndex8",
    "workbench.action.terminal.focusAtIndex9",
    "workbench.action.focusSecondEditorGroup",
    "workbench.action.focusThirdEditorGroup",
    "workbench.action.focusFourthEditorGroup",
    "workbench.action.focusFifthEditorGroup",
    "workbench.action.focusSixthEditorGroup",
    "workbench.action.focusSeventhEditorGroup",
    "workbench.action.focusEighthEditorGroup",
    "workbench.action.focusNextPart",
    "workbench.action.focusPreviousPart",
    "workbench.action.nextPanelView",
    "workbench.action.previousPanelView",
    "workbench.action.nextSideBarView",
    "workbench.action.previousSideBarView",
    "workbench.action.debug.disconnect",
    "workbench.action.debug.start",
    "workbench.action.debug.stop",
    "workbench.action.debug.run",
    "workbench.action.debug.restart",
    "workbench.action.debug.continue",
    "workbench.action.debug.pause",
    "workbench.action.debug.stepInto",
    "workbench.action.debug.stepOut",
    "workbench.action.debug.stepOver",
    "workbench.action.nextEditor",
    "workbench.action.previousEditor",
    "workbench.action.nextEditorInGroup",
    "workbench.action.previousEditorInGroup",
    "workbench.action.openNextRecentlyUsedEditor",
    "workbench.action.openPreviousRecentlyUsedEditor",
    "workbench.action.openNextRecentlyUsedEditorInGroup",
    "workbench.action.openPreviousRecentlyUsedEditorInGroup",
    "workbench.action.quickOpenPreviousRecentlyUsedEditor",
    "workbench.action.quickOpenLeastRecentlyUsedEditor",
    "workbench.action.quickOpenPreviousRecentlyUsedEditorInGroup",
    "workbench.action.quickOpenLeastRecentlyUsedEditorInGroup",
    "workbench.action.focusActiveEditorGroup",
    "workbench.action.focusFirstEditorGroup",
    "workbench.action.focusLastEditorGroup",
    "workbench.action.firstEditorInGroup",
    "workbench.action.lastEditorInGroup",
    "workbench.action.navigateUp",
    "workbench.action.navigateDown",
    "workbench.action.navigateRight",
    "workbench.action.navigateLeft",
    "workbench.action.togglePanel",
    "workbench.action.quickOpenView",
    "workbench.action.toggleMaximizedPanel",
    "workbench.action.zoomIn",
    "workbench.action.zoomOut",
    "workbench.action.zoomReset",
    "notification.acceptPrimaryAction",
    "runCommands",
    // These have names of their own here.
    "group.first",
    "group.second",
    "group.third",
    "group.fourth",
    "group.fifth",
    "group.sixth",
    "group.seventh",
    "group.eighth",
    "group.last",
];

/// What a key is bound to.
pub(in crate::workbench) enum Bound {
    Nothing,
    /// The user took the default away.
    Removed,
    /// More keys have to follow.
    Chord,
    Command(String),
}

/// Shortcuts know one command that starts with a choice by this name.
fn native(id: &str) -> &str {
    match id {
        "workbench.action.debug.start" => "debug.start",
        id => canonical(id),
    }
}

/// `own` are the entries of the setting: more commands, and with a minus those
/// that the shell gets after all.
fn skips(id: &str, own: &Value) -> bool {
    let id = native(id);
    let own = || {
        own.as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    };
    if own().any(|entry| native(entry) == id) {
        return true;
    }
    let kept = own().filter_map(|entry| entry.strip_prefix('-'));
    !kept.into_iter().any(|entry| native(entry) == id)
        && SKIP.iter().any(|entry| native(entry) == id)
}

impl Workbench {
    /// Give the shell a key that would run a command otherwise.
    pub(in crate::workbench) fn shell_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picker.is_some() || w.has_pending_keystrokes() || self.in_chord(w, cx) {
            return false;
        }
        let Some(term) = self.focused_terminal(w, cx).cloned() else {
            return false;
        };
        if !term.focus_handle(cx).is_focused(w) {
            return false;
        }
        let get = |key: &str| self.settings.get(&format!("terminal.integrated.{key}"), "");
        let alt = key.modifiers.alt && !cfg!(target_os = "macos");
        // Windows closes the window. Letters can open the menus.
        let window = cfg!(windows) && key.key == "f4" && !key.modifiers.control;
        if alt && (window || get("allowMnemonics") == true) {
            return false;
        }
        let sent = match self.bound(key, &term, w, cx) {
            Bound::Nothing => false,
            Bound::Removed => true,
            Bound::Chord => get("allowChords") == false || key.key == "escape",
            Bound::Command(id) => {
                // The key that closes an editor has a command of its own for
                // the terminals there.
                let editor = self.active_terminal_editor();
                let editor = editor.and_then(|id| self.terminals.panes.get(&id));
                let is_editor = editor.is_some_and(|pane| pane.terminal == term);
                let id = match native(&id) {
                    "close" if is_editor => super::editor::KILL,
                    id => id,
                };
                get("sendKeybindingsToShell") == true
                    || !skips(id, get("commandsToSkipShell")) && !key.modifiers.platform
            }
        };
        // A key that no shell knows runs its command.
        sent && term.update(cx, |term, cx| term.type_key(key, cx))
    }

    fn bound(&self, key: &Keystroke, term: &Entity<Terminal>, w: &Window, cx: &App) -> Bound {
        match self.bound_by_rules(key, w, cx) {
            Bound::Nothing => {}
            bound => return bound,
        }
        if let Some(found) = self.shortcut_here(key, w, cx) {
            return Bound::Command(found.id.into());
        }
        if let Some(action) = term.read(cx).find_key(key, w, cx) {
            return Bound::Command(format!("workbench.action.terminal.{action}"));
        }
        let stack = w.context_stack();
        let keymap = cx.key_bindings();
        let (found, more) = keymap
            .borrow()
            .bindings_for_input(std::slice::from_ref(key), &stack);
        if more {
            return Bound::Chord;
        }
        let Some(binding) = found.first() else {
            return Bound::Nothing;
        };
        match binding.action().as_any().downcast_ref::<Cmd>() {
            Some(Cmd(id)) if self.takes_key(id, key, w, cx) => Bound::Removed,
            Some(Cmd(id)) => Bound::Command((*id).into()),
            // Tab can leave the terminal.
            None if key.key == "tab" => Bound::Nothing,
            // The window copies text of its own with Ctrl+C.
            None => Bound::Removed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_adds_commands_and_takes_some_away() {
        let none = Value::Null;
        for id in [
            "commands",
            "quick",
            "panel",
            "terminal",
            "debug.start",
            "group.second",
            "workbench.action.terminal.split",
        ] {
            assert!(skips(id, &none), "{id}");
        }
        for id in ["sidebar", "close", "fixture.command", "definition"] {
            assert!(!skips(id, &none), "{id}");
        }
        let own = json!([
            "workbench.action.toggleSidebarVisibility",
            "fixture.command",
            "-workbench.action.quickOpen",
            5
        ]);
        assert!(skips("sidebar", &own));
        assert!(skips("fixture.command", &own));
        assert!(!skips("quick", &own));
        assert!(skips("panel", &own));
    }
}
