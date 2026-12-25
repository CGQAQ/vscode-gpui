//! The selected test in the Testing view, the keys of the tree, and the menu
//! of a test.
use super::*;
use crate::workbench::locale::{NativeMenu, phrase, say};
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

/// What the menu of a test has, with a line between the two groups.
fn choices(test: &Item, running: bool) -> Vec<(&'static str, &'static str)> {
    let can_watch = test.watch == Some(Watch::Available);
    let watched = test.watch == Some(Watch::Active);
    let list = [
        ("Run Test", "run", test.runnable && !running),
        ("Debug Test", "debug", test.debugs && !running),
        (
            "Run Test with Coverage",
            "coverage",
            test.covers && !running,
        ),
        ("Go to Test", GO, test.path.is_some()),
        ("Turn on Continuous Run", "watch", can_watch),
        ("Turn off Continuous Run", "unwatch", watched),
        ("", "", true),
        ("Hide Test", "hide", !test.hidden),
        ("Start Continuous Run Using...", "watchUsing", can_watch),
        (
            "Execute Using Profile...",
            "runUsing",
            test.other && !running,
        ),
        ("", "", test.hidden),
        ("Unhide Test", "unhide", test.hidden),
    ];
    let shown = list.into_iter().filter(|(_, _, shown)| *shown);
    shown.map(|(title, act, _)| (title, act)).collect()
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
            self.test_action("toggle", Some(&id), cx);
        }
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
        let entries = choices(item, self.testing.running);
        let menu = entries.into_iter().fold(NativeMenu::new(), |menu, entry| {
            let (title, act) = entry;
            let test = item.id.clone();
            match title {
                "" => menu.separator(),
                _ => menu.menu(title, Box::new(Choice { act, test })),
            }
        });
        let menu = self.spot_menu(menu, &spot_of(item));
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
    fn the_menu_has_what_a_test_can_do() {
        let mut test: Item = serde_json::from_value(json!({
            "id":"a", "label":"adds", "depth":1, "expandable":false, "expanded":false,
            "runnable":true, "debugs":true, "error":"", "path":"a.js", "line":3, "column":0,
            "state":"unset", "watch":"available",
        }))
        .unwrap();
        let acts = |test: &Item, running| -> Vec<_> {
            choices(test, running)
                .into_iter()
                .map(|(_, act)| act)
                .collect()
        };
        assert_eq!(
            acts(&test, false),
            ["run", "debug", GO, "watch", "", "hide", "watchUsing"]
        );
        assert_eq!(acts(&test, true), [GO, "watch", "", "hide", "watchUsing"]);
        test.watch = Some(Watch::Active);
        (test.covers, test.other) = (true, true);
        assert_eq!(
            acts(&test, false),
            [
                "run", "debug", "coverage", GO, "unwatch", "", "hide", "runUsing"
            ]
        );
        (test.watch, test.path, test.runnable) = (None, None, false);
        (test.debugs, test.covers, test.other) = (false, false, false);
        test.hidden = true;
        assert_eq!(acts(&test, false), ["", "", "unhide"]);
    }
}
