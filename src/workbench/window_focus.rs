//! Commands that move the keyboard to a window or away from its parts.
use super::*;

pub(super) const FOCUS: &str = "workbench.action.focusWindow";
pub(super) const MAIN: &str = "workbench.action.switchToMainWindow";
pub(super) const BLUR: &str = "workbench.action.blur";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, FOCUS | MAIN | BLUR)
}

impl Workbench {
    /// Nothing leads to the main window from there, and nobody can use a list
    /// to leave it.
    pub(super) fn hides_window_command(&self, id: &str) -> bool {
        let inside = || self.contributions.palette_keys.value("isAuxiliaryWindow");
        id == BLUR || id == MAIN && inside().as_deref() != Some("true")
    }

    pub(super) fn focus_window(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match id {
            BLUR => w.focus(&self.focus, cx),
            _ => crate::workbench::front::bring(w, cx),
        }
    }
}
