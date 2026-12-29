//! The layout buttons in the title bar, and the list of Customize Layout.
use super::*;
use crate::workbench::menus::{LEADING, MenuSpot};
use arrangement::{Alignment, CUSTOMIZE, Controls, customize::Mark};

const LAYOUT: char = '\u{ebeb}';
const CHECK: char = '\u{eab2}';
const EYE: char = '\u{ea70}';
const EYE_CLOSED: char = '\u{eae7}';
const DISCARD: char = '\u{eae2}';

/// The editors, with the side bars that end where the panel starts.
pub(super) fn beside([left, right]: [Option<Stateful<Div>>; 2], editors: Div) -> Div {
    if left.is_none() && right.is_none() {
        return editors;
    }
    row()
        .items_stretch()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .children(left)
        .child(editors.flex_1().min_w_0())
        .children(right)
}

impl Workbench {
    /// What extensions add to the title bar, before and after the buttons for
    /// the layout.
    pub(super) fn title_tools(
        &self,
        spot: &MenuSpot,
        cx: &mut Context<Self>,
    ) -> [Vec<Stateful<Div>>; 2] {
        let entries = self.spot_entries(spot).iter().enumerate();
        let mut tools = [vec![], vec![]];
        for (index, item) in entries.filter(|(_, item)| item.visible & 1 != 0) {
            let at = match item.group.as_str() {
                LEADING => 0,
                "navigation" => 1,
                _ => continue,
            };
            if item.id.is_some() {
                let button = self.spot_button(("title-tool", index), spot, item, cx);
                tools[at].push(self.in_header(button.size(px(23.)).mr(px(3.)), cx));
            }
        }
        let more = self.spot_more(spot, cx);
        tools[1].extend(more.map(|more| more.mr(px(3.))));
        tools
    }

    pub(super) fn layout_buttons(&self, cx: &mut Context<Self>) -> Div {
        let buttons = row().gap(px(3.)).mr(px(9.));
        let layout = self.product_icons.get("layout", icons::drawn(LAYOUT));
        let controls = self.layout_controls();
        if controls == Controls::Menu {
            let colors = theme::palette(cx);
            let button = tool_button("configure-layout", "Configure Layout", cx)
                .child(icon(layout, 16., colors.icon))
                .on_click(cx.listener(|app, _, w, cx| app.layout_menu(w, cx)));
            return buttons.child(self.in_header(button, cx));
        }
        let right = self.side_right();
        let left_glyph =
            (self.product_icons).get("layout-sidebar-left", icons::LAYOUT_SIDEBAR_LEFT);
        let right_glyph = (self.product_icons).get("layout-sidebar-right", secondary::ICON);
        let (primary, secondary) = match right {
            true => (right_glyph, left_glyph),
            false => (left_glyph, right_glyph),
        };
        let bar = self.toolbar(toolbars::LAYOUT, cx);
        let place = |id, title, glyph: &[u8], cx: &mut Context<Self>| {
            let button = match id {
                "secondary" => self.secondary_button(glyph, cx),
                _ => tool(id, glyph, title, cx),
            };
            self.on_bar(&bar, id, title, button, cx)
        };
        let primary = ("sidebar", "Toggle Primary Side Bar", primary);
        let secondary = ("secondary", "Toggle Secondary Side Bar", secondary);
        let glyph = (self.product_icons).get("layout-panel", icons::LAYOUT_PANEL);
        let panel = ("panel", "Toggle Panel", glyph);
        // The arrow keys go through them in the order that they get here.
        let order = match right {
            true => [secondary, panel, primary],
            false => [primary, panel, secondary],
        };
        let places = order.map(|(id, title, glyph)| place(id, title, glyph, cx));
        let customize =
            (controls == Controls::Both).then(|| place(CUSTOMIZE, "Customize Layout…", layout, cx));
        buttons
            .children(places.into_iter().flatten())
            .children(customize.flatten())
            .children(self.hidden_button(&bar, "layout-hidden", cx))
    }

    fn secondary_button(&self, glyph: &[u8], cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        tool("secondary", glyph, "Toggle Secondary Side Bar", cx)
            .relative()
            .when(self.secondary.visible, |s| {
                s.bg(rgb(colors.hover)).outlined(colors)
            })
            .when(!self.secondary.visible, |s| {
                let count = self.secondary_badge_count();
                s.when(count > 0, |s| {
                    s.child(
                        count_badge(count, colors)
                            .absolute()
                            .right(px(-5.))
                            .bottom(px(-4.)),
                    )
                })
            })
    }

    /// Accounts and the gear, which have no other place while the icons are in
    /// the side bars.
    pub(super) fn account_buttons(
        &self,
        cx: &mut Context<Self>,
    ) -> impl Iterator<Item = Stateful<Div>> + use<> {
        let colors = theme::palette(cx);
        let button = |id: &'static str, glyph, hint: String, cx: &mut Context<Self>| {
            tool_button(id, hint, cx)
                .relative()
                .child(self.place_of(id))
                .child(icon(glyph, 16., colors.text))
                .on_click(cx.listener(move |app, _, w, cx| app.account_command(id, w, cx)))
                .by_key(self, cx)
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.hide_menu(id, w, cx);
                    }),
                )
        };
        let people = self.accounts_shown().then(|| {
            let glyph = (self.product_icons).get("accounts-view-bar-icon", icons::account());
            let badge = (self.account_badge()).map(|count| {
                (count_badge(count, colors).absolute())
                    .right(px(-5.))
                    .bottom(px(-4.))
            });
            button(accounts::ACCOUNTS, glyph, self.accounts_hint().into(), cx)
                .mr(px(8.))
                .children(badge)
        });
        let gear = (self.product_icons).get("settings-gear", icons::SETTINGS_GEAR);
        let mark = self.update_mark(cx);
        let mark = mark.map(|mark| mark.absolute().right(px(-5.)).bottom(px(-4.)));
        let gear = button(accounts::MANAGE, gear, self.manage_hint(cx), cx)
            .mr(px(9.))
            .children(mark);
        people.into_iter().chain([gear])
    }

    fn layout_menu(&self, w: &mut Window, cx: &mut Context<Self>) {
        let shown = [
            ("Primary Side Bar", "sidebar", self.sidebar_visible),
            ("Secondary Side Bar", "secondary", self.secondary.visible),
            ("Panel", "panel", self.bottom_visible),
        ];
        let menu = shown
            .into_iter()
            .fold(NativeMenu::new(), |menu, (label, id, on)| {
                menu.menu_with_check(label, on, Box::new(Cmd(id)))
            });
        let places = Alignment::MENU.map(|(label, id, _)| (label, id));
        let menu = menu
            .menu_with_check(
                "Status Bar",
                self.status_shown(),
                Box::new(Cmd(arrangement::TOGGLE_STATUS)),
            )
            .separator()
            .submenu("Align Panel", self.checked_menu(places))
            .separator()
            .menu("Customize Layout…", Box::new(Cmd(CUSTOMIZE)));
        self.open_menu("layout", menu, w, cx);
    }

    /// The title of Customize Layout and its two buttons.
    pub(super) fn customize_header(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let glyph = |name, drawn| icon(self.product_icons.get(name, drawn), 16., colors.icon);
        row()
            .pb(px(6.))
            .gap(px(2.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(say("Customize Layout")),
            )
            .child(
                tool_button("restore-layout", "Restore Defaults", cx)
                    .child(glyph("discard", icons::drawn(DISCARD)))
                    .on_click(cx.listener(|app, _, w, cx| app.restore_layout(w, cx))),
            )
            .child(
                tool_button("close-layout", "Close", cx)
                    .child(glyph("close", icons::CLOSE))
                    .on_click(cx.listener(|app, _, w, cx| app.leave_quick(w, cx))),
            )
    }

    /// An eye for what shows, and a check for what was chosen.
    pub(super) fn choice_mark(
        &self,
        choice: &picker::Choice,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let mark = self.layout_mark(choice.index)?;
        let colors = theme::palette(cx);
        let (name, drawn, tip) = match mark {
            Mark::Shown => ("eye", EYE, "Select to Hide"),
            Mark::Hidden => ("eye-closed", EYE_CLOSED, "Select to Show"),
            Mark::Chosen => ("check", CHECK, "Selected"),
        };
        let glyph = self.product_icons.get(name, icons::drawn(drawn));
        let tint = if active {
            colors.active_text
        } else {
            colors.text
        };
        Some(
            row()
                .id(("layout-mark", choice.index))
                .flex_shrink_0()
                .child(icon(glyph, 16., tint))
                .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                .tooltip_show_delay(tip_delay::delay()),
        )
    }
}
