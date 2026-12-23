//! What the icons and names of all bars have in common.
use super::*;
use gpui_kit::component::native_menu::NativeMenu;
use parts::Container;
use view_locations::{PaneAction, Side};

/// The container behind an icon. The hierarchy has none.
pub(super) fn container_id(container: &Container) -> Option<String> {
    match container {
        Container::Side(side) => side.builtin().map(|kind| kind.container().to_owned()),
        Container::Views(id) => Some(id.clone()),
    }
}

impl Workbench {
    /// Let an icon or a name of a bar act as its container.
    pub(super) fn bar_item(
        &self,
        item: Stateful<Div>,
        id: String,
        side: Side,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let reached = self.parts.links.bar == Some(side);
        let reached = reached && self.bar_place(side).as_ref() == Some(&id);
        let item = self
            .carried_item(item, &id, side, cx)
            .when(reached, |s| s.child(self.parts.links.mark()));
        item.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                match side {
                    Side::Panel => app.panel_menu(Some(&id), w, cx),
                    _ => app.bar_menu(side, Some(&id), w, cx),
                }
            }),
        )
    }

    /// The container whose icon or name has the keyboard.
    pub(in crate::workbench) fn bar_place(&self, side: Side) -> Option<String> {
        let at = self.bar_at(side).at.as_ref()?;
        match side {
            Side::Primary => (self.containers().iter())
                .find(|container| self.container_id(container) == *at)
                .and_then(container_id),
            _ => self.bar(side).into_iter().find(|id| *id == **at),
        }
    }

    pub(in crate::workbench) fn bar_item_menu(
        &self,
        side: Side,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = self.bar_place(side);
        match side {
            Side::Panel => self.panel_menu(place.as_deref(), w, cx),
            _ => self.bar_menu(side, place.as_deref(), w, cx),
        }
    }

    /// Let the arrow keys go through the items of a bar, and Tab to the bar.
    pub(super) fn bar_keys<E: InteractiveElement>(
        &self,
        row: E,
        side: Side,
        cx: &mut Context<Self>,
    ) -> E {
        row.track_focus(&self.bar_at(side).focus)
            .capture_any_mouse_down(|_, w, _| w.prevent_default())
            .on_key_down(cx.listener(move |app, event, w, cx| app.bar_key(side, event, w, cx)))
    }

    /// What can be done with a container.
    pub(super) fn place_menu(&self, id: &str) -> NativeMenu {
        let layout = &self.view_locations;
        let now = layout.container_side(id);
        let act = |make: fn(String) -> PaneAction| Box::new(make(id.to_owned()));
        let name = self.place_name(id);
        let menu = match layout.pinned(id) {
            true => {
                let last = !self.can_unpin(id);
                let title = format!("Hide '{name}'");
                NativeMenu::new().menu_with_disabled(title, last, act(PaneAction::Hide))
            }
            false => NativeMenu::new().menu(format!("Keep '{name}'"), act(PaneAction::Keep)),
        };
        let count = match layout.counts(id) {
            true => "Hide Badge",
            false => "Show Badge",
        };
        let mut to = NativeMenu::new();
        for (side, name) in [
            (Side::Primary, "Primary Side Bar"),
            (Side::Secondary, "Secondary Side Bar"),
            (Side::Panel, "Panel"),
        ] {
            if side != now {
                let action = PaneAction::Place(id.to_owned(), side);
                to = to.menu(name, Box::new(action));
            }
        }
        let menu = menu
            .menu(count, act(PaneAction::Count))
            .separator()
            .submenu("Move To", to);
        let menu = match self.can_reset(id) {
            true => menu.menu("Reset Location", act(PaneAction::ResetPlace)),
            false => menu,
        };
        menu.separator()
    }

    /// All containers of a part. A hidden one has no check mark.
    pub(super) fn bar_list(&self, side: Side, menu: NativeMenu) -> NativeMenu {
        let places = self.places(side);
        if places.is_empty() {
            return menu;
        }
        let list = places.into_iter().fold(menu, |menu, id| {
            let shown = self.view_locations.pinned(&id);
            menu.menu_with_check(self.place_name(&id), shown, Box::new(PaneAction::List(id)))
        });
        list.separator()
    }
}
