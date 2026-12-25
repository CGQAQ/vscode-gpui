//! The keyboard in the shelves of the Extensions view, their commands and
//! their menus.
use super::{
    super::{commands, manage, recommend, updates},
    *,
};
use gpui::{KeyDownEvent, Keystroke, ScrollStrategy};
use manage::ExtensionAction;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Op {
    Focus,
    Toggle,
}

/// VS Code has these two commands for each view. A view that a search shows
/// can't be hidden.
pub(in crate::workbench) fn command(id: &str) -> Option<(Shelf, Op)> {
    let (view, op) = id.rsplit_once('.')?;
    let op = match op {
        "focus" => Op::Focus,
        "toggleVisibility" => Op::Toggle,
        _ => return None,
    };
    let shelf = Shelf::named(view)?;
    let fits = Shelf::OWN.contains(&shelf) || (op == Op::Focus && shelf != Session);
    fits.then_some((shelf, op))
}

/// Shortcuts and extensions can use these. The menus have them for the user.
pub(in crate::workbench) fn unlisted(id: &str) -> bool {
    command(id).is_some_and(|(_, op)| op == Op::Toggle)
}

/// Where a key goes in a list with `count` rows, of which `page` are visible.
fn step(key: &str, at: Option<usize>, count: usize, page: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let Some(at) = at else {
        return matches!(key, "down" | "up" | "home" | "end" | "pageup" | "pagedown")
            .then_some(if key == "end" { last } else { 0 });
    };
    Some(match key {
        "down" => (at + 1).min(last),
        "up" => at.saturating_sub(1),
        "home" => 0,
        "end" => last,
        "pagedown" => (at + page.max(1)).min(last),
        "pageup" => at.saturating_sub(page.max(1)),
        _ => return None,
    })
}

/// Goes between the search field and the list, as in VS Code.
fn crosses(key: &Keystroke, name: &str) -> bool {
    key.key == name && key.modifiers.control && key.modifiers.number_of_modifiers() == 1
}

impl Workbench {
    pub(in crate::workbench) fn selected_shelf_row(&self, shelf: Shelf) -> Option<usize> {
        let (own, id) = self.gallery.shelves.selected.as_ref()?;
        let ids = (*own == shelf).then(|| self.shelf_ids(shelf))?;
        ids.iter().position(|other| other == id)
    }

    /// The shelf whose rows have the keyboard.
    pub(in crate::workbench) fn focused_shelf(&self, w: &Window) -> Option<Shelf> {
        let open = |shelf: &Shelf| {
            let state = &self.gallery.shelves;
            !state.collapsed(*shelf) && state.focus(*shelf).body.is_focused(w)
        };
        let visible = self.side_visible(Sidebar::Extensions) && !self.disable_extensions;
        visible.then(|| self.extension_shelves().into_iter().find(open))?
    }

    pub(in crate::workbench) fn select_shelf_row(&mut self, shelf: Shelf, row: usize) {
        let id = self.shelf_ids(shelf).get(row).map(|id| (*id).to_owned());
        let state = &mut self.gallery.shelves;
        state.selected = id.map(|id| (shelf, id));
        state
            .scroll(shelf)
            .scroll_to_item(row, ScrollStrategy::Nearest);
    }

    /// Give the keyboard to the rows of a shelf.
    pub(in crate::workbench) fn focus_shelf(
        &mut self,
        shelf: Shelf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.gallery.suggest = None;
        w.focus(&self.gallery.shelves.focus(shelf).body, cx);
        if self.selected_shelf_row(shelf).is_none() && !self.shelf_ids(shelf).is_empty() {
            self.select_shelf_row(shelf, 0);
        }
        cx.notify();
    }

    /// The first shelf with rows gets the keyboard from the search field.
    pub(in crate::workbench) fn focus_rows(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = &self.gallery.shelves;
        let mut open = self.extension_shelves();
        open.retain(|shelf| !state.collapsed(*shelf) && !self.shelf_ids(*shelf).is_empty());
        let last = state.selected.as_ref().map(|(shelf, _)| *shelf);
        let shelf = (open.iter().copied().find(|shelf| Some(*shelf) == last))
            .or_else(|| open.first().copied());
        if let Some(shelf) = shelf {
            self.focus_shelf(shelf, w, cx);
        }
        shelf.is_some()
    }

    /// Open what a row shows.
    pub(in crate::workbench) fn open_shelf_row(
        &mut self,
        shelf: Shelf,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.gallery.shelves.selected = Some((shelf, id.to_owned()));
        if shelf.recommends() {
            if self.recommended_because(id).is_some() {
                self.lookup_extension(id, w, cx);
            }
        } else if shelf.remote() {
            if let Some(item) = self.listing(id).cloned() {
                self.preview_listing(item, w, cx);
            }
        } else {
            self.preview_local(id, w, cx);
        }
    }

    /// Keys in the search field and in the rows.
    pub(in crate::workbench) fn shelves_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &event.keystroke;
        let field = self.gallery.query.focus_handle(cx);
        if field.is_focused(w) {
            let down = key.key == "down" && !key.modifiers.modified();
            return (down || crosses(key, "down")) && self.focus_rows(w, cx);
        }
        let Some(shelf) = self.focused_shelf(w) else {
            return false;
        };
        if crosses(key, "up") {
            w.focus(&field, cx);
            return true;
        }
        if key.modifiers.modified() {
            return false;
        }
        let ids = self.shelf_ids(shelf);
        let at = self.selected_shelf_row(shelf);
        match key.key.as_str() {
            "enter" | "space" => {
                let Some(id) = at.map(|at| ids[at].to_owned()) else {
                    return false;
                };
                self.open_shelf_row(shelf, &id, w, cx);
                if key.key == "space" && !shelf.recommends() {
                    w.focus(&self.gallery.shelves.focus(shelf).body, cx);
                }
            }
            name => {
                let page = {
                    let scroll = self.gallery.shelves.scroll(shelf).0.borrow();
                    let height = f32::from(scroll.base_handle.bounds().size.height);
                    (height / shelf.row_height()) as usize
                };
                let Some(row) = step(name, at, ids.len(), page) else {
                    return false;
                };
                self.select_shelf_row(shelf, row);
            }
        }
        cx.notify();
        true
    }

    /// The arrow keys go from header to header, and open or close a shelf.
    pub(in crate::workbench) fn shelf_head_key(
        &mut self,
        shelf: Shelf,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let open = !self.gallery.shelves.collapsed(shelf);
        match event.keystroke.key.as_str() {
            "enter" | "space" => self.toggle_shelf(shelf, w, cx),
            "left" if open => self.toggle_shelf(shelf, w, cx),
            "right" if !open => self.toggle_shelf(shelf, w, cx),
            key @ ("up" | "down") => {
                if let Some(next) = self.shelf_beside(shelf, key == "down") {
                    w.focus(&self.gallery.shelves.focus(next).head, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(in crate::workbench) fn shelf_command(
        &mut self,
        shelf: Shelf,
        op: Op,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !Shelf::OWN.contains(&shelf) {
            return self.focus_searched(shelf, w, cx);
        }
        let hidden = self.gallery.shelves.hidden(shelf);
        if op == Op::Toggle {
            self.hide_shelf(shelf, !hidden, cx);
            if !hidden || self.disable_extensions {
                return;
            }
        } else if hidden {
            self.hide_shelf(shelf, false, cx);
        }
        if self.gallery.asked.is_plain() {
            self.show_side(Sidebar::Extensions, w, cx);
        } else {
            self.search_for_extensions("", w, cx);
        }
        if op == Op::Focus {
            self.gallery.shelves.memory.collapse(shelf, false);
            if shelf == Popular {
                self.load_popular(false, cx);
            }
            self.focus_shelf(shelf, w, cx);
        }
        cx.notify();
    }

    /// A view for the results of a search. Without such a search there is none.
    fn focus_searched(&mut self, shelf: Shelf, w: &mut Window, cx: &mut Context<Self>) {
        if self.disable_extensions || !self.extension_shelves().contains(&shelf) {
            return;
        }
        self.show_side(Sidebar::Extensions, w, cx);
        self.gallery.shelves.memory.collapse(shelf, false);
        self.focus_shelf(shelf, w, cx);
    }

    /// Whether the palette has nothing to focus for this command.
    pub(in crate::workbench) fn shelf_missing(&self, id: &str) -> bool {
        command(id).is_some_and(|(shelf, _)| {
            !Shelf::OWN.contains(&shelf)
                && (self.disable_extensions || !self.extension_shelves().contains(&shelf))
        })
    }

    fn shelf_choices(&self, menu: NativeMenu) -> NativeMenu {
        Shelf::OWN.into_iter().fold(menu, |menu, shelf| {
            let action = Box::new(ExtensionAction::view(manage::Step::ToggleView, shelf));
            let shown = !self.gallery.shelves.hidden(shelf);
            menu.menu_with_check(self.shelf_title(shelf), shown, action)
        })
    }

    /// The menu of a header.
    pub(in crate::workbench) fn shelf_menu(
        &mut self,
        shelf: Shelf,
        position: gpui::Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use manage::Step;
        let action = |step| Box::new(ExtensionAction::view(step, shelf));
        let mut menu = NativeMenu::new();
        if Shelf::OWN.contains(&shelf) {
            let title = format!("Hide '{}'", self.shelf_title(shelf));
            let stays = !self.can_hide_shelf(shelf);
            menu = menu.menu_with_disabled(title, stays, action(Step::ToggleView));
            menu = self.shelf_choices(menu.separator()).separator();
        }
        for (title, step, down) in [
            ("Move Up", Step::MoveUp, false),
            ("Move Down", Step::MoveDown, true),
        ] {
            let end = self.shelf_beside(shelf, down).is_none();
            menu = menu.menu_with_disabled(title, end, action(step));
        }
        menu.show(position, w, cx);
    }

    pub(in crate::workbench) fn shelf_action(
        &mut self,
        step: manage::Step,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(shelf) = Shelf::named(id) else {
            return;
        };
        if step == manage::Step::ToggleView {
            let hidden = self.gallery.shelves.hidden(shelf);
            return self.hide_shelf(shelf, !hidden, cx);
        }
        let down = step == manage::Step::MoveDown;
        if let Some(next) = self.shelf_beside(shelf, down) {
            self.move_shelf(shelf, next, down, cx);
        }
    }

    /// The menu of the "…" button above the view.
    pub(in crate::workbench) fn extensions_menu(
        &mut self,
        position: gpui::Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let run = |id: &'static str| Box::new(Cmd(id));
        let none = self.installed.is_empty();
        let busy = self.gallery.installing.is_some();
        let checking = self.gallery.updates.checking;
        let vsix = match self.gallery.profile.name() {
            Some(_) => "Install VSIX for Profile…",
            None => "Install VSIX for Workspace…",
        };
        let advice = self.recommended_extensions("").is_empty();
        let (command, update) = match self.auto_update_hidden(auto::ENABLE) {
            true => (auto::DISABLE, "Disable Auto Update…"),
            false => (auto::ENABLE, "Enable Auto Update…"),
        };
        NativeMenu::new()
            .submenu("Views", self.shelf_choices(NativeMenu::new()))
            .separator()
            .menu_with_disabled("Check for Updates", none || checking, run(updates::CHECK))
            .menu_with_disabled("Update All…", none || busy, run(installs::UPDATE_ALL))
            .menu(update, run(command))
            .separator()
            .menu_with_disabled("Enable All…", none || busy, run(manage::ENABLE_ALL))
            .menu_with_disabled("Disable All…", none || busy, run(manage::DISABLE_ALL))
            .separator()
            .menu_with_disabled(vsix, busy, run("install"))
            .menu_with_disabled(
                "Install Recommended Extensions…",
                advice || busy,
                run(recommend::INSTALL),
            )
            .separator()
            .menu("Load from VSIX…", run("vsix"))
            .menu("Load Extension Directory…", run("load"))
            .separator()
            .menu("Switch Extension Profile…", run(installs::PROFILES))
            .menu("Open Extensions Folder", run(manage::FOLDER))
            .menu("Refresh", run(commands::REFRESH))
            .show(position, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_stay_inside_the_list() {
        let go = |key, at| step(key, at, 5, 3);
        assert_eq!(go("down", Some(4)), Some(4));
        assert_eq!(go("up", Some(0)), Some(0));
        assert_eq!(
            (go("pagedown", Some(3)), go("pageup", Some(4))),
            (Some(4), Some(1))
        );
        assert_eq!(
            (go("home", Some(3)), go("end", Some(0))),
            (Some(0), Some(4))
        );
        assert_eq!((go("down", None), go("end", None)), (Some(0), Some(4)));
        assert_eq!((go("left", Some(1)), go("left", None)), (None, None));
        assert_eq!(step("down", None, 0, 3), None);
        assert_eq!(step("pagedown", Some(1), 9, 0), Some(2));
    }

    #[test]
    fn own_views_have_commands() {
        assert_eq!(
            command("extensions.recommendedList.focus"),
            Some((Recommended, Op::Focus))
        );
        for shelf in Shelf::OWN {
            let focus = format!("{}.focus", shelf.id());
            let toggle = format!("{}.toggleVisibility", shelf.id());
            assert!(COMMANDS.iter().any(|row| row.0 == focus), "{focus}");
            assert!(COMMANDS.iter().any(|row| row.0 == toggle), "{toggle}");
            assert!(unlisted(&toggle) && !unlisted(&focus));
        }
        assert_eq!(
            command("workbench.views.extensions.marketplace.toggleVisibility"),
            None
        );
        for shelf in Shelf::ALL {
            let focus = format!("{}.focus", shelf.id());
            let listed = COMMANDS.iter().any(|row| row.0 == focus);
            assert_eq!(listed, shelf != Session, "{focus}");
            assert_eq!(command(&focus).is_some(), listed, "{focus}");
        }
        assert_eq!(command("workbench.views.extensions.installed.open"), None);
    }
}
