//! Copy native text views without moving the source or opening a second model.
use super::*;
use editor_layout::Direction;

impl Workbench {
    pub(super) fn copy_editor_to(
        &mut self,
        source: usize,
        target: usize,
        slot: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if target >= self.groups.len()
            || self.detached_tab(source)
            || !matches!(
                self.tabs.get(source),
                Some(Tab::Doc(_) | Tab::Linked(_) | Tab::Image(_))
            )
        {
            return;
        }
        if self.groups.group_of(source) == Some(target) {
            self.focus_group_at(target, w, cx);
            return;
        }
        self.sync_linked(w, cx);
        let pinned = self.groups.is_pinned(source);
        let existing = self
            .groups
            .indices(target)
            .iter()
            .copied()
            .find(|&ix| self.shows_same(ix, source));
        let copy = if let Some(ix) = existing {
            // A destination already showing the file keeps its own cursor.
            self.groups.keep(ix);
            if pinned {
                self.groups.set_pinned(ix, true);
            }
            if let Some(slot) = slot {
                self.groups.insert_at(ix, target, slot);
            }
            ix
        } else {
            let slot = slot.unwrap_or_else(|| self.groups.open_slot(target));
            let ix = self.add_copy(source, w, cx);
            self.groups.insert_copy(ix, target, slot, pinned);
            ix
        };
        self.resizing = None;
        self.activate(copy, w, cx);
    }

    pub(super) fn duplicate_editor_group(
        &mut self,
        direction: Direction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_linked(w, cx);
        let source = self.groups.focused();
        let tabs = self.groups.indices(source);
        let eligible = tabs
            .iter()
            .copied()
            .filter(|&ix| {
                !self.detached_tab(ix)
                    && matches!(self.tabs[ix], Tab::Doc(_) | Tab::Linked(_) | Tab::Image(_))
            })
            .collect::<Vec<_>>();
        // Single-instance tabs (for example extension webviews) must stay
        // mounted in their original pane. An empty group can still be cloned.
        if eligible.is_empty() && !tabs.is_empty() {
            self.message(
                "info",
                "Only local text files, pictures and untitled drafts can be duplicated.",
                cx,
            );
            return;
        }
        let recent = self.groups.recent_editors(source).to_vec();
        let selected = self.groups.selected(source);
        if !self.groups.add_empty(source, direction) {
            return;
        }
        self.resizing = None;
        let target = self.groups.focused();
        let mut copies = BTreeMap::new();
        for ix in eligible {
            let copy = self.add_copy(ix, w, cx);
            self.groups.restore_tab(target, copy);
            if self.groups.is_pinned(ix) {
                self.groups.set_pinned(copy, true);
            } else if self.groups.is_preview(ix) {
                self.groups.preview_tab(copy);
            }
            copies.insert(ix, copy);
        }
        // The source may now have a different group number. Map its tab
        // identities, including its close history, to the newly placed views.
        let history = recent
            .iter()
            .filter_map(|ix| copies.get(ix).copied())
            .collect::<Vec<_>>();
        if let Some(ix) = selected
            .and_then(|ix| copies.get(&ix).copied())
            .or_else(|| history.first().copied())
            .or_else(|| self.groups.selected(target))
        {
            self.activate(ix, w, cx);
            self.groups.restore_recent_editors(target, &history);
        } else {
            self.focus_group_at(target, w, cx);
        }
    }
}
