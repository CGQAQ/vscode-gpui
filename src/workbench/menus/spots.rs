//! What extensions add to rows that aren't files, as in the call stack or in
//! test results. A row knows the number of its menu. The host knows what a row
//! stands for, so a target is only what finds it again there.
use super::*;
use gpui::{Div, Stateful, px};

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

/// A menu that opens once the host has said what extensions add to it.
pub(super) struct Waiting {
    id: u64,
    about: String,
    menu: NativeMenu,
    spot: MenuSpot,
    at: gpui::Point<gpui::Pixels>,
    _late: Task<()>,
}

#[derive(Default)]
pub(in crate::workbench) struct Spots(std::collections::HashMap<String, Vec<Vec<MenuEntry>>>);

impl Spots {
    pub(in crate::workbench) fn set(&mut self, place: String, menus: Vec<Vec<MenuEntry>>) {
        self.0.insert(place, menus);
    }

    /// Whether an extension has something in this place.
    fn uses(&self, place: &str) -> bool {
        self.0.contains_key(place)
    }

    fn get(&self, spot: &MenuSpot) -> &[MenuEntry] {
        let menus = self.0.get(spot.place);
        let entries = menus.and_then(|menus| menus.get(spot.menu?));
        entries.map_or(&[], Vec::as_slice)
    }
}

/// Entries of the group `inline` are buttons in the row.
fn split(entries: &[MenuEntry]) -> (Vec<&MenuEntry>, Vec<&MenuEntry>) {
    let shown = entries.iter().filter(|entry| title::visible(entry, 1));
    shown.partition(|entry| entry.group == "inline" && entry.id.is_some())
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
        let (_, entries) = split(self.spot_entries(spot));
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
        menu: NativeMenu,
        spot: MenuSpot,
        at: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.contributions.spots.uses(spot.place) {
            return menu_key::show(about, menu, at, w, cx);
        }
        self.contributions.sequence += 1;
        let id = self.contributions.sequence;
        self.send(json!({
            "type":"rowMenu", "id":id, "place":spot.place, "target":spot.target
        }));
        // If the host is busy, the menu still opens promptly.
        let late = cx.spawn_in(w, async move |this, cx| {
            let time = Duration::from_millis(400);
            cx.background_executor().timer(time).await;
            let _ = this.update_here(cx, |app, w, cx| app.spot_reply(id, vec![], w, cx));
        });
        self.contributions.waiting = Some(Waiting {
            id,
            about: about.to_owned(),
            menu,
            spot,
            at,
            _late: late,
        });
    }

    pub(in crate::workbench) fn spot_reply(
        &mut self,
        id: u64,
        items: Vec<MenuEntry>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let waiting = &mut self.contributions.waiting;
        let Some(asked) = waiting.take_if(|asked| asked.id == id) else {
            return;
        };
        let place = asked.spot.place.to_owned();
        self.contributions.spots.set(place, vec![items]);
        let menu = self.spot_menu(asked.menu, &asked.spot);
        menu_key::show(&asked.about, menu, asked.at, w, cx);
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
        let (entries, _) = split(self.spot_entries(spot));
        let shown = shown || self.parts.links.bars.row().is_some();
        let held = self.alt_held();
        let buttons = entries.into_iter().enumerate().map(|(index, item)| {
            let button = self.spot_button((spot.place, index), spot, item, cx);
            let button = button.when(!shown, |s| {
                s.invisible().group_hover(group, |s| s.visible())
            });
            match Choice::new(item, 1, |_| ()).enabled(held) {
                true => self.in_row(format!("{}-{index}", spot.place), button, cx),
                false => button,
            }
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
        if self.require_trust(cx) {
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
        let (buttons, menu) = split(places.get(&spot(Some(1))));
        assert_eq!((buttons.len(), menu.len()), (1, 1));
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
