//! How the Testing view shows its tests, what its commands do, and the number
//! at its icon. The extension host keeps the order and the hidden tests.
use super::*;
use host::testing::{Snapshot, Watch};

pub(super) const FOCUS: &str = "workbench.view.testing.focus";
pub(super) const CANCEL_REFRESH: &str = "testing.cancelTestRefresh";
const SEARCH: &str = "testing.searchForTestExtension";
const COLLAPSE: &str = "testing.collapseAll";
const CLEAR: &str = "testing.clearTestResults";
pub(super) const UNHIDE_ALL: &str = "testing.unhideAllTests";

/// The orders and looks of the view: the command, its title in the menu, what
/// the extension host does and with what.
const ORDERS: [(&str, &str, &str, &str); 5] = [
    (
        "testing.sortByDuration",
        "Sort by Duration",
        "sort",
        "duration",
    ),
    (
        "testing.sortByLocation",
        "Sort by Location",
        "sort",
        "location",
    ),
    ("testing.sortByStatus", "Sort by Status", "sort", "status"),
    ("testing.viewAsList", "View as List", "show", "list"),
    ("testing.viewAsTree", "View as Tree", "show", "tree"),
];

/// What runs the tests that the view shows.
const RUNS: [(&str, &str); 3] = [
    ("testing.runSelected", "run"),
    ("testing.debugSelected", "debug"),
    ("testing.coverageSelected", "coverage"),
];

/// What needs a test. From the keyboard it is the selected one.
const ONE: [(&str, &str); 5] = [
    ("testing.hideTest", "hide"),
    ("testing.unhideTest", "unhide"),
    ("testing.runUsing", "runUsing"),
    ("testing.toggleContinuousRunForTest", "watch"),
    ("testing.continuousRunUsingForTest", "watchUsing"),
];

pub(super) fn handles(id: &str) -> bool {
    matches!(id, FOCUS | CANCEL_REFRESH | SEARCH | COLLAPSE | UNHIDE_ALL) || listed(id)
}

fn listed(id: &str) -> bool {
    ORDERS.iter().any(|order| order.0 == id) || RUNS.iter().chain(&ONE).any(|own| own.0 == id)
}

/// Whether only keyboard shortcuts can name the command, as in VS Code.
pub(super) fn list_only(id: &str) -> bool {
    matches!(id, SEARCH | COLLAPSE | UNHIDE_ALL) || listed(id)
}

/// What the icon of the view says about the tests.
#[derive(Debug, PartialEq)]
pub(super) enum Sign {
    None,
    Runs,
    Count(u64, String),
    Watches,
}

pub(super) fn sign(tests: &Snapshot, counted: &str) -> Sign {
    if tests.running {
        return Sign::Runs;
    }
    let counts = &tests.counts;
    let (count, one, more) = match counted {
        "passed" => (counts.passed, "passed test", "passed tests"),
        "skipped" => (counts.skipped, "skipped test", "skipped tests"),
        "off" => (0, "", ""),
        _ => (counts.failed, "failed test", "failed tests"),
    };
    match (count, tests.watching) {
        (0, true) if tests.history_size > 0 => Sign::Watches,
        (0, _) => Sign::None,
        (1, _) => Sign::Count(1, format!("1 {one}")),
        _ => Sign::Count(count, format!("{count} {more}")),
    }
}

impl Workbench {
    pub(super) fn test_view_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, _, op, how)) = ORDERS.iter().find(|order| order.0 == id) {
            return self.tell_tests(op, None, json!([how]), cx);
        }
        if let Some((_, op)) = RUNS.iter().find(|run| run.0 == id) {
            return self.test_action(op, None, cx);
        }
        if ONE.iter().any(|own| own.0 == id) {
            return self.act_on_test(id, cx);
        }
        match id {
            FOCUS => {
                self.show_side(Sidebar::Testing, w, cx);
                // As in VS Code, the filter has the keyboard until a test had it.
                let focus = match self.selected_test() {
                    Some(_) => self.test_tree.focus.clone(),
                    None => self.test_filter.query.focus_handle(cx),
                };
                w.focus(&focus, cx);
            }
            SEARCH => self.search_for_extensions("@category:\"testing\"", w, cx),
            COLLAPSE => self.test_action("collapseAll", None, cx),
            UNHIDE_ALL => self.test_action("unhideAll", None, cx),
            CANCEL_REFRESH => self.test_action("cancelRefresh", None, cx),
            _ => {}
        }
    }

    fn act_on_test(&mut self, id: &str, cx: &mut Context<Self>) {
        let test = self.selected_test().map(|row| &self.testing.items[row]);
        let op = ONE.iter().find(|own| own.0 == id).map(|own| own.1);
        let (Some(test), Some(op)) = (test, op) else {
            return;
        };
        let op = match (op, test.watch) {
            ("watch", Some(Watch::Active)) => "unwatch",
            ("watch" | "watchUsing", None | Some(Watch::Inherited)) => return,
            _ => op,
        };
        let id = test.id.clone();
        self.test_action(op, Some(&id), cx);
    }

    pub(super) fn test_sign(&self) -> Sign {
        let counted = self.settings.get("testing.countBadge", "");
        sign(&self.testing, counted.as_str().unwrap_or("failed"))
    }

    /// What the menu of the view has above the choice of its lists.
    pub(super) fn tests_menu_above(&self, menu: NativeMenu) -> NativeMenu {
        let tests = &self.testing;
        let look = if tests.list { "list" } else { "tree" };
        let add =
            |menu: NativeMenu, (id, title, _, how): &(&'static str, &'static str, &str, &str)| {
                let on = *how == look || *how == tests.sorting;
                menu.menu_with_check(*title, on, Box::new(Cmd(id)))
            };
        let menu = menu
            .menu("Collapse All Tests", Box::new(Cmd(COLLAPSE)))
            .menu("Clear All Results", Box::new(Cmd(CLEAR)))
            .separator();
        let menu = ORDERS[..3].iter().fold(menu, add).separator();
        ORDERS[3..].iter().fold(menu, add).separator()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_of_the_view_is_known() {
        let ids = (ORDERS.iter().map(|order| order.0))
            .chain(RUNS.iter().chain(&ONE).map(|own| own.0))
            .chain([FOCUS, CANCEL_REFRESH, SEARCH, COLLAPSE, UNHIDE_ALL]);
        for id in ids {
            assert!(handles(id), "{id}");
            assert!(COMMANDS.iter().any(|command| command.0 == id), "{id}");
        }
        assert!(!list_only(FOCUS) && !list_only(CANCEL_REFRESH) && list_only(SEARCH));
    }

    #[test]
    fn the_icon_says_what_a_setting_wants_to_know() {
        let mut tests: Snapshot = serde_json::from_value(json!({
            "items": [], "running": true, "canWatch": true, "watching": true, "historySize": 1,
            "counts": {"passed": 5, "failed": 2, "skipped": 1},
        }))
        .unwrap();
        assert_eq!(sign(&tests, "passed"), Sign::Runs);
        tests.running = false;
        let count = |count, text: &str| Sign::Count(count, text.into());
        assert_eq!(sign(&tests, "failed"), count(2, "2 failed tests"));
        assert_eq!(sign(&tests, "passed"), count(5, "5 passed tests"));
        assert_eq!(sign(&tests, "skipped"), count(1, "1 skipped test"));
        assert_eq!(sign(&tests, "off"), Sign::Watches);
        tests.watching = false;
        assert_eq!(sign(&tests, "off"), Sign::None);
    }
}
