//! The menus and the buttons of rows in views. The table has the entries of
//! the app, and those of extensions stand between them.
use super::{
    items::{Entry, Fact, Facts, Items, Row, Runs, TABLE},
    spots::{MenuSpot, SpotCommand, split},
    *,
};
use crate::workspace::tree::loose_key;
use std::rc::Rc;

/// The group whose entries are buttons on the row.
const BUTTONS: &str = "inline";

type Act = Rc<dyn Fn(&'static str) -> Option<Box<dyn gpui::Action>>>;

/// A button that a row has now.
#[derive(Debug, PartialEq)]
pub(in crate::workbench) struct Tool {
    pub id: &'static str,
    pub title: &'static str,
    pub order: f64,
    pub enabled: bool,
}

/// The buttons of a row. `facts` has all names that their conditions ask for.
pub(in crate::workbench) fn tools(menu: &str, facts: &Facts) -> Vec<Tool> {
    tools_in(menu, BUTTONS, facts)
}

/// The same for a toolbar, whose buttons are in another group.
pub(in crate::workbench) fn tools_in(menu: &str, group: &str, facts: &Facts) -> Vec<Tool> {
    let entries = TABLE.get(menu).into_iter().flatten();
    let entries = entries.filter(|entry| entry.group == group && entry.is_shown(facts));
    let tools = entries.filter_map(|entry| match entry.runs {
        Runs::Command(id) => Some(Tool {
            id: user::canonical(id),
            title: entry.title,
            order: entry.order,
            enabled: entry.is_enabled(facts),
        }),
        Runs::Menu(_) => None,
    });
    let mut tools: Vec<_> = tools.collect();
    let title = |tool: &Tool| loose_key(&translated(tool.title));
    tools.sort_by(|a, b| (a.order.total_cmp(&b.order)).then_with(|| title(a).cmp(&title(b))));
    tools
}

/// The button of a row that opens another menu, if it has one: this menu and
/// the title.
pub(in crate::workbench) fn opener(
    menu: &str,
    facts: &Facts,
) -> Option<(&'static str, &'static str)> {
    let mut entries = TABLE.get(menu).into_iter().flatten();
    entries.find_map(|entry| match entry.runs {
        Runs::Menu(name) if entry.group == BUTTONS && entry.is_shown(facts) => {
            Some((name, entry.title))
        }
        _ => None,
    })
}

/// The commands of a menu with their entries, for a place that makes a menu of
/// each.
pub(in crate::workbench) fn commands_in(
    menu: &str,
) -> impl Iterator<Item = (&'static str, &'static Entry)> {
    let entries = TABLE.get(menu).into_iter().flatten();
    entries.filter_map(|entry| match entry.runs {
        Runs::Command(id) => Some((user::canonical(id), entry)),
        Runs::Menu(_) => None,
    })
}

/// The place of a menu that isn't in the table, its title and its entries.
type Inner = ((&'static str, f64), &'static str, Vec<Row>);

/// A menu of the table for one row.
pub(in crate::workbench) struct RowMenu {
    name: &'static str,
    facts: Vec<Fact>,
    more: Vec<Row>,
    inner: Vec<Inner>,
    /// Another title for one of the entries.
    title: Option<(&'static str, &'static str)>,
    /// Commands that are on, and those that have to wait.
    marks: [Vec<&'static str>; 2],
    groups: &'static [(&'static str, &'static str)],
    act: Act,
}

impl RowMenu {
    /// The entries run their commands, which know the chosen row.
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            facts: vec![],
            more: vec![],
            inner: vec![],
            title: None,
            marks: Default::default(),
            groups: &[],
            act: Rc::new(|id| Some(Box::new(Cmd(id)))),
        }
    }

    /// What is special about the row, for the conditions.
    pub fn with(mut self, facts: impl IntoIterator<Item = Fact>) -> Self {
        self.facts.extend(facts);
        self
    }

    /// What the entries do instead. Without an answer there is no entry.
    pub fn act(
        mut self,
        act: impl Fn(&'static str) -> Option<Box<dyn gpui::Action>> + 'static,
    ) -> Self {
        self.act = Rc::new(act);
        self
    }

    /// Entries that VS Code doesn't have.
    pub fn more(mut self, rows: impl IntoIterator<Item = Row>) -> Self {
        self.more.extend(rows);
        self
    }

    /// A menu in the menu, if it has entries.
    pub fn submenu(
        mut self,
        place: (&'static str, f64),
        title: &'static str,
        rows: impl IntoIterator<Item = Row>,
    ) -> Self {
        let rows: Vec<_> = rows.into_iter().collect();
        if !rows.is_empty() {
            self.inner.push((place, title, rows));
        }
        self
    }

    pub fn rename(mut self, title: &'static str, other: &'static str) -> Self {
        self.title = Some((title, other));
        self
    }

    /// Commands with a check mark.
    pub fn on(mut self, commands: impl IntoIterator<Item = &'static str>) -> Self {
        self.marks[0].extend(commands);
        self
    }

    /// Commands that can't run now, whatever their conditions say.
    pub fn off(mut self, commands: impl IntoIterator<Item = &'static str>) -> Self {
        self.marks[1].extend(commands);
        self
    }

    /// Other names for groups, for a menu that has another order than its name.
    pub fn regroup(mut self, groups: &'static [(&'static str, &'static str)]) -> Self {
        self.groups = groups;
        self
    }
}

impl Workbench {
    /// The menu of a row that knows what extensions add to it.
    pub(in crate::workbench) fn menu_of(
        &self,
        menu: RowMenu,
        spot: Option<&MenuSpot>,
        w: &Window,
        cx: &App,
    ) -> NativeMenu {
        let added = spot.map(|spot| (spot, self.spot_entries(spot)));
        self.menu_and(menu, added, w, cx)
    }

    /// The entries of the app alone, for a menu that has more.
    pub(in crate::workbench) fn row_items(&self, menu: RowMenu, w: &Window, cx: &App) -> Items {
        let mut facts = self.facts(3, w, cx).with(menu.facts);
        facts.list(menu.name, menu.more);
        [facts.on, facts.off] = menu.marks;
        let mut items = Items::of(menu.name, &facts, &*menu.act);
        items.leave_out(BUTTONS);
        for (place, title, rows) in menu.inner {
            items.submenu(place, title, rows);
        }
        if let Some((title, other)) = menu.title {
            items.rename(title, other);
        }
        items
    }

    pub(super) fn menu_and(
        &self,
        menu: RowMenu,
        added: Option<(&MenuSpot, &[MenuEntry])>,
        w: &Window,
        cx: &App,
    ) -> NativeMenu {
        self.items_and(menu, added, w, cx).build()
    }

    /// The same before it is built, for a place that leaves something out.
    pub(in crate::workbench) fn items_with(
        &self,
        menu: RowMenu,
        spot: Option<&MenuSpot>,
        w: &Window,
        cx: &App,
    ) -> Items {
        let added = spot.map(|spot| (spot, self.spot_entries(spot)));
        self.items_and(menu, added, w, cx)
    }

    /// A menu whose conditions only ask for what it brings, and for settings.
    pub(in crate::workbench) fn plain_menu(&self, menu: RowMenu) -> NativeMenu {
        let facts = self.plain_facts().with(menu.facts);
        let mut items = Items::of(menu.name, &facts, &*menu.act);
        items.leave_out(BUTTONS);
        items.build()
    }

    fn items_and(
        &self,
        menu: RowMenu,
        added: Option<(&MenuSpot, &[MenuEntry])>,
        w: &Window,
        cx: &App,
    ) -> Items {
        let groups = menu.groups;
        let mut items = self.row_items(menu, w, cx);
        if let Some((spot, entries)) = added {
            let (_, entries) = split(spot.place, entries);
            items.contribute(entries, 1, &|item, id| {
                let command = SpotCommand {
                    spot: spot.clone(),
                    id: id.into(),
                };
                (item.title.clone(), Box::new(command))
            });
        }
        items.regroup(groups);
        items
    }
}

#[cfg(test)]
mod tests {
    use super::{super::items::flag, *};

    #[test]
    fn buttons_come_in_order_and_only_where_they_show() {
        let shown = |kind: &'static str, stopped, single| {
            let facts = Facts::default().with([
                ("callStackItemType", kind.into()),
                ("callStackItemStopped", flag(stopped)),
                ("callStackSessionHasOneThread", flag(single)),
            ]);
            let tools = tools("DebugCallStackContext", &facts).into_iter();
            tools
                .map(|tool| (tool.title, tool.enabled))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            shown("thread", true, false),
            [
                ("Continue", true),
                ("Step Over", true),
                ("Step Into", true),
                ("Step Out", false)
            ]
        );
        assert_eq!(shown("thread", false, false)[1], ("Step Over", false));
        assert_eq!(
            shown("session", false, false),
            [("Restart", true), ("Stop", true)]
        );
        assert_eq!(shown("session", true, true).len(), 6);
        assert!(shown("stackFrame", true, false).is_empty());
    }

    #[test]
    fn rows_of_views_only_have_what_fits_them() {
        let ids = |menu, names: &[&'static str]| {
            let facts = names.iter().map(|name| (*name, flag(true)));
            let tools = tools(menu, &Facts::default().with(facts)).into_iter();
            tools.map(|tool| tool.id).collect::<Vec<_>>()
        };
        let found = |names: &[&'static str]| ids("SearchActionContext", names);
        assert_eq!(found(&["matchFocus"]), ["search.action.remove"]);
        assert_eq!(
            found(&["fileMatchFocus", "isEditableItem", "replaceActive"]),
            ["search.action.replaceAllInFile", "search.action.remove"]
        );
        let test = |names: &[&'static str]| ids("TestItem", names);
        assert_eq!(
            test(&["testing.hasDebuggableTests", "testing.hasRunnableTests"]),
            ["testing.run", "testing.debug"]
        );
        let refresh = test(&["testing.canRefresh"]);
        let cancel = test(&["testing.canRefresh", "testing.isRefreshing"]);
        assert_eq!(refresh, ["testing.refreshTests"]);
        assert_eq!(cancel, ["testing.cancelTestRefresh"]);
    }
}
