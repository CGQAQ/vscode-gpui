//! Lock editor groups, and join a group with another one.
use super::*;
use editor_layout::Direction::{Down, Left, Right, Up};

pub(super) const LOCK: &str = "workbench.action.lockEditorGroup";
pub(super) const UNLOCK: &str = "workbench.action.unlockEditorGroup";
pub(super) const TOGGLE: &str = "workbench.action.toggleEditorGroupLock";
pub(super) const JOIN: &str = "workbench.action.joinTwoGroups";
pub(super) const REMOVE: &str = "workbench.action.closeGroup";
pub(super) const FOCUS: &str = "workbench.action.focusActiveEditorGroup";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, LOCK | UNLOCK | TOGGLE | JOIN | REMOVE | FOCUS)
}

impl Workbench {
    pub(super) fn group_merge_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let group = self.groups.focused();
        match id {
            LOCK | UNLOCK => self.lock_group(group, id == LOCK, cx),
            TOGGLE => self.lock_group(group, !self.groups.locked(group), cx),
            JOIN => {
                let target = [Right, Down, Left, Up].into_iter().find_map(|side| {
                    self.groups.layout.directional_neighbor(
                        group,
                        self.group_extent(w),
                        side,
                        false,
                        &self.groups.recent_groups(),
                    )
                });
                if let Some(target) = target {
                    self.merge_group(group, target, w, cx);
                }
            }
            REMOVE if self.groups.indices(group).is_empty() => self.close_empty_group(group, w, cx),
            REMOVE => {
                // The editors go to the group that was used before this one.
                let recent = self.groups.recent_groups();
                if let Some(target) = recent.into_iter().find(|&other| other != group) {
                    self.merge_group(group, target, w, cx);
                }
            }
            _ => self.focus_editor(w, cx),
        }
    }

    /// A locked group keeps its editors. Files opened without a chosen group
    /// go to another one.
    pub(super) fn lock_group(&mut self, group: usize, locked: bool, cx: &mut Context<Self>) {
        self.groups.set_locked(group, locked);
        self.sync_tabs();
        cx.notify();
    }

    /// The group for an editor that opens without a chosen one. The focused
    /// group takes it unless it is locked.
    pub(super) fn open_group(&mut self) -> usize {
        let focused = match self.modal_mode() {
            modal::Mode::All => self.groups.focused(),
            _ => self.groups.main(),
        };
        if !self.groups.locked(focused) {
            return focused;
        }
        let recent = self.groups.recent_groups();
        if let Some(group) = recent.into_iter().find(|&g| !self.groups.locked(g)) {
            return group;
        }
        let down = self
            .settings
            .get("workbench.editor.openSideBySideDirection", "")
            == "down";
        self.groups.add_placeholder(focused, down)
    }

    pub(super) fn merge_group(
        &mut self,
        source: usize,
        target: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self.groups.selected(source);
        let selected = selected.map(|ix| self.tabs[ix].tab_id());
        let count = self.groups.len();
        let ids = self
            .groups
            .indices(source)
            .iter()
            .map(|&ix| self.tabs[ix].tab_id())
            .collect::<Vec<_>>();
        // The target holds the same file already when a moved tab is gone.
        let twin = selected.as_ref().and_then(|id| {
            let ix = self.tabs.iter().position(|tab| tab.tab_id() == *id)?;
            let model = self.model_index(ix)?;
            let twin = self.groups.indices(target).iter().copied();
            twin.into_iter()
                .find(|&other| self.model_index(other) == Some(model))
                .map(|other| self.tabs[other].tab_id())
        });
        for id in ids {
            self.move_tab(&id, i64::MAX, target as i32, true, w, cx);
        }
        if self.groups.len() == count {
            self.close_empty_group(source, w, cx);
        }
        let shown = [selected, twin]
            .into_iter()
            .flatten()
            .find_map(|id| self.tabs.iter().position(|tab| tab.tab_id() == id));
        if let Some(ix) = shown {
            self.activate(ix, w, cx);
        }
    }

    /// Lock a group when an editor of a listed kind is the first to open in
    /// it. By default only terminals and page previews do this.
    pub(super) fn auto_lock(&mut self, ix: usize) {
        let Some(group) = self.groups.group_of(ix) else {
            return;
        };
        if !self.groups.split() || self.groups.indices(group).len() != 1 {
            return;
        }
        let kind = match &self.tabs[ix] {
            Tab::Terminal(_) => "terminalEditor".to_owned(),
            Tab::Web(pane) => format!(
                "mainThreadWebview-{}",
                pane.view_type.as_deref().unwrap_or_default()
            ),
            Tab::Custom(editor) => editor.pane.view_type.clone().unwrap_or_default(),
            _ => return,
        };
        let rules = self.settings.get("workbench.editor.autoLockGroups", "");
        let default = matches!(
            kind.as_str(),
            "terminalEditor"
                | "mainThreadWebview-simpleBrowser.view"
                | "mainThreadWebview-browserPreview"
        );
        if rules[&kind].as_bool().unwrap_or(default) {
            self.groups.set_locked(group, true);
        }
    }
}
