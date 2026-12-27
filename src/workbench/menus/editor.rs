//! The menu of a text, and the one of the "…" button beside the tabs.
use super::{items::Items, *};
use source_control::stash_tab::COMMANDS as STASH;

impl Workbench {
    pub(in crate::workbench) fn text_items(&self, w: &Window, cx: &App) -> NativeMenu {
        self.text_entries(w, cx).build()
    }

    pub(in crate::workbench) fn text_entries(&self, w: &Window, cx: &App) -> Items {
        let mut facts = self.facts(0, w, cx);
        let cell = self.text_of_cell();
        if let Some((own, off)) = cell.as_ref().map(|cell| cell.facts()) {
            facts = facts.with(own);
            facts.off = off;
        }
        let mut items = Items::of("EditorContext", &facts, &|id| {
            if cell.as_ref().is_some_and(|cell| !cell.does(id)) {
                return None;
            }
            Some(user::input_action(id).unwrap_or_else(|| Box::new(Cmd(id))))
        });
        if let Some(cell) = &cell {
            cell.fill(&mut items);
        }
        if let Some(state) = &self.contributions.state {
            let mask = self.menu_mask(0, cx);
            let make = self.contributions.maker(mask, self.active_path(), false);
            items.contribute(&state.editor, mask, &make);
        }
        items
    }

    /// What the title of an editor has no button for. `width` is the room for
    /// the buttons of extensions.
    pub(in crate::workbench) fn title_items(
        &self,
        width: f32,
        focus: u16,
        w: &Window,
        cx: &App,
    ) -> NativeMenu {
        let facts = self.facts(focus, w, cx);
        let bar = self.toolbar(toolbars::EDITOR, cx);
        let tools = self.own_title_tools();
        let mut items = Items::of("EditorTitle", &facts, &|id| {
            // The buttons are here only if somebody hid them.
            let known = tools.iter().any(|(tool, _)| *tool == id);
            (!known).then(|| Box::new(Cmd(id)) as _)
        });
        let hidden = tools.into_iter();
        for (id, title) in hidden.filter(|(id, _)| bar.hides(shortcuts::known_name(id))) {
            let place = ("navigation", -100.);
            items.push(place, translated(title), Box::new(Cmd(id)), true);
        }
        // The commands of a stash that is open in a tab.
        let stash = self.active_multi_diff().filter(|page| page.is_stash());
        for (ix, (id, title)) in stash.iter().flat_map(|_| STASH).enumerate() {
            let place = ("navigation", ix as f64 + 1.);
            items.push(place, translated(title), Box::new(Cmd(id)), true);
        }
        if self.edits_message() {
            let discard = Box::new(Cmd(source_control::helper::DISCARD));
            items.push(("secondary", 0.), translated("Cancel"), discard, true);
        }
        self.title_overflow(width, self.menu_mask(focus, cx), &mut items, cx);
        items.build()
    }
}
