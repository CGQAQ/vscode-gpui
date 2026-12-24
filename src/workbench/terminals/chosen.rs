//! Several terminals of the list at once, and the commands for them.
use super::{list::ListAction, *};
use gpui::{App, ClickEvent, KeyDownEvent};

/// Rows that are chosen together. Empty as long as only one is.
#[derive(Default)]
pub(super) struct Chosen {
    ids: Vec<Id>,
    /// Where a range begins.
    from: Option<Id>,
}

impl Chosen {
    pub fn contains(&self, id: Id) -> bool {
        self.ids.contains(&id)
    }

    pub fn only(&mut self, id: Id) {
        self.ids.clear();
        self.from = Some(id);
    }

    /// Add a row to the others or take it out.
    fn toggle(&mut self, id: Id, at: Option<Id>) {
        if self.ids.is_empty() {
            self.ids.extend(at);
        }
        match self.ids.iter().position(|other| *other == id) {
            Some(ix) if self.ids.len() > 1 => {
                self.ids.remove(ix);
            }
            Some(_) => {}
            None => self.ids.push(id),
        }
        self.from = Some(id);
    }

    fn range(&mut self, id: Id, at: Option<Id>, all: &[Id]) {
        let place = |id: Option<Id>| all.iter().position(|other| Some(*other) == id);
        let Some(end) = place(Some(id)) else {
            return;
        };
        let start = place(self.from).or_else(|| place(at)).unwrap_or(end);
        self.from = Some(all[start]);
        self.ids = all[start.min(end)..=start.max(end)].to_vec();
    }

    /// From top to bottom, without rows that are gone.
    fn all(&self, all: impl Iterator<Item = Id>) -> Vec<Id> {
        all.filter(|id| self.contains(*id)).collect()
    }
}

impl Workbench {
    /// What an action for a row means: all chosen ones if it is one of them.
    pub(in crate::workbench) fn terminals_with(&self, id: Id) -> Vec<Id> {
        let chosen = &self.terminals.list.chosen;
        match chosen.contains(id) {
            true => chosen.all(self.terminals.layout.ids()),
            false => vec![id],
        }
    }

    /// A click that chooses more rows. False for all others.
    pub(super) fn choose_more_terminals(
        &mut self,
        id: Id,
        event: &ClickEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let mods = event.modifiers();
        let adds = self.click_adds(mods, cx);
        if !adds && !mods.shift {
            return false;
        }
        let all: Vec<_> = self.terminals.layout.ids().collect();
        let list = &mut self.terminals.list;
        let at = list.at.or(self.terminals.layout.selected);
        match mods.shift {
            true => list.chosen.range(id, at, &all),
            false => list.chosen.toggle(id, at),
        }
        list.at = Some(id);
        cx.notify();
        true
    }

    /// Keys that choose more rows.
    pub(super) fn choose_terminals_by_key(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let all: Vec<_> = self.terminals.layout.ids().collect();
        let list = &mut self.terminals.list;
        let at = list.at.or(self.terminals.layout.selected);
        let Some(row) = all.iter().position(|id| Some(*id) == at) else {
            return false;
        };
        let mods = event.keystroke.modifiers;
        let only_shift = mods.shift && !mods.alt && !mods.control && !mods.platform;
        let only_main = mods.secondary(cx) && !mods.shift && !mods.alt;
        let next = match event.keystroke.key.as_str() {
            "up" if only_shift => row.saturating_sub(1),
            "down" if only_shift => (row + 1).min(all.len() - 1),
            "a" if only_main => {
                list.chosen.ids = all;
                cx.notify();
                return true;
            }
            "escape" if !mods.modified() && !list.chosen.ids.is_empty() => {
                list.chosen.ids.clear();
                cx.notify();
                return true;
            }
            _ => return false,
        };
        list.chosen.range(all[next], at, &all);
        list.at = Some(all[next]);
        cx.notify();
        true
    }

    /// `killActiveTab` and its relatives mean the rows that are chosen.
    pub(super) fn act_on_tabs(
        &mut self,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = match name {
            "splitActiveTab" => "split",
            "killActiveTab" => "kill",
            "renameActiveTab" => "rename",
            "changeIconActiveTab" => "changeIcon",
            "changeColorActiveTab" => "changeColor",
            "sizeToContentWidthActiveTab" => "sizeToContentWidth",
            "joinActiveTab" => "join",
            _ => return false,
        };
        let list = &self.terminals.list;
        let row = list.at.filter(|id| self.terminals.layout.contains(*id));
        if let Some(id) = row.or(self.terminals.layout.selected) {
            self.terminal_tab_action(&ListAction(id, name), w, cx);
        }
        true
    }

    /// Whether several rows are chosen.
    pub(super) fn chose_terminals(&self) -> bool {
        self.chosen_terminals().len() > 1
    }

    pub(in crate::workbench) fn chosen_terminals(&self) -> Vec<Id> {
        self.terminals.list.chosen.all(self.terminals.layout.ids())
    }

    /// Put the chosen ones beside the first of them.
    pub(super) fn gather_terminals(&mut self, ids: &[Id], w: &mut Window, cx: &mut Context<Self>) {
        let Some(first) = ids.first() else {
            return;
        };
        for pair in ids.windows(2) {
            self.terminals.layout.join(pair[1], pair[0]);
        }
        self.terminals.layout.selected = Some(*first);
        self.terminals.list.chosen.only(*first);
        self.show_bottom(Bottom::Terminal, w, cx);
    }

    pub(super) fn fits_content(&self, id: Id, cx: &App) -> bool {
        let pane = self.terminals.panes.get(&id);
        pane.is_some_and(|pane| pane.terminal.read(cx).fixed_size().0.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::{Id::Shell, *};

    #[test]
    fn clicks_add_rows_and_take_them_out() {
        let all = [1, 2, 3, 4].map(Shell);
        let mut chosen = Chosen::default();
        chosen.toggle(Shell(3), Some(Shell(1)));
        assert_eq!(chosen.all(all.into_iter()), [Shell(1), Shell(3)]);
        chosen.toggle(Shell(1), Some(Shell(3)));
        assert_eq!(chosen.all(all.into_iter()), [Shell(3)]);
        // One always stays.
        chosen.toggle(Shell(3), Some(Shell(1)));
        assert_eq!(chosen.all(all.into_iter()), [Shell(3)]);
        chosen.only(Shell(2));
        assert!(chosen.all(all.into_iter()).is_empty());
    }

    #[test]
    fn a_range_keeps_its_start() {
        let all = [1, 2, 3, 4].map(Shell);
        let mut chosen = Chosen::default();
        chosen.range(Shell(3), Some(Shell(2)), &all);
        assert_eq!(chosen.all(all.into_iter()), [Shell(2), Shell(3)]);
        chosen.range(Shell(1), Some(Shell(3)), &all);
        assert_eq!(chosen.all(all.into_iter()), [Shell(1), Shell(2)]);
        chosen.range(Shell(9), None, &all);
        assert_eq!(chosen.all(all.into_iter()), [Shell(1), Shell(2)]);
        // A terminal can be gone.
        assert_eq!(chosen.all([Shell(2)].into_iter()), [Shell(2)]);
    }
}
