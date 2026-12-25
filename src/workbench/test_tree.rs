//! The selected test in the Testing view, the keys of the tree, and the menu
//! of a test.
use super::*;
use crate::workbench::{
    locale::{phrase, say},
    menus::{
        items::{Fact, Facts, flag},
        rows::{RowMenu, Tool, tools},
    },
};
use gpui::{App, ClickEvent, FocusHandle, KeyDownEvent, Pixels, Point};
use host::testing::{Item, Watch};

pub(super) struct Tree {
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    pub selected: Option<String>,
}

/// An entry in the menu of a test.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct Choice {
    act: &'static str,
    test: String,
}

const GO: &str = "go";
pub(super) const GO_TO: &str = "testing.editFocusedTest";
const WATCH: &str = "testing.toggleContinuousRunForTest";
const TURN_ON: &str = "Turn on Continuous Run";
const TURN_OFF: &str = "Turn off Continuous Run";

/// What extensions add to a test.
pub(super) fn spot_of(item: &Item) -> menus::MenuSpot {
    menus::MenuSpot::new("testing/item/context", item.menu, json!({"id":item.id}))
}

/// A time in the words of VS Code.
pub(super) fn time(ms: f64) -> String {
    match ms {
        ..10. => format!("{:.1}ms", (ms * 10.).round() / 10.),
        ..1000. => format!("{}ms", ms.round()),
        _ => format!("{:.1}s", (ms / 100.).round() / 10.),
    }
}

/// A test with its state, its time, and whether they still count.
pub(super) fn told(test: &Item) -> String {
    let state = match test.state.as_str() {
        "errored" => "Errored",
        "failed" => "Failed",
        "passed" => "Passed",
        "queued" => "Queued",
        "running" => "Running",
        "skipped" => "Skipped",
        _ => "Not yet run",
    };
    let mut text = format!("{} ({})", test.label.trim(), say(state));
    if let Some(ms) = test.duration {
        text = phrase(&format!("{text}, in {}", time(ms))).into_owned();
    }
    if test.outdated {
        text = phrase(&format!("{text}, outdated result")).into_owned();
    }
    text
}

const MENU: &str = "TestItem";

/// What the menu and the buttons of a test ask for.
pub(super) fn facts(test: &Item, refreshing: bool) -> [Fact; 11] {
    let watch = |is: Watch| flag(test.watch == Some(is));
    [
        ("testing.hasRunnableTests", flag(test.runnable)),
        ("testing.hasDebuggableTests", flag(test.debugs)),
        ("testing.hasCoverableTests", flag(test.covers)),
        ("testing.hasNonDefaultProfile", flag(test.other)),
        ("testing.testItemHasUri", flag(test.path.is_some())),
        ("testing.testItemIsHidden", flag(test.hidden)),
        ("testing.canRefresh", flag(test.refreshes)),
        ("testing.isRefreshing", flag(refreshing)),
        ("testing.supportsContinuousRun", flag(test.watch.is_some())),
        ("testing.isContinuousModeOn", watch(Watch::Active)),
        (
            "testing.isParentRunningContinuously",
            watch(Watch::Inherited),
        ),
    ]
}

/// What a command does to one test.
fn act(id: &str, watch: Option<Watch>) -> Option<&'static str> {
    Some(match id {
        "testing.run" => "run",
        "testing.debug" => "debug",
        "testing.coverage" => "coverage",
        GO_TO => GO,
        "testing.refreshTests" => "refresh",
        test_view::CANCEL_REFRESH => "cancelRefresh",
        WATCH if watch == Some(Watch::Active) => "unwatch",
        WATCH => "watch",
        "testing.continuousRunUsingForTest" => "watchUsing",
        "testing.runUsing" => "runUsing",
        "testing.hideTest" => "hide",
        "testing.unhideTest" => "unhide",
        _ => return None,
    })
}

/// The buttons of a test: what they do, their titles and their places.
pub(super) fn buttons(test: &Item, refreshing: bool) -> Vec<(&'static str, Tool)> {
    let facts = Facts::default().with(facts(test, refreshing));
    let tools = tools(MENU, &facts).into_iter();
    let known = tools.filter_map(|mut tool| {
        let act = act(tool.id, test.watch)?;
        if act == "unwatch" {
            tool.title = TURN_OFF;
        }
        Some((act, tool))
    });
    known.collect()
}

impl Tree {
    pub fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            selected: None,
        }
    }
}

impl Workbench {
    pub(super) fn selected_test(&self) -> Option<usize> {
        let id = self.test_tree.selected.as_ref()?;
        self.testing.items.iter().position(|item| item.id == *id)
    }

    pub(super) fn select_test(&mut self, row: usize) {
        self.test_tree.selected = self.testing.items.get(row).map(|item| item.id.clone());
    }

    /// Select a test for an extension. The groups around it are open already.
    pub(super) fn reveal_test(
        &mut self,
        id: String,
        open: bool,
        focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if open {
            let before = w.focused(cx);
            self.show_side(Sidebar::Testing, w, cx);
            if let Some(before) = before.filter(|_| !focus) {
                w.focus(&before, cx);
            }
        }
        self.test_tree.selected = Some(id);
        if let Some(row) = self.selected_test() {
            let scroll = &self.test_tree.scroll;
            scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
        cx.notify();
    }

    pub(super) fn click_test(
        &mut self,
        row: usize,
        event: &ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.takes_pinned(list_commands::List::Tests, row, event, w, cx) {
            return;
        }
        self.select_test(row);
        w.focus(&self.test_tree.focus, cx);
        cx.notify();
        let Some(item) = self.testing.items.get(row) else {
            return;
        };
        if !item.expandable {
            self.open_test(row, event.click_count() > 1, w, cx);
        } else if self.click_expands(event) {
            let id = item.id.clone();
            self.turn_clicked_test(&id, event, cx);
        }
    }

    pub(super) fn turn_clicked_test(
        &mut self,
        id: &str,
        event: &ClickEvent,
        cx: &mut Context<Self>,
    ) {
        let all = self.click_takes_all(event, cx);
        self.tell_tests("toggle", Some(id), json!([{"all":all}]), cx);
    }

    /// Show why a test failed, or its source.
    fn open_test(&mut self, row: usize, leave: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.testing.items.get(row) else {
            return;
        };
        let broken = matches!(item.state.as_str(), "failed" | "errored");
        let id = item.id.clone();
        if !broken || !self.peek_test(&id, w, cx) {
            self.go_to_test(row, leave, w, cx);
        }
    }

    pub(super) fn go_to_test(
        &mut self,
        row: usize,
        leave: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let item = self.testing.items.get(row);
        let place = item.and_then(|item| {
            let (line, character) = (item.line, item.column);
            Some((item.path.clone()?, Pos { line, character }))
        });
        if let Some((path, at)) = place {
            let placement = host::Placement {
                preserve_focus: !leave,
                preview: Some(!leave),
                ..Default::default()
            };
            self.open_file_as(&path, Some(at), false, placement, w, cx);
        }
    }

    pub(super) fn test_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if self.picker.is_some() || !self.test_tree.focus.is_focused(w) {
            return false;
        }
        let at = self.selected_test();
        if mods == gpui::Modifiers::alt() && key == "enter" {
            if let Some(at) = at {
                self.go_to_test(at, true, w, cx);
            }
            return at.is_some();
        }
        if mods.modified() {
            return mods == gpui::Modifiers::shift() && self.type_test_filter(event, w, cx);
        }
        let items = &self.testing.items;
        let chosen = at.map(|at| &items[at]);
        let next = match (key, chosen) {
            // Enter runs a test, as in Code OSS.
            ("enter", Some(item)) => {
                let id = item.id.clone();
                self.test_action("run", Some(&id), cx);
                return true;
            }
            ("space", Some(item)) if !item.expandable => {
                self.open_test(at.unwrap_or_default(), false, w, cx);
                return true;
            }
            ("space", Some(item)) => return self.turn_test(&item.id.clone(), cx),
            ("left", Some(item)) if item.expandable && item.expanded => {
                return self.turn_test(&item.id.clone(), cx);
            }
            ("right", Some(item)) if item.expandable && !item.expanded => {
                return self.turn_test(&item.id.clone(), cx);
            }
            ("left", Some(item)) => {
                let above = items[..at.unwrap_or_default()].iter();
                above
                    .rev()
                    .position(|other| other.depth < item.depth)
                    .map(|back| at.unwrap_or_default() - back - 1)
            }
            ("right", Some(item)) if item.expanded => at.map(|at| at + 1),
            ("left" | "right" | "enter" | "space", _) => None,
            ("up" | "down" | "pageup" | "pagedown" | "home" | "end", _) => {
                tree_find::step(vec![], items.len(), at, key)
            }
            _ => return self.type_test_filter(event, w, cx),
        };
        if let Some(next) = next.filter(|next| *next < items.len()) {
            self.select_test(next);
            let scroll = &self.test_tree.scroll;
            scroll.scroll_to_item(next, ScrollStrategy::Nearest);
            cx.notify();
        }
        true
    }

    /// A letter begins a new filter.
    fn type_test_filter(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let letters = event.keystroke.key_char.as_deref().unwrap_or_default();
        if letters.trim().is_empty() || letters.contains(char::is_control) {
            return false;
        }
        w.prevent_default();
        self.set_test_filter(letters, w, cx);
        self.focus_test_filter(w, cx);
        let query = self.test_filter.query.clone();
        query.update(cx, |query, cx| {
            let end = query.text().len();
            query.set_selected_range(end..end, cx);
        });
        true
    }

    fn turn_test(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        self.test_action("toggle", Some(id), cx);
        true
    }

    pub(super) fn show_test_menu(
        &mut self,
        row: usize,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_test(row);
        w.focus(&self.test_tree.focus, cx);
        cx.notify();
        let Some(item) = self.testing.items.get(row) else {
            return;
        };
        let (test, watch) = (item.id.clone(), item.watch);
        let menu = RowMenu::new(MENU)
            .with(facts(item, self.testing.refreshing))
            .act(move |id| {
                let (act, test) = (act(id, watch)?, test.clone());
                Some(Box::new(Choice { act, test }))
            });
        let menu = match watch {
            Some(Watch::Active) => menu.rename(TURN_ON, TURN_OFF),
            _ => menu,
        };
        let menu = self.menu_of(menu, Some(&spot_of(item)), w, cx);
        if !menu.is_empty() {
            menu_key::show("test", menu, at, w, cx);
        }
    }

    pub(super) fn run_test_choice(
        &mut self,
        Choice { act, test }: &Choice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if *act != GO {
            return self.test_action(act, Some(test), cx);
        }
        let items = &self.testing.items;
        if let Some(row) = items.iter().position(|item| item.id == *test) {
            self.go_to_test(row, true, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_tells_how_it_ended() {
        let times = [0.04, 1., 9.96, 12.5, 999.4, 1234., 90_000.].map(time);
        let short = ["0.0ms", "1.0ms", "10.0ms", "13ms", "999ms", "1.2s", "90.0s"];
        assert_eq!(times, short);
        let mut test: Item = serde_json::from_value(json!({
            "id":"a", "label":"adds", "depth":0, "expandable":false, "expanded":false,
            "runnable":true, "error":"", "line":3, "column":0, "state":"unset",
        }))
        .unwrap();
        assert_eq!(told(&test), "adds (Not yet run)");
        (test.state, test.duration, test.outdated) = ("failed".into(), Some(3.), true);
        assert_eq!(told(&test), "adds (Failed), in 3.0ms, outdated result");
    }

    #[test]
    fn a_test_has_the_buttons_for_what_it_can_do() {
        let mut test: Item = serde_json::from_value(json!({
            "id":"a", "label":"adds", "depth":1, "expandable":false, "expanded":false,
            "runnable":true, "debugs":true, "error":"", "path":"a.js", "line":3, "column":0,
            "state":"unset", "watch":"available",
        }))
        .unwrap();
        let shown = |test: &Item, refreshing| -> Vec<_> {
            let buttons = buttons(test, refreshing).into_iter();
            buttons.map(|(act, tool)| (act, tool.enabled)).collect()
        };
        let on =
            |acts: &[&'static str]| -> Vec<_> { acts.iter().map(|act| (*act, true)).collect() };
        assert_eq!(shown(&test, false), on(&["run", "debug", "watch"]));
        (test.watch, test.covers) = (Some(Watch::Active), true);
        assert_eq!(
            shown(&test, false),
            on(&["run", "debug", "coverage", "unwatch"])
        );
        assert_eq!(buttons(&test, false)[3].1.title, TURN_OFF);
        // A group that runs again and again does it for all its tests.
        (test.watch, test.debugs, test.covers) = (Some(Watch::Inherited), false, false);
        assert_eq!(shown(&test, false), [("run", true), ("watch", false)]);
        (test.watch, test.runnable, test.refreshes) = (None, false, true);
        assert_eq!(shown(&test, false), on(&["refresh"]));
        assert_eq!(shown(&test, true), on(&["cancelRefresh"]));
    }
}
