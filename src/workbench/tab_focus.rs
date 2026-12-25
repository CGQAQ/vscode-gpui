//! Whether Tab types in an editor or moves the keyboard to the next control.
use super::*;
use gpui::{App, Keystroke};
use gpui_kit::base::active_focus_trap;

pub(super) const TOGGLE: &str = "editor.action.toggleTabFocusMode";
pub(super) const SETTING: &str = "editor.tabFocusMode";

#[derive(Default)]
pub(super) struct TabFocus {
    pub on: bool,
    setting: bool,
}

impl TabFocus {
    /// The command changes the mode until the setting changes.
    pub fn read(&mut self, settings: &settings::Settings) {
        let setting = settings.get(SETTING, "") == true;
        if setting != self.setting {
            *self = Self {
                on: setting,
                setting,
            };
        }
    }
}

/// Some(false) for Tab and Some(true) for Shift+Tab.
fn pressed(key: &Keystroke) -> Option<bool> {
    let held = key.modifiers;
    let other = held.control || held.alt || held.platform || held.function;
    (key.key == "tab" && !other).then_some(held.shift)
}

fn leave(back: bool, w: &mut Window, cx: &mut App) {
    let trap = active_focus_trap(w, cx);
    let mut seen = vec![];
    loop {
        if back {
            w.focus_prev(cx);
        } else {
            w.focus_next(cx);
        }
        let Some(trap) = trap.as_ref().filter(|trap| !trap.contains_focused(w, cx)) else {
            return;
        };
        let at = w.focused(cx);
        if seen.contains(&at) {
            return trap.focus(w, cx);
        }
        seen.push(at);
    }
}

impl Workbench {
    pub(super) fn toggle_tab_focus(&mut self, cx: &mut Context<Self>) {
        self.tab_focus.on = !self.tab_focus.on;
        let text = match self.tab_focus.on {
            true => "Pressing Tab will now move focus to the next focusable element",
            false => "Pressing Tab will now insert the tab character",
        };
        self.speak(text, cx);
        cx.notify();
    }

    /// In this mode Tab leaves whatever has the keyboard, before an extension
    /// can take the key. The user's own keys still work.
    pub(super) fn tab_focus_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(back) = pressed(key).filter(|_| self.tab_focus.on) else {
            return false;
        };
        let editor = self.tabs.get(self.active).and_then(Tab::editor);
        if self.picker.is_some()
            || active_focus_trap(w, cx).is_some()
            || self.terminal_has_keys(w, cx)
            || editor.is_some_and(|editor| editor.read(cx).is_composing())
            || self.takes_key("tab", key, w, cx)
        {
            return false;
        }
        leave(back, w, cx);
        true
    }

    fn terminal_has_keys(&self, w: &Window, cx: &App) -> bool {
        self.focused_terminal(w, cx)
            .is_some_and(|term| term.focus_handle(cx).is_focused(w))
    }

    /// The window would move the focus with Tab before the shell gets it.
    pub(super) fn terminal_tab(
        &self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(back) = pressed(key).filter(|_| self.terminal_has_keys(w, cx)) else {
            return false;
        };
        if self.tab_focus.on {
            leave(back, w, cx);
        } else if let Some(term) = self.focused_terminal(w, cx) {
            term.update(cx, |term, cx| term.type_key(key, cx));
        }
        true
    }

    /// Text that cannot change has no use for Tab.
    fn leaves_editor(
        &self,
        editor: &Entity<EditorState>,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = editor.read(cx);
        let leaves = !state.is_composing() && (self.tab_focus.on || !state.is_editable());
        if leaves {
            leave(back, w, cx);
        }
        leaves
    }

    pub(super) fn tab_key(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.leaves_editor(editor, false, w, cx) || self.tab(editor, w, cx)
    }

    pub(super) fn back_tab_key(
        &mut self,
        editor: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.leaves_editor(editor, true, w, cx) || self.outdent(editor, w, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tab_and_shift_tab_leave_an_editor() {
        for (keys, back) in [
            ("tab", Some(false)),
            ("shift-tab", Some(true)),
            ("ctrl-tab", None),
            ("ctrl-shift-tab", None),
            ("alt-tab", None),
            ("enter", None),
        ] {
            assert_eq!(pressed(&Keystroke::parse(keys).unwrap()), back, "{keys}");
        }
    }
}
