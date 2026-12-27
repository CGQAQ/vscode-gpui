//! A comparison can have a text editor inside of it, or two pages of an
//! extension. Those are tabs like any other, but no strip shows them: they
//! count as the tab around them.
use super::Groups;

impl Groups {
    /// How many tabs are in a strip or inside of another tab.
    pub(super) fn known(&self) -> usize {
        self.panes.iter().map(|p| p.indices.len()).sum::<usize>() + self.inner.len()
    }

    /// The tab in the strip that stands for this one.
    pub(in crate::workbench) fn outer(&self, ix: usize) -> usize {
        let own = self.inner.iter().find(|[inner, _]| *inner == ix);
        own.map_or(ix, |[_, outer]| *outer)
    }

    /// The editor inside of a tab.
    pub(in crate::workbench) fn inner(&self, ix: usize) -> Option<usize> {
        let own = self.inner.iter().find(|[_, outer]| *outer == ix);
        own.map(|[inner, _]| *inner)
    }

    /// All editors inside of a tab. The first one is the modified side of two
    /// pages, or the one of two texts that is on the screen.
    pub(in crate::workbench) fn inside(&self, ix: usize) -> impl Iterator<Item = usize> {
        let own = self.inner.iter().filter(move |[_, outer]| *outer == ix);
        own.map(|[inner, _]| *inner)
    }

    /// The tab with the text of this one, which can be itself.
    pub(in crate::workbench) fn text_tab(&self, ix: usize) -> usize {
        self.inner(ix).unwrap_or(ix)
    }

    /// The tab with the text that a group shows.
    pub(in crate::workbench) fn showing(&self, group: usize) -> Option<usize> {
        Some(self.text_tab(self.selected(group)?))
    }

    /// The number of a tab for extensions, which don't know the inner ones.
    pub(in crate::workbench) fn public(&self, ix: usize) -> usize {
        let before = self.inner.iter().filter(|[inner, _]| *inner < ix);
        ix - before.count()
    }

    /// The tab around this one, if it is an editor inside of it.
    pub(in crate::workbench) fn is_inner(&self, ix: usize) -> bool {
        self.outer(ix) != ix
    }

    /// The newest tab goes into another one. It has not been in a strip.
    pub(in crate::workbench) fn put_inside(&mut self, ix: usize, outer: usize) {
        assert_eq!(self.known(), ix, "only a new tab can go into another one");
        self.restore_inside(ix, outer);
    }

    /// The same for one of two pages. The modified side comes first.
    pub(in crate::workbench) fn put_side(&mut self, ix: usize, outer: usize, modified: bool) {
        assert_eq!(self.known(), ix, "only a new tab can go into another one");
        let at = if modified { 0 } else { self.inner.len() };
        self.inner.insert(at, [ix, outer]);
    }

    /// An inner editor comes on the screen in place of another one.
    pub(in crate::workbench) fn lead_inside(&mut self, ix: usize) {
        if let Some(at) = self.inner.iter().position(|[inner, _]| *inner == ix) {
            let own = self.inner.remove(at);
            self.inner.insert(0, own);
        }
    }

    /// The same while tabs come back that are not all in a group yet.
    pub(in crate::workbench) fn restore_inside(&mut self, ix: usize, outer: usize) {
        self.inner.push([ix, outer]);
    }

    /// An inner editor gets a place of its own beside its tab.
    pub(in crate::workbench) fn take_outside(&mut self, ix: usize) {
        let Some((group, position)) = self.locate(ix) else {
            return;
        };
        let count = self.inner.len();
        self.inner.retain(|[inner, _]| *inner != ix);
        if self.inner.len() < count {
            let pane = &mut self.panes[group];
            let slot = pane.insert(ix, position + 1, false);
            pane.add_inactive(ix);
            if slot <= pane.selected {
                pane.selected += 1;
            }
        }
    }

    /// Forget an inner editor that is gone. False if this was none.
    pub(super) fn removed_inner(&mut self, ix: usize) -> bool {
        let count = self.inner.len();
        self.inner.retain(|[inner, _]| *inner != ix);
        self.inner.len() < count
    }

    /// A tab is gone, so all after it have another number.
    pub(super) fn renumber(&mut self, gone: usize) {
        let next = |ix: &mut usize| *ix -= usize::from(*ix > gone);
        self.recent.iter_mut().for_each(next);
        self.inner.iter_mut().flatten().for_each(next);
        for pane in &mut self.panes {
            pane.preview.iter_mut().for_each(next);
            pane.indices.iter_mut().for_each(next);
            pane.mru.iter_mut().for_each(next);
            pane.chosen.each(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::editor_switch::Order;

    /// Three tabs, and an editor in the second one that has the focus.
    fn groups() -> Groups {
        let mut groups = Groups::default();
        groups.sync(3, 1);
        groups.put_inside(3, 1);
        groups.sync(4, 3);
        groups
    }

    #[test]
    fn an_inner_editor_counts_as_the_tab_around_it() {
        let mut groups = groups();
        assert_eq!(groups.indices(0), [0, 1, 2]);
        assert_eq!(groups.selected(0), Some(1));
        assert_eq!((groups.outer(3), groups.outer(1)), (1, 1));
        assert_eq!((groups.inner(1), groups.inner(2)), (Some(3), None));
        assert_eq!(groups.group_of(3), Some(0));
        assert!(groups.visible(3) && !groups.visible(2));
        groups.set_pinned(3, true);
        assert!(groups.is_pinned(1) && groups.is_pinned(3));
        groups.visited(2);
        groups.visited(3);
        assert_eq!(groups.editor_order(Order::Recent)[..2], [1, 2]);
        // The text is in the inner editor, which extensions don't count.
        assert_eq!([0, 1, 2].map(|ix| groups.text_tab(ix)), [0, 3, 2]);
        assert_eq!(groups.showing(0), Some(3));
        // A tab that opens later is beside the comparison.
        groups.position_new(4, 5);
        groups.sync(5, 4);
        assert_eq!([2, 4].map(|ix| groups.public(ix)), [2, 3]);
        assert_eq!(groups.indices(0), [1, 4, 0, 2]);
        assert!(!groups.visible(3));
    }

    #[test]
    fn numbers_stay_right_when_tabs_close() {
        let mut groups = groups();
        groups.sync(5, 4);
        groups.removed(0);
        assert_eq!((groups.outer(2), groups.inner(0)), (0, Some(2)));
        assert_eq!(groups.indices(0), [0, 3, 1]);
        // The editor goes before the tab around it.
        assert_eq!(groups.removed(2), 2);
        assert_eq!(groups.inner(0), None);
        assert_eq!(groups.indices(0), [0, 2, 1]);
        groups.sync(3, 0);
        assert_eq!(groups.indices(0), [0, 2, 1]);
    }

    #[test]
    fn two_pages_are_in_one_tab() {
        let mut groups = Groups::default();
        groups.sync(2, 1);
        groups.put_side(2, 1, false);
        assert_eq!(groups.inner(1), Some(2));
        groups.put_side(3, 1, true);
        assert_eq!((groups.inner(1), groups.known()), (Some(3), 4));
        assert_eq!(Vec::from_iter(groups.inside(1)), [3, 2]);
        assert_eq!([2, 3].map(|ix| groups.outer(ix)), [1, 1]);
        groups.removed(2);
        assert_eq!(Vec::from_iter(groups.inside(1)), [2]);
    }

    #[test]
    fn an_editor_leaves_its_tab() {
        let mut groups = groups();
        groups.take_outside(3);
        assert_eq!(groups.indices(0), [0, 1, 3, 2]);
        assert_eq!((groups.selected(0), groups.outer(3)), (Some(1), 3));
        groups.take_outside(3);
        groups.sync(4, 3);
        assert_eq!(groups.indices(0), [0, 1, 3, 2]);
        assert_eq!(groups.selected(0), Some(3));
    }
}
