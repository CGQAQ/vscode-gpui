//! The keyboard in the parts of another window: its editors and its status
//! bar. All other parts are in the main window.
use super::*;
use editor_layout::Direction;
use parts::{Action, Bar, Part};

impl Workbench {
    /// The items in the status bar of a window.
    pub(in crate::workbench) fn status_items_of(&self, w: &Window) -> &Bar {
        let peer = self.number_of(w).and_then(|id| self.auxiliary.peer(id));
        peer.map_or(&self.parts.status, |peer| &peer.bar)
    }

    /// Whether another window shows its status bar.
    pub(in crate::workbench) fn window_status_shown(&self, id: u64) -> bool {
        self.status_shown() && !self.groups.is_compact(id)
    }

    /// The part of another window with the keyboard.
    pub(in crate::workbench) fn window_part(&self, id: u64, w: &Window, cx: &App) -> Part {
        let bar = self.auxiliary.peer(id).map(|peer| &peer.bar.focus);
        match bar.is_some_and(|bar| bar.contains_focused(w, cx)) {
            true => Part::Status,
            false => Part::Editor,
        }
    }

    pub(in crate::workbench) fn window_part_command(
        &mut self,
        id: u64,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action == Action::Title {
            return self.focus_title_bar(w, cx);
        }
        let in_bar = self.window_part(id, w, cx) == Part::Status;
        let shown = self.window_status_shown(id);
        if let Action::Navigate(side) = action
            && !in_bar
        {
            let (from, extent) = (self.groups.focused(), self.group_extent(w));
            if let Some(group) = self.groups.toward(from, extent, side, false) {
                self.focus_group_at(group, w, cx);
            }
            return;
        }
        let Some(peer) = self.auxiliary.peer_mut(id) else {
            return;
        };
        match action {
            Action::Cycle { .. } if in_bar || !shown => return self.focus_editor(w, cx),
            Action::Navigate(Direction::Up) => return self.focus_editor(w, cx),
            Action::Leave if !peer.bar.selected() => return self.focus_editor(w, cx),
            Action::Leave => peer.bar.at = None,
            Action::Item(step) if shown => peer.bar.step(step),
            Action::Cycle { .. } | Action::Show(Part::Status) if shown => {}
            _ => return,
        }
        let focus = peer.bar.focus.clone();
        w.focus(&focus, cx);
        cx.notify();
    }
}
