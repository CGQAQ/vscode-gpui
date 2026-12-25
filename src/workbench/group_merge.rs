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
                let target = [Right, Down, Left, Up]
                    .into_iter()
                    .find_map(|side| self.groups.toward(group, self.group_extent(w), side, false));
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
        let recent = self.groups.recent_everywhere();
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
        let end = self.groups.indices(target).len();
        self.join_groups(source, (target, end), false, w, cx);
    }

    /// Put all editors of a group between the tabs of another one, or copies
    /// of them. What exists only once moves in any case.
    pub(super) fn join_groups(
        &mut self,
        source: usize,
        (target, mut slot): (usize, usize),
        copies: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if source == target || source.max(target) >= self.groups.len() {
            return;
        }
        // Groups that lose their last tab change the numbers.
        let [from, to] = [source, target].map(|group| self.groups.id(group));
        let selected = self.groups.selected(source);
        let selected = selected.map(|ix| self.tabs[ix].tab_id());
        let tabs = self.groups.indices(source).iter();
        let ids: Vec<_> = tabs.map(|&ix| self.tabs[ix].tab_id()).collect();
        let mut shown = None;
        for id in ids {
            let (Some(ix), Some(target)) = (self.with_tab_id(&id), self.groups.with_id(to)) else {
                continue;
            };
            // The target can have a view of the same file already.
            let mut tabs = self.groups.indices(target).iter();
            let twin = tabs.find(|&&other| self.shows_same(other, ix));
            let twin = twin.map(|&other| self.tabs[other].tab_id());
            let placed = if copies && self.can_duplicate(ix) {
                self.put_tabs(&[ix], true, target, Some(slot), w, cx);
                twin.or_else(|| Some(self.tabs.get(self.active)?.tab_id()))
            } else {
                self.move_tab(&id, slot as i64, target as i32, true, w, cx);
                Some(match self.with_tab_id(&id) {
                    Some(_) => id.clone(),
                    None => twin.unwrap_or_default(),
                })
            };
            if selected.as_ref() == Some(&id) {
                shown = placed.clone();
            }
            let at = placed.and_then(|id| {
                let mut tabs = self.groups.indices(self.groups.with_id(to)?).iter();
                tabs.position(|&ix| self.tabs[ix].tab_id() == id)
            });
            slot = at.map_or(slot, |at| at + 1);
        }
        let rest = self.groups.with_id(from);
        if let Some(rest) = rest.filter(|&group| self.groups.indices(group).is_empty()) {
            self.close_empty_group(rest, w, cx);
        }
        if let Some(ix) = shown.and_then(|id| self.with_tab_id(&id)) {
            self.activate(ix, w, cx);
        } else if let Some(target) = self.groups.with_id(to) {
            self.focus_group_at(target, w, cx);
        }
    }

    fn with_tab_id(&self, id: &str) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.tab_id() == id)
    }

    /// Lock a group when an editor of a listed kind is the first to open in
    /// it. By default only terminals and page previews do this.
    pub(super) fn auto_lock(&mut self, ix: usize) {
        let Some(group) = self.groups.group_of(ix) else {
            return;
        };
        if self.groups.columns() < 2 || self.groups.indices(group).len() != 1 {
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
