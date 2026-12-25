//! The menus and the buttons of rows in views. The table has the entries of
//! the app, and those of extensions stand between them.
use super::{
    items::{Fact, Facts, Items, Row, Runs, TABLE},
    spots::{MenuSpot, SpotCommand, split},
    *,
};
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
    tools.sort_by(|a, b| a.order.total_cmp(&b.order));
    tools
}

/// A menu of the table for one row.
pub(in crate::workbench) struct RowMenu {
    name: &'static str,
    facts: Vec<Fact>,
    more: Vec<Row>,
    /// Another title for one of the entries.
    title: Option<(&'static str, &'static str)>,
    act: Act,
}

impl RowMenu {
    /// The entries run their commands, which know the chosen row.
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            facts: vec![],
            more: vec![],
            title: None,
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

    pub fn rename(mut self, title: &'static str, other: &'static str) -> Self {
        self.title = Some((title, other));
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
        let mut items = Items::of(menu.name, &facts, &*menu.act);
        items.leave_out(BUTTONS);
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
        items.build()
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
