//! What extensions add to rows that aren't files, as in the call stack or in
//! test results. A row knows the number of its menu. The host knows what a row
//! stands for, so a target is only what finds it again there.
use super::{
    items::{Fact, flag},
    rows::RowMenu,
    *,
};
use gpui::{Div, Stateful, px};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct SpotCommand {
    pub spot: MenuSpot,
    pub id: String,
}

/// A row in one of these places.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct MenuSpot {
    pub place: &'static str,
    pub target: Value,
    menu: Option<usize>,
}

impl MenuSpot {
    /// There is no number while no extension uses the place.
    pub fn new(place: &'static str, menu: Option<usize>, target: Value) -> Self {
        Self {
            place,
            target,
            menu,
        }
    }
}

/// What the app has in a menu itself.
pub(in crate::workbench) enum Own {
    Built(NativeMenu),
    /// Entries of the table. Those of extensions stand between them.
    Row(RowMenu),
}

impl From<NativeMenu> for Own {
    fn from(menu: NativeMenu) -> Self {
        Self::Built(menu)
    }
}

impl From<RowMenu> for Own {
    fn from(menu: RowMenu) -> Self {
        Self::Row(menu)
    }
}

/// A menu that opens once the host has said what extensions add to it.
pub(super) struct Waiting {
    id: u64,
    about: String,
    menu: Own,
    spot: MenuSpot,
    at: gpui::Point<gpui::Pixels>,
    _late: Task<()>,
}

#[derive(Default)]
pub(in crate::workbench) struct Spots {
    menus: HashMap<String, Vec<Vec<MenuEntry>>>,
    /// The fields for messages whose action runs: that of Git has no number.
    running: Vec<Option<usize>>,
    /// The action that the user took there last.
    pub last: String,
}

impl Spots {
    pub(in crate::workbench) fn set(&mut self, place: String, menus: Vec<Vec<MenuEntry>>) {
        self.menus.insert(place, menus);
    }

    pub(in crate::workbench) fn message_runs(&mut self, field: Option<usize>, runs: bool) {
        self.running.retain(|other| *other != field);
        self.running.extend(runs.then_some(field));
    }

    pub(in crate::workbench) fn runs_message(&self, field: Option<usize>) -> bool {
        self.running.contains(&field)
    }

    /// Whether an extension has something in this place.
    fn uses(&self, place: &str) -> bool {
        self.menus.contains_key(place)
    }

    fn get(&self, spot: &MenuSpot) -> &[MenuEntry] {
        let menus = self.menus.get(spot.place);
        let entries = menus.and_then(|menus| menus.get(spot.menu?));
        entries.map_or(&[], Vec::as_slice)
    }
}

/// The group in the title bar before the buttons for the layout.
pub(in crate::workbench) const LEADING: &str = "0_leading";

/// The buttons of a place, and what is in its menu.
pub(super) fn split<'a>(
    place: &str,
    entries: &'a [MenuEntry],
) -> (Vec<&'a MenuEntry>, Vec<&'a MenuEntry>) {
    let is_button = |entry: &MenuEntry| match place {
        "scm/title" | "scm/repositories/title" | "scm/history/title" | "viewContainer/title" => {
            entry.group == "navigation"
        }
        "mergeEditor/result/title" => entry.group == "primary",
        "titleBar" => ["navigation", LEADING].contains(&entry.group.as_str()),
        "ports/item/port/inline" | "ports/item/origin/inline" => true,
        _ => entry.group == "inline",
    };
    let shown = entries.iter().filter(|entry| title::visible(entry, 1));
    shown.partition(|entry| entry.id.is_some() && is_button(entry))
}

/// Names that the host can answer for a row.
const SAYS: [&str; 3] = [
    "breakWhenValueIsReadSupported",
    "breakWhenValueChangesSupported",
    "breakWhenValueIsAccessedSupported",
];

fn said(says: &HashMap<String, bool>) -> Vec<Fact> {
    let names = SAYS.into_iter();
    let known = names.filter_map(|name| Some((name, flag(*says.get(name)?))));
    known.collect()
}

/// Puts what extensions add between controls that have an order of their own.
/// Everything outside of `navigation` comes last.
pub(in crate::workbench) fn between<T>(
    own: Vec<(f64, T)>,
    added: impl IntoIterator<Item = (Option<f64>, T)>,
) -> Vec<T> {
    let mut all = own;
    let added = added.into_iter();
    all.extend(added.map(|(order, item)| (order.unwrap_or(f64::INFINITY), item)));
    all.sort_by(|(a, _), (b, _)| a.total_cmp(b));
    all.into_iter().map(|(_, item)| item).collect()
}

impl Workbench {
    pub(in crate::workbench) fn spot_entries(&self, spot: &MenuSpot) -> &[MenuEntry] {
        self.contributions.spots.get(spot)
    }

    /// The menu of a row, with what extensions add below it.
    pub(in crate::workbench) fn spot_menu(&self, menu: NativeMenu, spot: &MenuSpot) -> NativeMenu {
        let (_, entries) = split(spot.place, self.spot_entries(spot));
        Self::menu_with(menu, spot, entries)
    }

    /// The same with what would be buttons in another place.
    pub(in crate::workbench) fn spot_menu_whole(
        &self,
        menu: NativeMenu,
        spot: &MenuSpot,
    ) -> NativeMenu {
        Self::menu_with(menu, spot, self.spot_entries(spot).iter().collect())
    }

    fn menu_with(menu: NativeMenu, spot: &MenuSpot, entries: Vec<&MenuEntry>) -> NativeMenu {
        if entries.is_empty() {
            return menu;
        }
        let menu = match menu.is_empty() {
            true => menu,
            false => menu.separator(),
        };
        Contributions::add_to_menu(menu, entries, 1, &|item, id| {
            let command = SpotCommand {
                spot: spot.clone(),
                id: id.into(),
            };
            (item.title.clone(), Box::new(command))
        })
    }

    /// Opens a menu in a place whose rows only the window knows.
    pub(in crate::workbench) fn ask_and_show(
        &mut self,
        about: &str,
        menu: impl Into<Own>,
        spot: MenuSpot,
        at: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.contributions.spots.uses(spot.place) {
            return self.ask_first(about, menu, spot, (at, 400), w, cx);
        }
        let menu = self.whole_menu(menu.into(), &spot, &[], w, cx);
        if !menu.is_empty() {
            menu_key::show(about, menu, at, w, cx);
        }
    }

    /// The same if the host knows more about the row than its entries. The
    /// menu waits for it, but no longer than this many milliseconds.
    pub(in crate::workbench) fn ask_first(
        &mut self,
        about: &str,
        menu: impl Into<Own>,
        spot: MenuSpot,
        (at, limit): (gpui::Point<gpui::Pixels>, u64),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.contributions.sequence += 1;
        let id = self.contributions.sequence;
        self.send(json!({
            "type":"rowMenu", "id":id, "place":spot.place, "target":spot.target
        }));
        // If the host is busy, the menu still opens promptly.
        let late = cx.spawn_in(w, async move |this, cx| {
            let time = Duration::from_millis(limit);
            cx.background_executor().timer(time).await;
            let _ = this.update_here(cx, |app, w, cx| {
                app.spot_reply(id, vec![], HashMap::new(), w, cx);
            });
        });
        self.contributions.waiting = Some(Waiting {
            id,
            about: about.to_owned(),
            menu: menu.into(),
            spot,
            at,
            _late: late,
        });
    }

    fn whole_menu(
        &self,
        menu: Own,
        spot: &MenuSpot,
        entries: &[MenuEntry],
        w: &Window,
        cx: &App,
    ) -> NativeMenu {
        match menu {
            Own::Built(menu) => Self::menu_with(menu, spot, split(spot.place, entries).1),
            Own::Row(menu) => self.menu_and(menu, Some((spot, entries)), w, cx),
        }
    }

    /// `says` is what the host knows for the conditions of the app.
    pub(in crate::workbench) fn spot_reply(
        &mut self,
        id: u64,
        items: Vec<MenuEntry>,
        says: HashMap<String, bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let waiting = &mut self.contributions.waiting;
        let Some(asked) = waiting.take_if(|asked| asked.id == id) else {
            return;
        };
        let menu = match asked.menu {
            Own::Row(menu) => Own::Row(menu.with(said(&says))),
            built => built,
        };
        let menu = self.whole_menu(menu, &asked.spot, &items, w, cx);
        if !menu.is_empty() {
            menu_key::show(&asked.about, menu, asked.at, w, cx);
        }
    }

    /// The buttons that extensions add to a row. If the row doesn't show them
    /// always, they come while the pointer is on something of this group.
    pub(in crate::workbench) fn spot_buttons(
        &self,
        spot: &MenuSpot,
        group: &'static str,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        self.spot_buttons_on(None, spot, (group, shown), cx)
    }

    /// The same with the place of each among the buttons of the app.
    pub(in crate::workbench) fn spot_tools(
        &self,
        spot: &MenuSpot,
        group: &'static str,
        cx: &mut Context<Self>,
    ) -> Vec<(Option<f64>, Stateful<Div>)> {
        let (entries, _) = split(spot.place, self.spot_entries(spot));
        let orders: Vec<_> = entries.iter().map(|entry| Some(entry.order)).collect();
        let buttons = self.spot_buttons(spot, group, true, cx);
        orders.into_iter().zip(buttons).collect()
    }

    /// The same between buttons that somebody can hide.
    pub(in crate::workbench) fn spot_buttons_on(
        &self,
        bar: Option<&toolbars::Bar>,
        spot: &MenuSpot,
        (group, shown): (&'static str, bool),
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let (entries, _) = split(spot.place, self.spot_entries(spot));
        let shown = shown || self.parts.links.bars.row().is_some();
        let held = self.alt_held();
        let buttons = entries.into_iter().enumerate();
        let buttons = buttons.filter_map(|(index, item)| {
            let button = self.spot_button((spot.place, index), spot, item, cx);
            let button = button.when(!shown, |s| {
                s.invisible().group_hover(group, |s| s.visible())
            });
            let id = format!("{}-{index}", spot.place);
            let enabled = Choice::new(item, 1, |_| ()).enabled(held);
            match (bar, &item.id) {
                (Some(bar), Some(name)) => {
                    let command = SpotCommand {
                        spot: spot.clone(),
                        id: name.clone(),
                    };
                    let run = enabled.then(|| Box::new(command) as Box<dyn gpui::Action>);
                    self.on_row(bar, id, (name, item.title.clone()), run, button, cx)
                }
                _ if enabled => Some(self.in_row(id, button, cx)),
                _ => Some(button),
            }
        });
        buttons.collect()
    }

    /// The entries for the title of a view: buttons, and a "…" for the others.
    pub(in crate::workbench) fn spot_title(
        &self,
        spot: &MenuSpot,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let mut tools = self.spot_title_buttons(spot, cx);
        tools.extend(self.spot_more(spot, cx));
        tools
    }

    /// What has no button there.
    pub(in crate::workbench) fn spot_more(
        &self,
        spot: &MenuSpot,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (_, others) = split(spot.place, self.spot_entries(spot));
        (!others.is_empty()).then(|| {
            let spot = spot.clone();
            let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
            let id = SharedString::from(format!("{}-more", spot.place));
            let more = view::tool_button(id, "More Actions…", cx)
                .child(view::icon(glyph, 16., theme::palette(cx).text))
                .on_click(cx.listener(move |app, _, w, cx| {
                    let menu = app.spot_menu(NativeMenu::new(), &spot);
                    app.open_menu(spot.place, menu, w, cx);
                }));
            self.in_header(more, cx)
        })
    }

    /// The same with the place of each among the buttons of the app.
    pub(in crate::workbench) fn spot_title_tools(
        &self,
        spot: &MenuSpot,
        cx: &mut Context<Self>,
    ) -> Vec<(Option<f64>, Stateful<Div>)> {
        let (entries, _) = split(spot.place, self.spot_entries(spot));
        let orders: Vec<_> = entries.iter().map(|entry| Some(entry.order)).collect();
        let buttons = self.spot_title_buttons(spot, cx);
        orders.into_iter().zip(buttons).collect()
    }

    pub(in crate::workbench) fn spot_title_buttons(
        &self,
        spot: &MenuSpot,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let (buttons, _) = split(spot.place, self.spot_entries(spot));
        let buttons = buttons.into_iter().enumerate();
        let buttons = buttons.map(|(index, item)| {
            let id = SharedString::from(format!("{}-{index}", spot.place));
            let button = self.spot_button(id, spot, item, cx).size(px(23.));
            self.in_header(button, cx)
        });
        buttons.collect()
    }

    pub(in crate::workbench) fn spot_button(
        &self,
        id: impl Into<gpui::ElementId>,
        spot: &MenuSpot,
        item: &MenuEntry,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let held = self.alt_held();
        let commands = Choice::new(item, 1, |id| SpotCommand {
            spot: spot.clone(),
            id: id.into(),
        });
        let shown = item.shown(held, 1);
        let svg = shown.icon.and_then(icons::codicon);
        let id_of_icon = shown.icon_id.as_deref().unwrap_or_default();
        let svg = self
            .product_icons
            .get(id_of_icon, svg.as_deref().unwrap_or(icons::GEAR));
        view::tool_button(id, item.hint(1, None), cx)
            .size(px(18.))
            .child(view::icon(svg, 15., theme::palette(cx).sidebar_text))
            .when(!commands.enabled(held), |s| s.opacity(0.5))
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                cx.stop_propagation();
                if let Some(command) = commands.pick(event.modifiers()) {
                    app.run_spot_command(command, w, cx);
                }
            }))
    }

    /// The first command, as a button with its title over a text.
    pub(in crate::workbench) fn spot_label(
        &self,
        spot: &MenuSpot,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let shown = self.spot_entries(spot).iter();
        let item = { shown }.find(|item| item.id.is_some() && title::visible(item, 1))?;
        let commands = Choice::new(item, 1, |id| SpotCommand {
            spot: spot.clone(),
            id: id.into(),
        });
        let enabled = commands.enabled(self.alt_held());
        let press = cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
            cx.stop_propagation();
            if let Some(command) = commands.pick(event.modifiers()) {
                app.run_spot_command(command, w, cx);
            }
        });
        let button = view::floating_button("place-label", item.title.clone(), press, cx);
        Some(button.when(!enabled, |s| s.opacity(0.5)))
    }

    pub(in crate::workbench) fn run_spot_command(
        &mut self,
        SpotCommand { spot, id }: &SpotCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.require_trust_in_folder(cx) {
            self.send(json!({
                "type":"rowCommand", "place":spot.place, "command":id, "target":spot.target
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(value: Value) -> Vec<MenuEntry> {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_row_shows_only_its_own_menu() {
        let mut places = Spots::default();
        let mut entry = json!({"id":"a","title":"A","group":"inline","visible":1,"enabled":1});
        let spot = |menu| MenuSpot::new("debug/watch/context", menu, json!({}));
        assert!(places.get(&spot(Some(0))).is_empty());
        let inline = entry.clone();
        entry["group"] = json!("");
        let hidden = json!({"id":"b","title":"B","group":"","visible":0,"enabled":1});
        places.set(
            "debug/watch/context".into(),
            vec![vec![], entries(json!([inline, entry, hidden]))],
        );
        assert!(places.get(&spot(Some(0))).is_empty());
        assert!(places.get(&spot(None)).is_empty());
        let (buttons, menu) = split("debug/watch/context", places.get(&spot(Some(1))));
        assert_eq!((buttons.len(), menu.len()), (1, 1));
        let (buttons, menu) = split("scm/history/title", places.get(&spot(Some(1))));
        assert_eq!((buttons.len(), menu.len()), (0, 2));
        let (buttons, _) = split("ports/item/port/inline", places.get(&spot(Some(1))));
        assert_eq!(buttons.len(), 2);
        assert!(places.get(&spot(Some(2))).is_empty());
    }

    #[test]
    fn buttons_of_extensions_have_their_place_among_the_others() {
        let own = vec![(10., "continue"), (20., "over"), (60., "restart")];
        let added = [
            (Some(0.), "first"),
            (Some(20.), "a"),
            (Some(20.), "b"),
            (None, "x"),
            (None, "y"),
        ];
        assert_eq!(
            between(own, added),
            ["first", "continue", "over", "a", "b", "restart", "x", "y"]
        );
    }
}
