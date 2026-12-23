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

    /// What can be done with a container.
    pub(super) fn place_menu(&self, id: &str) -> NativeMenu {
        let now = self.view_locations.container_side(id);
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
        let menu = NativeMenu::new().submenu("Move To", to);
        let menu = match self.can_reset(id) {
            true => menu.menu(
                "Reset Location",
                Box::new(PaneAction::ResetPlace(id.to_owned())),
            ),
            false => menu,
        };
        menu.separator()
    }
}
