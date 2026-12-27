//! Tabs live in Workbench.tabs. Each global index occurs in exactly one pane.
//! Append with sync(), and call removed() once after every Vec::remove.
mod above;
mod activation;
#[cfg(test)]
mod cases;
mod chosen;
mod inner;
mod movement;
mod sizing;
mod splitting;
mod windows;

use super::NO_EDITOR;
use serde_json::{Value, json};
pub(super) use windows::{MAIN, Sight};

/// Groups change their numbers as others open and close. This one stays.
#[derive(Clone, Copy, PartialEq)]
struct Id(u64);

impl Default for Id {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

#[derive(Default)]
struct Pane {
    id: Id,
    mru: Vec<usize>,
    indices: Vec<usize>,
    // A layout can deliberately leave an empty drop target. Sparse
    // ViewColumn placeholders, in contrast, can disappear with their tail.
    reserved: bool,
    // Follows the pane through grid reordering, independent of tab history.
    last_focus: u64,
    // Pinned tabs occupy the first N slots of each strip.
    pinned: usize,
    // Other editors open elsewhere unless the user chooses this group.
    locked: bool,
    // Global index. Explicit moves and pinning keep a preview open.
    preview: Option<usize>,
    scroll: gpui::ScrollHandle,
    pinned_scroll: gpui::ScrollHandle,
    known_tabs: super::view::far_tabs::Shared,
    // Position within this strip. Removing from the other strip cannot move it.
    selected: usize,
    chosen: chosen::Chosen,
}

impl Pane {
    // Explicit positions name the final index. Only the moved editor changes
    // sticky state, and moving a background editor never changes activation.
    fn reorder(&mut self, position: usize, slot: usize) {
        let destination = slot.min(self.indices.len() - 1);
        if position == destination {
            return;
        }
        let selected = self.indices[self.selected];
        let ix = self.indices[position];
        let pinned = destination < self.pinned;
        self.remove(position);
        self.insert(ix, destination, pinned);
        self.selected = self.indices.iter().position(|&i| i == selected).unwrap();
    }

    fn insert(&mut self, ix: usize, slot: usize, pinned: bool) -> usize {
        let slot = if pinned {
            slot.min(self.pinned)
        } else {
            slot.max(self.pinned)
        };
        self.indices.insert(slot, ix);
        self.pinned += usize::from(pinned);
        slot
    }

    fn remove(&mut self, position: usize) {
        self.pinned -= usize::from(position < self.pinned);
        if self.preview == Some(self.indices.remove(position)) {
            self.preview = None;
        }
        // Prefer the next tab when closing the selection, then the previous one.
        if position < self.selected || self.selected == self.indices.len() {
            self.selected = self.selected.saturating_sub(1);
        }
    }
}

// Depth-first leaf order is the editor group order reported to extensions.
// Each divider is identified by the gap between two consecutive leaves.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) enum Layout {
    #[default]
    Leaf,
    Split {
        stacked: bool,
        fraction: f32,
        children: Box<[Layout; 2]>,
    },
}

impl Layout {
    pub fn count(&self) -> usize {
        match self {
            Self::Leaf => 1,
            Self::Split { children, .. } => children[0].count() + children[1].count(),
        }
    }

    pub fn root(&self) -> (bool, f32) {
        match self {
            Self::Leaf => (false, 0.5),
            Self::Split {
                stacked, fraction, ..
            } => (*stacked, *fraction),
        }
    }

    // Find the closest split on the requested axis with a following
    // sibling. A group below the active group is not automatically to its
    // right, even when it has the next numeric column.
    fn neighbor(&self, index: usize, down: bool) -> Option<usize> {
        let Self::Split {
            stacked, children, ..
        } = self
        else {
            return None;
        };
        let n = children[0].count();
        if index < n {
            children[0]
                .neighbor(index, down)
                .or_else(|| (*stacked == down).then_some(n))
        } else {
            children[1].neighbor(index - n, down).map(|group| group + n)
        }
    }

    /// The group in the upper right corner.
    fn corner(&self) -> usize {
        match self {
            Self::Leaf => 0,
            Self::Split {
                stacked: true,
                children,
                ..
            } => children[0].corner(),
            Self::Split { children, .. } => children[0].count() + children[1].corner(),
        }
    }

    pub fn divide(&mut self, index: usize, stacked: bool) {
        match self {
            Self::Leaf => {
                *self = Self::Split {
                    stacked,
                    fraction: 0.5,
                    children: Box::default(),
                };
            }
            Self::Split { children, .. } => {
                let n = children[0].count();
                if index < n {
                    children[0].divide(index, stacked);
                } else {
                    children[1].divide(index - n, stacked);
                }
            }
        }
    }

    pub fn resize(&mut self, gap: usize, value: f32) {
        if let Self::Split {
            children, fraction, ..
        } = self
        {
            let n = children[0].count();
            match gap.cmp(&n) {
                std::cmp::Ordering::Less => children[0].resize(gap, value),
                std::cmp::Ordering::Greater => children[1].resize(gap - n, value),
                std::cmp::Ordering::Equal => *fraction = value.clamp(0., 1.),
            }
        }
    }

    fn twin_of(&self, gap: usize) -> Option<usize> {
        let Self::Split {
            stacked, children, ..
        } = self
        else {
            return None;
        };
        let halves = [0, 1].map(|at| match &children[at] {
            Self::Split {
                stacked: across,
                fraction,
                children,
            } if across != stacked && children.iter().all(|child| *child == Self::Leaf) => {
                Some(*fraction)
            }
            _ => None,
        });
        let [Some(a), Some(b)] = halves else {
            return None;
        };
        // The borders are after the first and after the third group.
        let twin = 4_usize.checked_sub(gap).filter(|_| gap % 2 == 1)?;
        ((a - b).abs() < 1e-4).then_some(twin)
    }

    pub fn transpose(&mut self) {
        if let Self::Split {
            children, stacked, ..
        } = self
        {
            *stacked = !*stacked;
            for child in children.iter_mut() {
                child.transpose();
            }
        }
    }

    pub fn minimum(&self) -> [f32; 2] {
        match self {
            Self::Leaf => [190., 110.],
            Self::Split {
                stacked, children, ..
            } => {
                let a = children[0].minimum();
                let b = children[1].minimum();
                std::array::from_fn(|i| {
                    if i == usize::from(*stacked) {
                        a[i] + b[i]
                    } else {
                        a[i].max(b[i])
                    }
                })
            }
        }
    }
}

#[derive(Clone, Copy)]
enum OpenPosition {
    First,
    Left,
    Right,
    Last,
}

pub(super) struct Groups {
    open_position: OpenPosition,
    panes: Vec<Pane>,
    pub layout: Layout,
    // A single group has no divider to carry its orientation. A root with
    // one branch also has no divider of its own in the binary split tree.
    single_stacked: bool,
    wrapped_root: bool,
    maximized: bool,
    expanded: bool,
    close_empty_groups: bool,
    // Pinned tabs in a row of their own do not scroll with the others.
    pinned_row: bool,
    focus_recent: bool,
    sizing: splitting::Sizing,
    focused: usize,
    recent: Vec<usize>,
    // The last pane is shown above the others and has no place in the layout.
    above: bool,
    grids: windows::Grids,
    /// Editors inside of other tabs, with the tab around them.
    inner: Vec<[usize; 2]>,
}

fn root_stacked(layout: &Layout, single: bool, wrapped: bool) -> bool {
    match layout {
        Layout::Leaf => single,
        Layout::Split { stacked, .. } => *stacked ^ wrapped,
    }
}

impl Default for Groups {
    fn default() -> Self {
        Self {
            panes: vec![Pane {
                last_focus: 1,
                ..Default::default()
            }],
            layout: Layout::Leaf,
            single_stacked: true,
            wrapped_root: false,
            maximized: false,
            expanded: false,
            close_empty_groups: true,
            pinned_row: false,
            focus_recent: true,
            sizing: Default::default(),
            open_position: OpenPosition::Right,
            focused: 0,
            recent: Vec::new(),
            above: false,
            grids: Default::default(),
            inner: Vec::new(),
        }
    }
}

impl Groups {
    pub(super) fn closes_empty(&self) -> bool {
        self.close_empty_groups
    }

    pub(super) fn set_pinned_row(&mut self, separate: bool) {
        self.pinned_row = separate;
    }

    /// The first slot of the strip that scrolls.
    pub(super) fn first_loose(&self, group: usize) -> usize {
        let pane = &self.panes[group];
        if self.pinned_row && pane.pinned < pane.indices.len() {
            pane.pinned
        } else {
            0
        }
    }

    pub(super) fn reveal(&self, group: usize, slot: usize) {
        let pane = &self.panes[group];
        match slot.checked_sub(self.first_loose(group)) {
            Some(slot) => pane.scroll.scroll_to_item(slot),
            None => pane.pinned_scroll.scroll_to_item(slot),
        }
    }

    pub(super) fn set_close_empty(&mut self, enabled: bool) {
        self.close_empty_groups = enabled;
    }

    pub(super) fn root_stacked(&self) -> bool {
        root_stacked(&self.layout, self.single_stacked, self.wrapped_root)
    }

    #[cfg(any(test, feature = "smoke"))]
    pub(super) fn reserved_empty_groups(&self) -> Vec<usize> {
        self.panes
            .iter()
            .enumerate()
            .filter_map(|(i, pane)| (pane.reserved && pane.indices.is_empty()).then_some(i))
            .collect()
    }

    // Session recovery builds the grid before opening any files. Append
    // directly to the saved pane, even when all earlier panes are empty.
    pub(super) fn restore_tab(&mut self, group: usize, ix: usize) {
        let pane = &mut self.panes[group];
        pane.indices.push(ix);
        pane.mru.push(ix);
        pane.reserved = false;
    }

    // The new index has never belonged to a group. Insert it directly so
    // no temporary source pane entry can affect focus or close history.
    pub(super) fn insert_copy(&mut self, ix: usize, group: usize, slot: usize, pinned: bool) {
        self.changes();
        let pane = &mut self.panes[group];
        pane.reserved = false;
        let slot = pane.insert(ix, slot, pinned);
        pane.activate(slot);
    }

    fn locate(&self, ix: usize) -> Option<(usize, usize)> {
        let ix = self.outer(ix);
        self.panes.iter().enumerate().find_map(|(group, pane)| {
            pane.indices
                .iter()
                .position(|&i| i == ix)
                .map(|pos| (group, pos))
        })
    }

    pub(super) fn id(&self, group: usize) -> u64 {
        self.panes[group].id.0
    }

    pub(super) fn with_id(&self, id: u64) -> Option<usize> {
        self.panes.iter().position(|pane| pane.id.0 == id)
    }

    pub(super) fn group_of(&self, ix: usize) -> Option<usize> {
        self.locate(ix).map(|(group, _)| group)
    }

    pub(super) fn focused(&self) -> usize {
        self.focused
    }

    pub(super) fn is_in_corner(&self) -> bool {
        self.focused == self.layout.corner()
    }

    pub(super) fn selected(&self, group: usize) -> Option<usize> {
        let pane = self.panes.get(group)?;
        pane.indices.get(pane.selected).copied()
    }

    pub(super) fn indices(&self, group: usize) -> &[usize] {
        self.panes.get(group).map_or(&[], |pane| &pane.indices)
    }
    pub(super) fn pinned_count(&self, group: usize) -> usize {
        self.panes[group].pinned
    }

    pub(super) fn preview(&self, group: usize) -> Option<usize> {
        self.panes.get(group)?.preview
    }

    pub(super) fn is_preview(&self, ix: usize) -> bool {
        let ix = self.outer(ix);
        self.panes.iter().any(|pane| pane.preview == Some(ix))
    }

    pub(super) fn keep(&mut self, ix: usize) {
        let ix = self.outer(ix);
        if let Some(pane) = self.panes.iter_mut().find(|pane| pane.preview == Some(ix)) {
            pane.preview = None;
        }
    }

    // The new preview stays where new tabs go. The workbench decides whether
    // the old document is still safe to discard.
    pub(super) fn preview_tab(&mut self, ix: usize) -> Option<usize> {
        let (group, pos) = self.locate(ix)?;
        if pos < self.panes[group].pinned {
            return None;
        }
        let pane = &mut self.panes[group];
        let old = pane.preview.replace(ix).filter(|&old| old != ix)?;
        // It also takes the front, so that no neighbor gets there meanwhile.
        if pane.indices[pane.selected] == old {
            pane.activate(pos);
        }
        Some(old)
    }

    /// Files open beside a locked group, also if it is the only one.
    pub(super) fn locked(&self, group: usize) -> bool {
        !self.is_above(group) && self.panes.get(group).is_some_and(|pane| pane.locked)
    }

    pub(super) fn locked_focus(&self) -> bool {
        self.locked(self.focused)
    }

    pub(super) fn set_locked(&mut self, group: usize, locked: bool) {
        self.changes();
        if let Some(pane) = self.panes.get_mut(group) {
            pane.locked = locked;
        }
    }

    pub(super) fn locked_groups(&self) -> Vec<usize> {
        (0..self.columns())
            .filter(|&group| self.panes[group].locked)
            .collect()
    }

    /// Add an empty group without focusing it. It disappears again if no
    /// editor opens there.
    pub(super) fn add_placeholder(&mut self, after: usize, down: bool) -> usize {
        self.changes();
        if self.shares() {
            self.alone(after, false, |g, after| g.add_placeholder(after, down));
            return after + 1;
        }
        let above = self.above_focused();
        self.insert_pane(after, down, Pane::default());
        if self.focused > after && !above {
            self.focused += 1;
        }
        after + 1
    }

    pub(super) fn split(&self) -> bool {
        self.grid_len() > 1
    }

    pub(super) fn len(&self) -> usize {
        self.panes.len()
    }

    pub(super) fn scroll(&self, group: usize) -> &gpui::ScrollHandle {
        &self.panes[group].scroll
    }

    /// The widths of the tabs in a strip.
    pub(super) fn known_tabs(&self, group: usize) -> &super::view::far_tabs::Shared {
        &self.panes[group].known_tabs
    }

    pub(super) fn pinned_scroll(&self, group: usize) -> &gpui::ScrollHandle {
        &self.panes[group].pinned_scroll
    }

    pub(super) fn visible(&self, ix: usize) -> bool {
        let ix = self.outer(ix);
        (0..self.len()).any(|column| self.selected(column) == Some(ix))
    }

    pub(super) fn is_pinned(&self, ix: usize) -> bool {
        self.locate(ix)
            .is_some_and(|(g, pos)| pos < self.panes[g].pinned)
    }

    pub(super) fn set_pinned(&mut self, ix: usize, pinned: bool) {
        self.changes();
        let Some((g, pos)) = self.locate(ix) else {
            return;
        };
        let ix = self.outer(ix);
        let pane = &mut self.panes[g];
        if (pos < pane.pinned) == pinned {
            return;
        }
        let selected = pane.indices[pane.selected];
        pane.remove(pos);
        pane.insert(ix, pane.pinned, pinned);
        pane.selected = pane.indices.iter().position(|&i| i == selected).unwrap();
    }

    fn insert_pane(&mut self, after: usize, stacked: bool, pane: Pane) {
        self.changes();
        if self.shares() {
            return self.alone(after, false, |g, after| g.insert_pane(after, stacked, pane));
        }
        self.reset_sizing();
        self.layout.insert_group(after, stacked, true, self.sizing);
        let above = self.above_focused();
        self.panes.insert(after + 1, pane);
        self.focused += usize::from(above);
    }

    pub(super) fn split_tab(&mut self, ix: usize, stacked: bool) -> bool {
        self.changes();
        let ix = self.outer(ix);
        let Some((from, pos)) = self.locate(ix) else {
            return false;
        };
        if self.shares() {
            return self.alone(from, true, |g, _| g.split_tab(ix, stacked));
        }
        if self.is_above(from) || self.close_empty_groups && self.indices(from).len() < 2 {
            return false;
        }
        let pinned = usize::from(pos < self.panes[from].pinned);
        self.take_tab(from, pos);
        self.insert_pane(
            from,
            stacked,
            Pane {
                indices: vec![ix],
                mru: vec![ix],
                pinned,
                ..Default::default()
            },
        );
        self.focused = from + 1;
        self.record_group_focus();
        true
    }

    pub(super) fn set_open_position(&mut self, value: &str) {
        self.open_position = match value {
            "first" => OpenPosition::First,
            "left" => OpenPosition::Left,
            "last" => OpenPosition::Last,
            _ => OpenPosition::Right,
        };
    }

    pub(super) fn open_slot(&self, group: usize) -> usize {
        let pane = &self.panes[group];
        match self.open_position {
            OpenPosition::First => 0,
            OpenPosition::Left => pane.selected,
            OpenPosition::Right => (pane.selected + 1).min(pane.indices.len()),
            OpenPosition::Last => pane.indices.len(),
        }
    }

    // A fresh foreground editor has the next global index. Session restore,
    // background loads and explicit drops supply their own ordering.
    pub(super) fn position_new(&mut self, ix: usize, len: usize) {
        self.position_in(ix, len, self.focused);
    }

    /// An empty group that a new editor passes over must never have had it,
    /// or it would go away.
    pub(super) fn position_in(&mut self, ix: usize, len: usize, group: usize) {
        if len.checked_sub(1) != Some(ix) || self.known() != ix {
            return;
        }
        self.insert_new(ix, group, self.open_slot(group));
    }

    fn append_missing(&mut self, len: usize, background: bool) {
        self.changes();
        let mut known = self.known();
        if len < known {
            // A reset without individual remove notifications loses tab identity.
            *self = Self {
                close_empty_groups: self.close_empty_groups,
                focus_recent: self.focus_recent,
                sizing: self.sizing,
                open_position: self.open_position,
                ..Self::default()
            };
            known = 0;
        }
        if len == known {
            return;
        }
        let target = if self.above_focused() {
            self.main()
        } else if background && self.selected(self.focused).is_none() {
            let recent = self.recent_groups();
            recent
                .iter()
                .copied()
                .find(|&g| self.selected(g).is_some())
                .or_else(|| recent.into_iter().find(|&g| g != self.focused))
                .unwrap_or(self.focused)
        } else {
            self.focused
        };
        // Several that open at once stay in their order.
        let mut slot = self.open_slot(target);
        for ix in known..len {
            slot = self.insert_new(ix, target, slot) + 1;
        }
    }

    /// A new tab that nobody has seen yet. It returns its place.
    fn insert_new(&mut self, ix: usize, group: usize, slot: usize) -> usize {
        let pane = &mut self.panes[group];
        let slot = pane.insert(ix, slot, false);
        pane.add_inactive(ix);
        if pane.indices.len() > 1 && slot <= pane.selected {
            pane.selected += 1;
        }
        self.recent.insert(1.min(self.recent.len()), ix);
        slot
    }

    pub(super) fn sync_background(&mut self, len: usize) {
        self.append_missing(len, true);
    }

    pub(super) fn sync(&mut self, len: usize, active: usize) {
        self.append_missing(len, false);
        // An empty group can have keyboard focus while other groups hold tabs.
        if active != NO_EDITOR
            && let Some((group, pos)) = self.locate(active.min(len.saturating_sub(1)))
        {
            self.select_group(group);
            self.panes[group].activate(pos);
        }
    }

    fn collapse_empty(&mut self, group: usize) {
        self.changes();
        if self.is_above(group) {
            self.drop_above();
        } else if self.shares() && self.beside(group) == 1 {
            // A window goes with its last group.
            if self.indices(group).is_empty() {
                self.remove_window(self.window_of(group));
            }
        } else if self.shares() {
            self.alone(group, false, |g, group| g.collapse_empty(group));
        } else if self.split() && self.indices(group).is_empty() {
            self.reset_sizing();
            self.single_stacked = self.root_stacked();
            let old_axis = self.layout.root().0;
            let lost_focus = group == self.focused;
            self.layout.remove_group(group, self.sizing);
            self.panes.remove(group);
            if !self.split() || old_axis != self.layout.root().0 {
                self.wrapped_root = false;
            }
            if group < self.focused || self.focused == self.grid_len() {
                self.focused -= 1;
            }
            if lost_focus {
                // Skip untouched holes from sparse extension column requests.
                // Explicitly empty groups remain valid focus destinations.
                if let Some(next) = self.recent_groups().into_iter().find(|&i| {
                    let pane = &self.panes[i];
                    !pane.indices.is_empty() || pane.reserved
                }) {
                    self.focused = next;
                }
                self.record_group_focus();
            }
        }
    }

    fn take_tab(&mut self, group: usize, pos: usize) {
        self.changes();
        let pane = &mut self.panes[group];
        pane.depart(pos, self.focus_recent);
        if !self.close_empty_groups && pane.indices.is_empty() {
            pane.reserved = true;
        }
    }

    // Sparse ViewColumn requests can leave gaps. Trailing placeholders no
    // longer serve a purpose once the last populated group to their right
    // is closed. Keep interior group numbers stable until a real removal.
    fn close_after_departure(&mut self, group: usize, preserve_empty_focus: bool) {
        if self.is_above(group) {
            self.drop_above();
            return;
        }
        if !self.close_empty_groups && !self.is_compact(self.window_of(group)) {
            return;
        }
        if self.shares() && self.beside(group) == 1 {
            return self.collapse_empty(group);
        }
        if self.shares() {
            return self.alone(group, false, |g, group| {
                g.close_after_departure(group, preserve_empty_focus);
            });
        }
        self.collapse_empty(group);
        while self.split()
            && self
                .panes
                .get(self.grid_len() - 1)
                .is_some_and(|p| p.indices.is_empty() && !p.reserved)
        {
            self.collapse_empty(self.grid_len() - 1);
        }
        if !preserve_empty_focus
            && self.selected(self.focused).is_none()
            && !self.panes[self.focused].reserved
        {
            let next = (0..self.len())
                .filter(|&group| self.selected(group).is_some())
                .min_by_key(|group| group.abs_diff(self.focused))
                .unwrap_or(0);
            self.select_group(next);
        }
    }

    pub(super) fn close_empty(&mut self, group: usize) -> bool {
        self.changes();
        if self.shares() && group < self.columns() {
            if self.beside(group) == 1 && self.indices(group).is_empty() {
                return self.remove_window(self.window_of(group));
            }
            return self.alone(group, false, |g, group| g.close_empty(group));
        }
        if group >= self.grid_len() || !self.split() || !self.indices(group).is_empty() {
            return false;
        }
        self.collapse_empty(group);
        true
    }

    // Keep visit order independent from pinning, drag-and-drop and layout.
    // Only a foreground activation counts. Syncing a hidden model does not.
    pub(super) fn visited(&mut self, ix: usize) {
        self.changes();
        let ix = self.outer(ix);
        if self.recent.first() != Some(&ix) && self.locate(ix).is_some() {
            self.recent.retain(|entry| *entry != ix);
            self.recent.insert(0, ix);
        }
    }

    pub(super) fn editor_order(&self, order: super::editor_switch::Order) -> Vec<usize> {
        use super::editor_switch::Order;
        if order == Order::Group {
            return self.recent_editors(self.focused).to_vec();
        }
        let panes = self.panes.iter();
        let mut visible: Vec<_> = panes
            .flat_map(|pane| pane.indices.iter().copied())
            .collect();
        if order == Order::Recent {
            let mut rank = vec![usize::MAX; self.known()];
            for (position, ix) in self.recent.iter().enumerate() {
                rank[*ix] = position;
            }
            visible.sort_by_key(|ix| rank[*ix]);
        }
        visible
    }

    pub(super) fn removed(&mut self, ix: usize) -> usize {
        self.changes();
        let focused = &self.panes[self.focused];
        let preserve_empty_focus =
            !self.close_empty_groups || (focused.reserved && focused.indices.is_empty());
        if self.removed_inner(ix) {
            self.renumber(ix);
        } else if let Some((group, pos)) = self.locate(ix) {
            self.take_tab(group, pos);
            self.recent.retain(|entry| *entry != ix);
            self.renumber(ix);
            self.close_after_departure(group, preserve_empty_focus);
        }
        self.selected(self.focused).unwrap_or_else(|| {
            if self.panes.iter().any(|p| !p.indices.is_empty()) {
                NO_EDITOR
            } else {
                0
            }
        })
    }

    // Extension columns are zero-based. Like Code - OSS, materialize gaps
    // up to ViewColumn.Nine, and fall back to Beside for missing larger
    // columns. Reuse a single model without collapsing a source pane that
    // would renumber the requested target.
    pub(super) fn existing_column(&self, column: i32, down: bool) -> Option<usize> {
        match column {
            0.. if (column as usize) < self.len() => Some(column as usize),
            0..=8 => None,
            -2 | 0.. => {
                let first = self.grid().start;
                let next = self.layout.neighbor(self.main() - first, down);
                next.map(|group| group + first)
            }
            _ => Some(self.focused),
        }
    }

    pub(super) fn place_column(&mut self, ix: usize, column: i32, down: bool) {
        let ix = self.outer(ix);
        if self.locate(ix).is_none() {
            return;
        }
        if column < 0 && column != -2 {
            return;
        }
        let target = self.existing_column(column, down).unwrap_or_else(|| {
            if (0..=8).contains(&column) {
                let target = column as usize;
                while self.columns() <= target {
                    self.insert_pane(self.columns() - 1, down, Pane::default());
                }
                target
            } else {
                let main = self.main();
                self.insert_pane(main, down, Pane::default());
                main + 1
            }
        });
        let (from, pos) = self.locate(ix).expect("placing an existing editor");
        self.select_group(target);
        if from == target {
            self.panes[from].activate(pos);
            return;
        }
        let pinned = pos < self.panes[from].pinned;
        self.take_tab(from, pos);
        let slot = self.open_slot(target);
        let pane = &mut self.panes[target];
        let inserted = pane.insert(ix, slot, pinned);
        pane.activate(inserted);
        if from > target {
            self.close_after_departure(from, false);
        }
    }

    // The tab RPC appends a fresh pane for Beside, even if a neighbor
    // exists. Explicit columns through Nine first materialize any gaps.
    pub(super) fn tab_destination(&mut self, column: i32, down: bool) -> Option<usize> {
        let (target, stacked) = match column {
            -1 => return Some(self.focused),
            0.. if (column as usize) < self.len() => return Some(column as usize),
            0..=8 => (column as usize, down),
            _ => (self.grid().end, column == -2 && down),
        };
        if target >= 64 {
            return None;
        }
        if column == -2 || column > 8 {
            self.insert_pane(target - 1, stacked, Pane::default());
        }
        while self.columns() <= target {
            self.insert_pane(self.columns() - 1, stacked, Pane::default());
        }
        Some(target)
    }

    // The caller discards the redundant source view after reusing a sibling
    // in the destination. This keeps the writable document and undo intact.
    pub(super) fn move_tab(
        &mut self,
        ix: usize,
        target: usize,
        slot: usize,
        sibling: Option<usize>,
        preserve_focus: bool,
    ) {
        let (from, pos) = self.locate(ix).unwrap();
        if from == target {
            let pane = &mut self.panes[from];
            pane.reorder(pos, slot);
            let selected = pane.selected;
            if pane.indices[selected] == ix {
                self.reveal(from, selected);
            }
            return;
        }
        let pinned = pos < self.panes[from].pinned || slot < self.panes[target].pinned;
        let inserted = if let Some(other) = sibling {
            let (_, position) = self.locate(other).unwrap();
            self.panes[target].reorder(position, slot);
            self.keep(other);
            if pinned {
                self.set_pinned(other, true);
            }
            self.locate(other).unwrap().1
        } else {
            self.take_tab(from, pos);
            let pane = &mut self.panes[target];
            pane.insert(ix, slot.min(pane.indices.len()), pinned)
        };
        self.panes[target].activate(inserted);
        self.reveal(target, inserted);
        if !preserve_focus {
            self.select_group(target);
        }
        if sibling.is_none() {
            self.close_after_departure(from, preserve_focus);
        }
    }

    // Slots are gaps in the strip before the source tab is removed.
    pub(super) fn insert_at(&mut self, ix: usize, group: usize, slot: usize) -> bool {
        self.changes();
        let ix = self.outer(ix);
        let Some((from, pos)) = self.locate(ix) else {
            return false;
        };
        if group >= self.len() || slot > self.indices(group).len() {
            return false;
        }
        let destination = slot - usize::from(group == from && slot > pos);
        let pinned = pos < self.panes[from].pinned;
        if from == group {
            self.panes[from].remove(pos);
        } else {
            self.take_tab(from, pos);
        }
        let target = &mut self.panes[group];
        let inserted = target.insert(ix, destination, pinned);
        target.activate(inserted);
        self.select_group(group);
        self.close_after_departure(from, false);
        true
    }

    // Recreate a collapsed pane only when the surviving split tree is unchanged.
    // Never undo a layout edit made after the editor closed.
    pub(super) fn restore_split(&mut self, ix: usize, group: usize, layout: Layout) {
        self.changes();
        if self.shares() {
            let first = self.grid().start;
            return self.alone(self.main(), true, |g, _| {
                if group >= first {
                    g.restore_split(ix, group - first, layout);
                }
            });
        }
        if group > self.grid_len() || layout.count() != self.grid_len() + 1 {
            return;
        }
        let mut remaining = layout.clone();
        remaining.remove_group(group, self.sizing);
        if remaining != self.layout {
            return;
        }
        let Some((from, pos)) = self.locate(ix) else {
            return;
        };
        if self.close_empty_groups && self.indices(from).len() < 2 {
            return;
        }
        self.reset_sizing();
        self.take_tab(from, pos);
        self.panes.insert(
            group,
            Pane {
                indices: vec![ix],
                mru: vec![ix],
                ..Default::default()
            },
        );
        self.focused = group;
        self.record_group_focus();
        self.layout = layout;
    }

    // Reuse groups in grid order. Only surplus groups move their editors,
    // and only into the last surviving pane. A move promotes its previews.
    pub(super) fn apply_layout(&mut self, layout: Layout, root_stacked: bool) {
        self.changes();
        if self.shares() {
            return self.alone(self.main(), true, |g, _| {
                g.apply_layout(layout, root_stacked)
            });
        }
        let above = self.lift_above();
        self.reset_sizing();
        let count = layout.count();
        if count < self.len() {
            let last = count - 1;
            let selected = if self.focused >= count {
                self.selected(self.focused).or_else(|| self.selected(last))
            } else {
                self.selected(last)
            };
            let surplus = self.panes.split_off(count);
            let target = &mut self.panes[last];
            for mut pane in surplus {
                target.indices.splice(
                    target.pinned..target.pinned,
                    pane.indices.drain(..pane.pinned),
                );
                target.pinned += pane.pinned;
                target.indices.append(&mut pane.indices);
                target.mru.append(&mut pane.mru);
            }
            let slot = selected
                .and_then(|ix| target.indices.iter().position(|&i| i == ix))
                .unwrap_or(0);
            target.activate(slot);
            self.select_group(self.focused.min(last));
        } else {
            self.panes.resize_with(count, Pane::default);
        }
        for pane in &mut self.panes {
            pane.reserved = count > 1 && pane.indices.is_empty();
        }
        self.single_stacked = root_stacked;
        self.wrapped_root = count > 1 && root_stacked != layout.root().0;
        self.layout = layout;
        self.lower_above(above);
    }

    pub(super) fn merge(&mut self) {
        self.apply_layout(Layout::Leaf, self.root_stacked());
    }

    /// Take every tab out of its group, to place all of them anew.
    /// Other windows have to be opened again.
    pub(super) fn clear(&mut self) -> Vec<usize> {
        self.changes();
        let mut others = vec![];
        for window in self.windows().skip(1).collect::<Vec<_>>() {
            for group in self.groups_in(window) {
                others.append(&mut std::mem::take(&mut self.panes[group]).indices);
            }
            self.remove_window(window);
        }
        self.merge();
        let mut all = std::mem::take(&mut self.panes[0]).indices;
        all.append(&mut others);
        all
    }

    pub(super) fn snapshot(&self) -> Value {
        Value::Array(
            (0..self.len())
                .map(|group| {
                    let own = self.indices(group).iter();
                    let mut entry = json!({
                        "id": group + 1,
                        "active": self.selected(group).map_or(-1, |ix| self.public(ix) as i64),
                        "indices": own.map(|ix| self.public(*ix)).collect::<Vec<_>>(),
                        "pinned": self.panes[group].pinned,
                    });
                    if let Some(ix) = self.preview(group) {
                        entry["preview"] = self.public(ix).into();
                    }
                    entry
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Layout {
        let mut grid = Layout::Leaf;
        grid.divide(0, false);
        grid.divide(0, true);
        grid.divide(2, true);
        grid.resize(2, 0.7);
        grid
    }

    #[test]
    fn borders_in_one_line_of_a_square_belong_together() {
        let mut square = grid();
        let twins = |layout: &Layout| [1, 2, 3].map(|gap| layout.twin_of(gap));
        assert_eq!(twins(&square), [Some(3), None, Some(1)]);
        square.resize(1, 0.4);
        assert_eq!(twins(&square), [None; 3]);
        square.resize(3, 0.4);
        assert_eq!(twins(&square), [Some(3), None, Some(1)]);
        square.transpose();
        assert_eq!(twins(&square), [Some(3), None, Some(1)]);
        square.divide(3, false);
        assert_eq!(twins(&square)[..2], [None; 2]);
    }

    #[test]
    fn reducing_layout_merges_only_the_tail_without_changing_mru() {
        use crate::workbench::editor_switch::Order::Recent;
        for active in [0, 6] {
            let mut g = Groups::default();
            g.sync(8, 0);
            g.apply_layout(grid(), false);
            for ix in 2..8 {
                assert!(g.move_to(ix, ix / 2));
            }
            for ix in [3, 4, 7] {
                g.set_pinned(ix, true);
            }
            for ix in [2, 5, 6] {
                g.preview_tab(ix);
            }
            g.sync(8, 2);
            g.sync(8, active);
            for ix in (0..8).chain([active]) {
                g.visited(ix);
            }
            let recent = g.editor_order(Recent);
            let mut rows = Layout::Leaf;
            rows.divide(0, true);
            g.apply_layout(rows, true);
            assert_eq!(g.indices(0), [0, 1]);
            assert_eq!(g.indices(1), [3, 4, 7, 2, 5, 6]);
            assert_eq!(g.pinned_count(1), 3);
            assert_eq!(g.preview(1), Some(2));
            assert!(!g.is_preview(5) && !g.is_preview(6));
            assert_eq!(g.selected(1), Some(if active == 0 { 2 } else { 6 }));
            assert_eq!(g.selected(g.focused()), Some(active));
            assert_eq!(g.editor_order(Recent), recent);
        }
    }

    #[test]
    fn explicit_slots_survive_reorders_closes_and_sparse_column_cleanup() {
        let mut g = Groups::default();
        g.sync(3, 0);
        g.apply_layout(grid(), false);
        assert!(g.move_active_to_group(0, 1));
        g.removed(2);
        assert_eq!(g.layout, grid());
        g.place_column(1, 6, false);
        assert_eq!(g.len(), 7);
        g.removed(1);
        assert_eq!(g.layout, grid());
        assert_eq!(g.reserved_empty_groups(), [1, 2, 3]);
        assert!(g.close_empty(1));
        assert_eq!(g.reserved_empty_groups(), [1, 2]);
        assert_eq!(g.len(), 3);
    }

    #[test]
    fn empty_and_single_branch_roots_keep_their_axis() {
        let mut g = Groups::default();
        assert!(g.root_stacked());
        g.apply_layout(Layout::Leaf, false);
        assert!(!g.root_stacked());
        g.apply_layout(grid(), true);
        assert!(g.root_stacked());
        assert_eq!(g.reserved_empty_groups(), [0, 1, 2, 3]);
        g.layout.transpose();
        assert!(!g.root_stacked());
        g.merge();
        assert_eq!(g.len(), 1);
        assert!(!g.root_stacked());
        g.apply_layout(grid(), false);
        assert!(!g.root_stacked());
    }

    #[test]
    fn editor_order_tracks_activation_and_survives_reorder_split_and_close() {
        use crate::workbench::editor_switch::Order::*;
        let mut g = Groups::default();
        g.sync(4, 0);
        for ix in [1, 2, 1, 0] {
            g.visited(ix);
        }
        assert_eq!(g.editor_order(Recent), [0, 1, 2, 3]);
        g.set_pinned(2, true);
        assert_eq!(g.editor_order(Appearance), [2, 0, 1, 3]);
        assert_eq!(g.editor_order(Recent), [0, 1, 2, 3]);
        assert!(g.split_tab(1, false));
        g.visited(1);
        assert_eq!(g.editor_order(Group), [1]);
        assert_eq!(g.editor_order(Appearance), [2, 0, 3, 1]);
        assert_eq!(g.editor_order(Recent), [1, 0, 2, 3]);
        g.removed(0);
        assert_eq!(g.editor_order(Recent), [0, 1, 2]);
        assert_eq!(g.editor_order(Group), [0]);
        g.sync(4, 1);
        g.visited(1);
        // The fourth tab opened in the other group, behind the one that was in front.
        assert_eq!(g.editor_order(Group), [1, 2]);
        assert_eq!(g.editor_order(Recent), [1, 0, 3, 2]);
        g.restore_visits();
        assert_eq!(g.editor_order(Recent), [1, 2, 0, 3]);
        // Several that open behind the active one stay in their order.
        g.sync(6, 1);
        assert_eq!(g.editor_order(Appearance), [1, 4, 5, 2, 0, 3]);
        assert_eq!(g.editor_order(Recent), [1, 5, 4, 2, 0, 3]);
    }

    #[test]
    fn absolute_columns_can_skip_groups_and_beside_tracks_the_active_editor() {
        let mut groups = Groups::default();
        groups.sync(4, 0);
        groups.set_pinned(1, true);
        groups.place_column(1, 3, false);
        assert_eq!(groups.len(), 4);
        assert_eq!(groups.snapshot()[2]["active"], -1);
        assert_eq!(groups.selected(3), Some(1));
        assert!(groups.is_pinned(1));
        groups.place_column(2, -2, false);
        assert_eq!(groups.selected(4), Some(2));
        groups.sync(4, 0);
        groups.place_column(3, -2, false);
        assert_eq!(groups.selected(1), Some(3));
        assert_eq!(groups.len(), 5);
        assert!(!groups.close_empty(1));
        assert!(groups.close_empty(2));
        assert_eq!(groups.selected(2), Some(1));
        assert_eq!(groups.layout.count(), 4);
        groups.place_column(3, i32::MAX, false);
        assert_eq!(groups.group_of(3), Some(2));
        assert_eq!(groups.len(), 4);
    }

    #[test]
    fn the_corner_is_above_and_to_the_right() {
        let mut layout = Layout::Leaf;
        assert_eq!(layout.corner(), 0);
        layout.divide(0, false);
        assert_eq!(layout.corner(), 1);
        layout.divide(1, true);
        assert_eq!(layout.corner(), 1);
        layout.divide(1, false);
        assert_eq!(layout.corner(), 2);
    }

    #[test]
    fn beside_follows_the_configured_axis_in_nested_groups() {
        let mut g = Groups::default();
        g.sync(4, 0);
        g.place_column(1, 1, true);
        g.sync(4, 0);
        g.place_column(2, -2, false);
        assert_eq!(g.len(), 3);
        assert_eq!(g.group_of(1), Some(2));
        assert_eq!(g.group_of(2), Some(1));
        g.sync(4, 0);
        g.place_column(3, -2, true);
        assert_eq!(g.group_of(3), Some(2));
        assert_eq!(g.len(), 3);
    }

    #[test]
    fn sparse_moves_preserve_the_requested_column_and_clean_up_empty_groups() {
        let mut g = Groups::default();
        g.sync(1, 0);
        g.place_column(0, 8, false);
        assert_eq!(g.focused(), 8);
        assert_eq!(g.len(), 9);
        assert!(g.indices(0).is_empty());
        g.place_column(0, 0, false);
        assert_eq!(g.len(), 1);
        assert_eq!(g.layout, Layout::Leaf);
        g.sync(2, 0);
        g.place_column(1, 5, false);
        assert_eq!(g.removed(1), 0);
        assert_eq!(g.focused(), 0);
        assert_eq!(g.len(), 1);
        g.place_column(0, 2, false);
        assert_eq!(g.removed(0), 0);
        assert_eq!(g.len(), 1);
        assert_eq!(g.layout, Layout::Leaf);
    }

    #[test]
    fn previews_open_like_other_tabs_and_stay_local_to_each_group() {
        let mut groups = Groups::default();
        groups.sync(5, 0);
        groups.split_tab(4, false);
        assert_eq!(groups.preview_tab(4), None);
        assert_eq!(groups.preview_tab(1), None);
        assert_eq!(groups.preview_tab(3), Some(1));
        groups.removed(1);
        assert_eq!(groups.indices(0), [0, 1, 2]);
        assert_eq!(groups.snapshot()[0]["preview"], 2);
        assert_eq!(groups.preview(1), Some(3));
        groups.set_pinned(2, true);
        assert!(!groups.is_preview(2));
        assert_eq!(groups.preview_tab(2), None);
        assert!(!groups.is_preview(2));
        groups.move_to(3, 0);
        assert!(!groups.is_preview(3));
        groups.preview_tab(1);
        groups.keep(1);
        assert_eq!(groups.preview(0), None);
    }

    #[test]
    fn pins_follow_tab_identity_across_drag_split_merge_and_close() {
        let mut groups = Groups::default();
        groups.sync(5, 2);
        groups.set_pinned(3, true);
        groups.set_pinned(1, true);
        assert_eq!(groups.indices(0), [3, 1, 0, 2, 4]);
        assert_eq!(groups.selected(0), Some(2));
        assert!(groups.insert_at(4, 0, 0));
        assert_eq!(groups.indices(0), [3, 1, 4, 0, 2]);
        assert!(groups.split_tab(1, false));
        assert!(groups.is_pinned(1));
        groups.move_to(2, 1);
        groups.insert_at(3, 1, 2);
        assert_eq!(groups.indices(1), [1, 3, 2]);
        groups.merge();
        assert_eq!(groups.indices(0), [1, 3, 4, 0, 2]);
        assert_eq!(groups.selected(0), Some(3));
        groups.set_pinned(1, false);
        assert_eq!(groups.indices(0), [3, 1, 4, 0, 2]);
        assert!(!groups.is_pinned(1));
        groups.removed(0);
        assert!(groups.is_pinned(2));
        assert_eq!(groups.snapshot()[0]["pinned"], 1);
        groups.removed(2);
        assert_eq!(groups.snapshot()[0]["pinned"], 0);
    }

    #[test]
    fn fresh_tabs_follow_the_open_position_and_respect_the_pinned_prefix() {
        for (position, order) in [
            ("right", [0, 1, 3, 2]),
            ("left", [0, 3, 1, 2]),
            ("first", [3, 0, 1, 2]),
            ("last", [0, 1, 2, 3]),
        ] {
            let mut groups = Groups::default();
            groups.sync(3, 1);
            groups.set_open_position(position);
            groups.position_new(3, 4);
            assert_eq!(groups.selected(0), Some(1));
            groups.sync(4, 3);
            groups.position_new(3, 4);
            assert_eq!(groups.indices(0), order);
        }
        let mut groups = Groups::default();
        groups.sync(3, 0);
        groups.set_pinned(0, true);
        groups.set_pinned(1, true);
        groups.set_open_position("first");
        groups.position_new(3, 4);
        groups.sync(4, 3);
        assert_eq!(groups.indices(0), [0, 1, 3, 2]);
        assert!(!groups.is_pinned(3));
        groups.place_column(3, -2, false);
        groups.place_column(2, 1, false);
        assert_eq!(groups.indices(1), [2, 3]);
    }

    #[test]
    fn reorder_and_transfer_tabs_without_changing_global_indices() {
        let mut g = Groups::default();
        g.sync(4, 0);
        assert!(g.insert_at(0, 0, 3));
        assert_eq!(g.indices(0), &[1, 2, 0, 3]);
        assert!(g.move_active_to_group(0, 1));
        assert_eq!(g.indices(0), &[1, 0, 2, 3]);
        assert!(g.split_tab(1, false));
        assert!(g.insert_at(3, 1, 0));
        assert_eq!(g.indices(1), &[3, 1]);
        assert!(g.insert_at(2, 1, 1));
        assert!(!g.insert_at(0, 1, 9));
        assert!(g.insert_at(0, 1, 2));
        assert_eq!(g.indices(0), &[3, 2, 0, 1]);
        assert_eq!(g.selected(0), Some(0));
        assert!(!g.split());
    }

    #[test]
    fn nested_dividers_survive_pruning_and_reindexing() {
        let mut g = Groups::default();
        g.sync(6, 5);
        assert!(g.split_tab(5, false));
        assert!(g.split_tab(4, true));
        assert!(g.split_tab(3, false));
        g.layout.resize(3, 0.61);
        g.layout.resize(2, 0.32);
        assert_eq!(g.layout.root(), (false, 0.61));
        assert_eq!(g.layout.minimum(), [570., 220.]);
        assert_eq!(g.len(), 4);
        assert_eq!(g.indices(0), &[0, 1, 2]);
        g.sync(6, 5);
        assert_eq!(g.removed(3), 4);
        assert_eq!(g.focused(), 2);
        assert_eq!(g.layout.count(), 3);
        assert_eq!(g.layout.root(), (false, 0.61));
        g.layout.transpose();
        assert_eq!(g.layout.root(), (true, 0.61));
        assert_eq!(g.removed(4), 3);
        assert_eq!(g.layout.root(), (false, 0.32));
        g.merge();
        assert_eq!(g.indices(0), &[0, 1, 2, 3]);
        assert_eq!(g.layout, Layout::Leaf);
    }

    #[test]
    fn empty_reset_and_invalid_moves() {
        let mut g = Groups::default();
        g.sync(0, 5);
        let empty = json!([{"id":1,"active":-1,"indices":[],"pinned":0}]);
        assert_eq!(g.snapshot(), empty);
        assert!(!g.move_to(0, 1));
        g.sync(1, 0);
        assert!(!g.move_to(0, 1));
        assert!(!g.move_to(0, 2));
        assert!(!g.move_to(1, 0));
        assert_eq!(g.group_of(0), Some(0));
        assert_eq!(g.group_of(1), None);
        assert_eq!(g.removed(0), 0);
        assert_eq!(g.snapshot(), empty);
        g.sync(2, 1);
        assert!(g.move_to(1, 1));
        g.sync(0, 0);
        assert_eq!(g.snapshot(), empty);
        assert_eq!(g.focused(), 0);
    }

    #[test]
    fn appended_tabs_follow_focus_and_each_pane_remembers_its_selection() {
        let mut g = Groups::default();
        g.sync(4, 2);
        assert!(g.move_to(0, 1));
        assert_eq!(g.selected(0), Some(2));
        g.sync(6, 5);
        assert_eq!(g.focused(), 1);
        assert_eq!(g.group_of(4), Some(1));
        g.sync(7, 1);
        assert_eq!(g.focused(), 0);
        assert_eq!(
            g.snapshot(),
            json!([
                {"id":1,"active":1,"indices":[1,2,3],"pinned":0},
                {"id":2,"active":5,"indices":[0,4,5,6],"pinned":0}
            ])
        );
        assert!(g.move_to(4, 1));
        assert_eq!(g.focused(), 1);
        assert_eq!(g.indices(1), &[0, 4, 5, 6]);
        assert_eq!(g.selected(1), Some(4));
    }

    #[test]
    fn close_in_either_group_reindexes_without_stealing_focus() {
        let mut g = Groups::default();
        g.set_focus_recent(false);
        g.sync(6, 2);
        assert!(g.move_to(1, 1));
        assert!(g.move_to(4, 1));
        // Closing the left selection picks its neighbor while the right stays active.
        assert_eq!(g.removed(2), 3);
        assert_eq!(g.indices(0), &[0, 2, 4]);
        assert_eq!(g.selected(0), Some(2));
        assert_eq!(g.indices(1), &[1, 3]);
        assert_eq!(g.focused(), 1);
        // Close the last tab in the right strip, then its only remaining tab.
        assert_eq!(g.removed(3), 1);
        assert_eq!(g.removed(1), 1);
        assert!(!g.split());
        assert_eq!(g.indices(0), &[0, 1, 2]);
        assert_eq!(g.focused(), 0);
        assert_eq!(g.removed(0), 0);
        assert_eq!(g.selected(0), Some(0));
    }

    #[test]
    fn closing_or_moving_the_last_left_tab_promotes_the_right_strip() {
        let mut g = Groups::default();
        g.sync(3, 0);
        assert!(g.move_to(2, 1));
        assert!(g.move_to(1, 1));
        assert_eq!(g.removed(0), 0);
        assert_eq!(g.indices(0), &[1, 0]);
        assert!(!g.split());
        assert!(g.move_to(0, 1));
        assert!(g.move_to(1, 1));
        assert_eq!(g.indices(0), &[0, 1]);
        assert_eq!(g.selected(0), Some(1));
        assert_eq!(g.focused(), 0);
        assert!(!g.split());
    }

    #[test]
    fn merge_preserves_visual_order_and_active_tab_from_either_side() {
        for active in [2, 3] {
            let mut g = Groups::default();
            g.sync(5, 0);
            assert!(g.move_to(3, 1));
            assert!(g.move_to(0, 1));
            g.sync(5, active);
            g.merge();
            g.merge();
            assert_eq!(g.indices(0), &[1, 2, 4, 3, 0]);
            assert_eq!(g.selected(0), Some(active));
            assert_eq!(g.selected(1), None);
            assert!(!g.split());
            assert_eq!(g.focused(), 0);
        }
    }
}
