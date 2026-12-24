//! A secondary side bar that has the room of the editors, the panel and the
//! other side bar. They come back when one of them opens.
use super::*;

pub(in crate::workbench) const MAXIMIZE: &str = "workbench.action.maximizeAuxiliaryBar";
pub(in crate::workbench) const RESTORE: &str = "workbench.action.restoreAuxiliaryBar";
pub(in crate::workbench) const TOGGLE: &str = "workbench.action.toggleMaximizedAuxiliaryBar";
const FIRST: &str = "workbench.secondarySideBar.defaultVisibility";
const ALWAYS: &str = "workbench.secondarySideBar.forceMaximized";

/// What was open around the bar.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Before {
    pub sidebar: bool,
    pub bottom: bool,
}

/// How the bar opens in a window that starts. None leaves it as it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct First {
    maximized: bool,
}

impl First {
    /// The bar was maximized the last time.
    pub const MAXIMIZED: Self = Self { maximized: true };

    fn read(value: Option<&str>, folder: bool) -> Option<Self> {
        let (maximized, shown) = match value {
            Some("hidden") => (false, false),
            Some("visible") => (false, true),
            Some("maximizedInWorkspace") => (true, folder),
            Some("maximized") => (true, true),
            _ => (false, folder),
        };
        shown.then_some(Self { maximized })
    }
}

impl Workbench {
    pub(in crate::workbench) fn secondary_maximized(&self) -> bool {
        self.secondary.visible && self.secondary.before.is_some()
    }

    /// Whether the panel or the secondary side bar hides the editors.
    pub(in crate::workbench) fn editors_covered(&self) -> bool {
        self.panel_maximized() || self.secondary_maximized()
    }

    /// The side bar and the panel as they are without the big bar.
    pub(in crate::workbench) fn usual_parts(&self) -> Before {
        self.secondary.before.unwrap_or(Before {
            sidebar: self.sidebar_visible,
            bottom: self.bottom_visible,
        })
    }

    pub(in crate::workbench) fn maximize_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on = match id {
            MAXIMIZE => true,
            RESTORE => false,
            _ => !self.secondary_maximized(),
        };
        if on == self.secondary_maximized() || self.zen_active() {
            return;
        }
        if on {
            self.set_secondary(true, w, cx);
            self.cover_parts();
        } else {
            self.uncover_parts();
        }
        self.focus_secondary(w, cx);
        self.sync_panels();
        cx.notify();
    }

    fn cover_parts(&mut self) {
        self.resizing = None;
        self.secondary.before = Some(self.usual_parts());
        self.sidebar_visible = false;
        self.bottom_visible = false;
        self.load_views();
    }

    pub(in crate::workbench) fn uncover_parts(&mut self) {
        if let Some(before) = self.secondary.before.take() {
            self.sidebar_visible |= before.sidebar;
            self.bottom_visible |= before.bottom;
            self.resizing = None;
            self.load_views();
            self.sync_terminal_selection();
        }
    }

    /// The window is about to start, `again` with what it had before.
    pub(in crate::workbench) fn start_secondary(&mut self, again: bool) {
        let folder = !self.workspace.project.is_empty();
        self.secondary.first = if self.settings.get(ALWAYS, "") == true {
            Some(First::MAXIMIZED)
        } else if again {
            None
        } else {
            First::read(self.settings.get(FIRST, "").as_str(), folder)
        };
    }

    /// The views that can be in the bar are known now.
    fn open_first_secondary(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.secondary.first.is_none() || self.first_place(Side::Secondary).is_none() {
            return;
        }
        let full = (self.secondary.first.take()).is_some_and(|first| first.maximized);
        if self.zen_active() || self.secondary_maximized() {
            return;
        }
        let focus = w.focused(cx);
        if !self.secondary.visible {
            self.set_secondary(true, w, cx);
        }
        if full {
            self.cover_parts();
            self.focus_secondary(w, cx);
        } else if let Some(focus) = focus {
            w.focus(&focus, cx);
        }
        self.sync_panels();
        cx.notify();
    }

    /// Call this while drawing, because the other parts open from many places.
    pub(in crate::workbench) fn sync_secondary(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.zen_active() {
            return;
        }
        if self.secondary.first.is_some() && self.first_place(Side::Secondary).is_some() {
            cx.defer_here(w, Self::open_first_secondary);
        }
        let opened = self.sidebar_visible || self.bottom_visible;
        if self.secondary.before.is_some() && (opened || !self.secondary.visible) {
            self.uncover_parts();
            self.sync_panels();
        }
        let empty = self.tabs.is_empty();
        let forced = empty && self.settings.get(ALWAYS, "") == true;
        let was = std::mem::replace(&mut self.secondary.forced, forced);
        if forced && !was && !self.secondary_maximized() {
            if self.first_place(Side::Secondary).is_none() {
                // Its views come with the extensions.
                self.secondary.forced = false;
            } else {
                cx.defer_here(w, |app, w, cx| app.maximize_command(MAXIMIZE, w, cx));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_window_opens_the_bar_as_the_setting_says() {
        let read = |value, folder| First::read(value, folder).map(|first| first.maximized);
        for (value, folder, empty) in [
            (None, Some(false), None),
            (Some("visibleInWorkspace"), Some(false), None),
            (Some("hidden"), None, None),
            (Some("visible"), Some(false), Some(false)),
            (Some("maximizedInWorkspace"), Some(true), None),
            (Some("maximized"), Some(true), Some(true)),
        ] {
            assert_eq!([read(value, true), read(value, false)], [folder, empty]);
        }
    }
}
