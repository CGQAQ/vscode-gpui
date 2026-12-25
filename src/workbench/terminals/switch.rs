//! One field in the header of the panel for all terminals, for those who do not
//! want a list of them.
use super::{
    list::{ListAction, ListSetting},
    *,
};
use crate::{
    theme,
    workbench::view::{self, roles::Spoken, tip_delay},
};
use gpui::{Role, SharedString};

const SWITCH: &str = "terminal-switch";

impl Workbench {
    /// Terminals beside each other share a name. The first one of them stands
    /// for all.
    fn group_names(&self) -> Vec<(Id, String)> {
        let groups = self.terminals.layout.groups.iter().enumerate();
        let names = groups.map(|(ix, group)| {
            let names = group.iter().map(|slot| {
                let label = &self.terminals.panes[&slot.id].face.label;
                match label.detail.as_str() {
                    "" => label.title.clone(),
                    detail => format!("{} ({detail})", label.title),
                }
            });
            let names = names.collect::<Vec<_>>().join(", ");
            let names: String = names.chars().filter(|ch| !ch.is_control()).collect();
            (group[0].id, format!("{}: {names}", ix + 1))
        });
        names.collect()
    }

    fn switch_menu(&self) -> NativeMenu {
        let layout = &self.terminals.layout;
        let front = layout.selected.and_then(|id| layout.location(id));
        let names = self.group_names().into_iter().enumerate();
        let menu = names.fold(NativeMenu::new(), |menu, (ix, (id, name))| {
            let here = front.is_some_and(|(group, _)| group == ix);
            menu.menu_with_check(name, here, Box::new(ListAction(id, "group")))
        });
        menu.separator()
            .menu("Show Tabs", Box::new(ListSetting("enabled", json!(true))))
    }

    pub(super) fn terminal_switch(&self, cx: &mut Context<Self>) -> Div {
        let area = div().flex().min_w_0();
        let layout = &self.terminals.layout;
        let front = layout
            .selected
            .and_then(|id| Some((id, layout.location(id)?)));
        let Some((id, (group, _))) = front else {
            return area;
        };
        let name: SharedString = self.group_names().swap_remove(group).1.into();
        let arrow = (self.product_icons).get("chevron-down", icons::CHEVRON_DOWN);
        let field = div()
            .id(SWITCH)
            .named(Role::Button, format!("{name}, Switch Terminal"))
            .dropdown(cx)
            .flex()
            .items_center()
            .gap(px(4.))
            .min_w(px(110.))
            .max_w(px(200.))
            .h(px(22.))
            .px(px(6.))
            .rounded(px(3.))
            .cursor_pointer()
            .text_size(px(12.))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(view::icon(arrow, 12., theme::palette(cx).icon))
            .tooltip(|w, cx| Tooltip::new("Switch Terminal").build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .on_click(cx.listener(|app, _, w, cx| {
                app.open_menu(SWITCH, app.switch_menu(), w, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    let menu = app.menu_of(app.terminal_tab_menu(id), None, w, cx);
                    menu.show(event.position, w, cx);
                }),
            );
        area.child(self.in_header(field, cx))
    }
}
