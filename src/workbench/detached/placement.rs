//! Only restore an input surface for a view that session recovery opened.
//! The placement has no path and cannot authorize opening another file.
use super::*;

impl Workbench {
    pub(in crate::workbench) fn detached_placement(&self, ix: usize) -> Option<Placement> {
        if let Some((_, placement)) = &self.detached.restoring
            && self.detaching_tab(ix)
        {
            return Some(placement.clone());
        }
        let link = self.detached.live.as_ref()?;
        if !self.detached_tab(ix) {
            return None;
        }
        let mut placement = link.placement.clone();
        placement.focused = link.active;
        Some(placement)
    }

    pub(in crate::workbench) fn restore_detached(&self, w: &mut Window, cx: &mut Context<Self>) {
        // Explicit launch arguments are processed after session recovery.
        // A different startup editor must keep the keyboard.
        let initial = self.tabs.get(self.active).map(Tab::tab_id);
        let revision = self.folder_changes.revision;
        cx.defer_in(w, move |app, w, cx| {
            let Some((tab, mut placement)) = app.detached.restoring.take() else {
                return;
            };
            if app.detached.busy() || revision != app.folder_changes.revision {
                return;
            }
            let Some(ix) = app.tabs.iter().position(|t| t.tab_id() == tab) else {
                return;
            };
            if !app.detachable_file(ix) {
                return;
            }
            if initial != app.tabs.get(app.active).map(Tab::tab_id) {
                placement.focused = app.active == ix;
            }
            app.open_detached_window(ix, Some(placement.clone()), w, cx);
            if app.detached.opening.is_some() {
                app.detached.restoring = Some((tab, placement));
            }
        });
    }

    // Keep the second window alive across the owner's dirty prompt. A
    // cancelled quit must leave both the input surface and the layout intact.
    pub(in crate::workbench) fn prepare_detached_quit(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(link) = self.detached.live.as_ref() else {
            return self.detached.opening.is_none() || self.detached.restoring.is_some();
        };
        let id = link.id;
        if self.pull_input(id, w, cx).is_none() {
            if self.detached.live.is_some() {
                self.message(
                    "info",
                    "Finish composing text before closing the editor window.",
                    cx,
                );
            }
            return false;
        }
        self.sync_detached_selection(id, cx);
        true
    }

    pub(in crate::workbench) fn detached_quit_token(&self) -> Option<(u64, u64)> {
        self.detached
            .live
            .as_ref()
            .map(|link| (link.id, self.version))
    }
}
