//! The list of code actions at the cursor. Its groups open and close, and a
//! filter appears with the first letter that is typed.
use super::*;
use crate::workbench::locale::Hint;
use gpui::{App, FocusHandle, Keystroke, OperatingSystem, ScrollHandle, Subscription};
use gpui_kit::component::input::RopeExt;
use host::{ActionGroup, ActionItem};
use std::{cell::Cell, collections::BTreeSet, ops::Range};

pub(super) const ACCEPT: &str = "acceptSelectedCodeAction";
pub(super) const PREVIEW: &str = "previewSelectedCodeAction";
const HIDE: &str = "hideCodeActionWidget";
const CLEAR: &str = "clearFilterCodeActionWidget";
const NEXT: &str = "selectNextCodeAction";
const PREVIOUS: &str = "selectPrevCodeAction";
const CLOSE_GROUP: &str = "collapseSectionCodeAction";
const OPEN_GROUP: &str = "expandSectionCodeAction";
const TOGGLE_GROUP: &str = "toggleSectionCodeAction";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, ACCEPT | PREVIEW | HIDE | CLEAR | NEXT | PREVIOUS)
        || matches!(id, CLOSE_GROUP | OPEN_GROUP | TOGGLE_GROUP)
}

/// All keys while the list is open. The first command that is allowed has the
/// key.
pub(super) fn keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == OperatingSystem::Mac;
    let pick = move |on_mac, other| if mac { on_mac } else { other };
    let own: &[_] = match mac {
        true => &[(NEXT, "ctrl-n"), (PREVIOUS, "ctrl-p")],
        false => &[],
    };
    [
        (ACCEPT, "enter"),
        (ACCEPT, pick("cmd-.", "ctrl-.")),
        (PREVIEW, pick("cmd-enter", "ctrl-enter")),
        (CLEAR, "escape"),
        (HIDE, "escape"),
        (HIDE, "shift-escape"),
        (NEXT, "down"),
        (NEXT, pick("cmd-down", "ctrl-down")),
        (PREVIOUS, "up"),
        (PREVIOUS, pick("cmd-up", "ctrl-up")),
        (CLOSE_GROUP, "left"),
        (OPEN_GROUP, "right"),
        (TOGGLE_GROUP, "space"),
    ]
    .into_iter()
    .chain(own.iter().copied())
}

/// Whether a command works, with or without the keyboard in the filter.
fn allows(id: &str, filtering: bool) -> bool {
    match id {
        CLEAR => filtering,
        CLOSE_GROUP | OPEN_GROUP | TOGGLE_GROUP => !filtering,
        _ => true,
    }
}

fn command(key: &Keystroke, filtering: bool, os: OperatingSystem) -> Option<&'static str> {
    let pressed = |keys: &str| {
        Keystroke::parse_with_os(keys, os)
            .is_ok_and(|other| other.key == key.key && other.modifiers == key.modifiers)
    };
    let mut keys = keys(os).filter(|(id, _)| allows(id, filtering));
    keys.find_map(|(id, keys)| pressed(keys).then_some(id))
}

/// A row on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Line {
    Group(usize),
    Action(usize),
}

#[derive(Default)]
pub(super) struct Model {
    pub items: Vec<ActionItem>,
    pub groups: Vec<ActionGroup>,
    /// Whether actions that can't run are shown as well.
    pub all: bool,
    pub lines: Vec<Line>,
    pub chosen: Option<Line>,
    closed: BTreeSet<usize>,
    filter: String,
}

impl Model {
    pub fn new(items: Vec<ActionItem>, groups: Vec<ActionGroup>, all: bool) -> Self {
        let mut model = Self {
            items,
            groups,
            all,
            ..Default::default()
        };
        // Without anything that can run, the others say why.
        model.all |= !model.has_more();
        model.arrange();
        model
    }

    /// Whether some can run and some can't.
    pub fn has_more(&self) -> bool {
        let off = self.items.iter().filter(|item| item.disabled.is_some());
        (1..self.items.len()).contains(&off.count())
    }

    pub fn is_closed(&self, group: usize) -> bool {
        self.closed.contains(&group)
    }

    fn group_of(&self, line: Line) -> Option<usize> {
        match line {
            Line::Group(group) => Some(group),
            Line::Action(ix) => self.items[ix].group,
        }
    }

    /// A title only matters to the keys if there is nothing below it.
    pub fn can_choose(&self, line: Line) -> bool {
        match line {
            Line::Group(group) => self.is_closed(group),
            Line::Action(ix) => self.items[ix].disabled.is_none(),
        }
    }

    pub fn arrange(&mut self) {
        let filter = self.filter.to_lowercase();
        let mut last = None;
        self.lines.clear();
        for (ix, item) in self.items.iter().enumerate() {
            if !self.all && item.disabled.is_some() {
                continue;
            }
            // What is found needs no titles.
            if !filter.is_empty() {
                if item.label.to_lowercase().contains(&filter) {
                    self.lines.push(Line::Action(ix));
                }
                continue;
            }
            if let Some(group) = item.group.filter(|group| last != Some(*group)) {
                self.lines.push(Line::Group(group));
                last = Some(group);
            }
            if !item.group.is_some_and(|group| self.is_closed(group)) {
                self.lines.push(Line::Action(ix));
            }
        }
        let is_there = |line: &Line| self.lines.contains(line) && self.can_choose(*line);
        if !self.chosen.as_ref().is_some_and(is_there) {
            let mut lines = self.lines.iter();
            self.chosen = lines.find(|line| self.can_choose(**line)).copied();
        }
    }

    pub fn filter(&mut self, text: &str) {
        self.filter = text.to_owned();
        self.arrange();
    }

    pub fn step(&mut self, back: bool) {
        let count = self.lines.len();
        let at = self.position();
        let next = (1..=count).map(|step| match (at, back) {
            (Some(at), false) => (at + step) % count,
            (Some(at), true) => (at + count - step) % count,
            (None, false) => step - 1,
            (None, true) => count - step,
        });
        let mut lines = next.map(|ix| self.lines[ix]);
        self.chosen = lines.find(|line| self.can_choose(*line)).or(self.chosen);
    }

    pub fn position(&self) -> Option<usize> {
        let chosen = self.chosen?;
        self.lines.iter().position(|line| *line == chosen)
    }

    pub fn toggle(&mut self, group: usize) {
        if self.closed.remove(&group) {
            let was = self.chosen;
            self.arrange();
            // Go on with what has come into view.
            if was == Some(Line::Group(group)) {
                let inside = |line: &Line| self.group_of(*line) == Some(group);
                let mut lines = self.lines.iter().copied().filter(inside);
                self.chosen = lines.find(|line| self.can_choose(*line)).or(self.chosen);
            }
        } else {
            self.closed.insert(group);
            let inside = |line| self.group_of(line) == Some(group);
            if self.chosen.is_none_or(inside) {
                self.chosen = Some(Line::Group(group));
            }
            self.arrange();
        }
    }

    /// Open or close the group of the chosen row.
    fn set_open(&mut self, open: bool) {
        if let Some(group) = self.chosen.and_then(|line| self.group_of(line))
            && self.is_closed(group) == open
        {
            self.toggle(group);
        }
    }
}

/// Whether a kind is this one or a part of it.
fn contains(outer: &str, kind: &str) -> bool {
    outer.is_empty()
        || (kind.strip_prefix(outer)).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

fn word_around(line: &str, at: usize) -> &str {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let Some((before, after)) = line.split_at_checked(at) else {
        return "";
    };
    let start = before.trim_end_matches(is_word).len();
    let end = after.find(|c| !is_word(c)).unwrap_or(after.len());
    &line[start..at + end]
}

/// The key that runs an action like this. The one with the most specific kind
/// wins.
fn key_of<'a>(
    kind: &str,
    preferred: bool,
    keys: &'a [(String, Value, String)],
) -> Option<&'a String> {
    let candidates = keys.iter().rev().filter_map(|(id, args, label)| {
        let wanted = match id.as_str() {
            code_actions::IMPORTS => "source.organizeImports",
            code_actions::ALL => "source.fixAll",
            _ => args["kind"].as_str()?,
        };
        let fits = contains(wanted, kind) && (preferred || args["preferred"] != true);
        fits.then_some((wanted, label))
    });
    let best = candidates.reduce(|best, next| match contains(best.0, next.0) {
        true => next,
        false => best,
    });
    best.map(|(_, label)| label)
}

pub(super) struct Open {
    request: u64,
    pub title: String,
    pub editor: Entity<EditorState>,
    /// The cursor when the list opened.
    pub at: usize,
    pub model: Model,
    /// The key of each action.
    pub keys: Vec<Option<String>>,
    pub help: Vec<host::ActionHelp>,
    pub focus: FocusHandle,
    pub query: Entity<InputState>,
    /// Whether the filter is shown.
    pub filtering: bool,
    pub scroll: ScrollHandle,
    /// The width of all rows, so that the filter doesn't change it.
    pub width: Cell<Option<gpui::Pixels>>,
    /// Whether it is above the line. It stays on its side.
    pub above: Cell<Option<bool>>,
    _typed: Subscription,
}

#[derive(Default)]
pub(super) struct ActionList {
    pub open: Option<Open>,
    /// Show actions that can't run, also the next time.
    all: bool,
    #[cfg(feature = "smoke")]
    pub places: std::cell::RefCell<Vec<(Line, gpui::Bounds<gpui::Pixels>)>>,
}

impl ActionList {
    /// For conditions of shortcuts.
    pub fn context(&self) -> [(&'static str, bool); 2] {
        let open = self.open.as_ref();
        [
            ("codeActionMenuVisible", open.is_some()),
            (
                "codeActionMenuFilterFocused",
                open.is_some_and(|open| open.filtering),
            ),
        ]
    }

    #[cfg(feature = "smoke")]
    pub fn titles(&self) -> Vec<&str> {
        let model = self.open.as_ref().map(|open| &open.model);
        let lines = model.iter().flat_map(|model| {
            model.lines.iter().filter_map(|line| match line {
                Line::Action(ix) => Some(model.items[*ix].label.as_str()),
                Line::Group(_) => None,
            })
        });
        lines.collect()
    }

    #[cfg(feature = "smoke")]
    pub fn is_about(&self, title: &str) -> bool {
        self.open.as_ref().is_some_and(|open| open.title == title)
    }
}

impl Workbench {
    pub(super) fn show_actions(
        &mut self,
        list: host::ActionList,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hide_actions(false, w, cx);
        let tab = self.tabs.get(self.active);
        let shown = tab.filter(|tab| tab.text().and_then(Document::key) == Some(&list.path));
        // Whoever went on to another text doesn't need the list any more.
        let Some(editor) = shown.and_then(Tab::text_editor).cloned() else {
            return self.reply(list.request_id, false, Value::Null);
        };
        let query = cx.new(|cx| InputState::new(w, cx).hint("Search...", w, cx));
        let typed = cx.subscribe_here(&query, w, |app, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change) {
                app.actions_typed(w, cx);
            }
        });
        let bound = self.action_keys(w, cx);
        let keys = list.items.iter().map(|item| {
            let kind = item.kind.as_deref()?;
            key_of(kind, item.preferred, &bound).cloned()
        });
        let state = editor.read(cx);
        let at = state.cursor();
        if state.range_to_bounds(&(at..at)).is_none() {
            let place = Pos::at(state.text(), at);
            Self::reveal_editor(&editor, place, place, 0, cx);
        }
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        self.action_list.open = Some(Open {
            request: list.request_id,
            title: list.title,
            editor,
            at,
            keys: keys.collect(),
            model: Model::new(list.items, list.groups, self.action_list.all),
            help: list.documentation,
            focus,
            query,
            filtering: false,
            scroll: Default::default(),
            width: Default::default(),
            above: Default::default(),
            _typed: typed,
        });
        self.say_action(cx);
        cx.notify();
    }

    /// The keys of commands that run code actions.
    fn action_keys(&self, w: &Window, cx: &App) -> Vec<(String, Value, String)> {
        use code_actions::{ALL, ANY, IMPORTS, REFACTOR, SOURCE};
        let mut keys = Vec::new();
        for (id, _, key) in COMMANDS.iter().filter(|(id, ..)| *id == IMPORTS) {
            let label = self.list_key(id, [*key].into_iter(), w, cx);
            keys.extend(label.map(|label| ((*id).to_owned(), Value::Null, label)));
        }
        keys.extend(self.keys_with_args(&[REFACTOR, ANY, SOURCE, IMPORTS, ALL]));
        keys
    }

    /// Close the list without an action.
    pub(super) fn hide_actions(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.action_list.open.take() {
            self.reply(open.request, false, Value::Null);
            if back {
                w.focus(&open.editor.focus_handle(cx), cx);
            }
            cx.notify();
        }
    }

    /// The extension host has gone, and with it the question.
    pub(super) fn forget_actions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.action_list.open.take() {
            w.focus(&open.editor.focus_handle(cx), cx);
        }
    }

    /// The list goes when something else gets the keyboard.
    pub(super) fn sync_actions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &self.action_list.open else {
            return;
        };
        if !open.focus.is_focused(w) && !open.query.focus_handle(cx).is_focused(w) {
            self.hide_actions(false, w, cx);
        }
    }

    fn answer_actions(&mut self, answer: Value, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.action_list.open.take() {
            w.focus(&open.editor.focus_handle(cx), cx);
            self.reply(open.request, true, answer);
            cx.notify();
        }
    }

    pub(super) fn accept_action(
        &mut self,
        line: Option<Line>,
        preview: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &self.action_list.open else {
            return;
        };
        match line {
            Some(Line::Action(ix)) if open.model.items[ix].disabled.is_none() => {
                self.answer_actions(json!({"index":ix, "preview":preview}), w, cx);
            }
            Some(Line::Group(group)) => self.toggle_actions(group, cx),
            _ => {}
        }
    }

    pub(super) fn open_action_help(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.answer_actions(json!({"documentation":ix}), w, cx);
    }

    pub(super) fn toggle_actions(&mut self, group: usize, cx: &mut Context<Self>) {
        self.change_actions(|model| model.toggle(group), cx);
    }

    /// Show or hide what can't run.
    pub(super) fn toggle_disabled_actions(&mut self, cx: &mut Context<Self>) {
        self.action_list.all ^= true;
        if let Some(open) = &self.action_list.open {
            open.width.take();
        }
        let all = self.action_list.all;
        self.change_actions(
            |model| {
                model.all = all;
                model.arrange();
            },
            cx,
        );
    }

    /// The mouse is over a row.
    pub(super) fn point_at_action(&mut self, line: Line, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.action_list.open
            && open.model.chosen != Some(line)
            && open.model.can_choose(line)
        {
            open.model.chosen = Some(line);
            cx.notify();
        }
    }

    fn change_actions(&mut self, change: impl FnOnce(&mut Model), cx: &mut Context<Self>) {
        let Some(open) = &mut self.action_list.open else {
            return;
        };
        let before = open.model.chosen;
        change(&mut open.model);
        if let Some(at) = open.model.position() {
            // The title above the first action stays in view.
            let title = at > 0 && matches!(open.model.lines[at - 1], Line::Group(_));
            open.scroll.scroll_to_item(at);
            if at == 1 && title {
                open.scroll.scroll_to_item(0);
            }
        }
        if open.model.chosen != before {
            self.say_action(cx);
        }
        cx.notify();
    }

    /// Tell a screen reader what the chosen action is about.
    fn say_action(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.action_list.open else {
            return;
        };
        let Some(Line::Action(ix)) = open.model.chosen else {
            return;
        };
        let item = &open.model.items[ix];
        if let Some(start) = item.problem {
            let text = open.editor.read(cx).text();
            let row = text.slice_line(start.line).to_string();
            let word = word_around(&row, start.byte(text) - text.line_start_offset(start.line));
            let (line, column) = (start.line + 1, start.character + 1);
            self.announce(
                format!("Context: {word} at line {line} and column {column}."),
                cx,
            );
        }
    }

    fn actions_typed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.action_list.open else {
            return;
        };
        let text = open.query.read(cx).value().to_string();
        if text.is_empty() && open.filtering {
            open.filtering = false;
            w.focus(&open.focus, cx);
        }
        self.change_actions(|model| model.filter(&text), cx);
    }

    /// The first letter opens the filter.
    pub(super) fn type_in_actions(
        &mut self,
        event: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = event.keystroke.modifiers;
        let letters = event.keystroke.key_char.clone().unwrap_or_default();
        let Some(open) = &mut self.action_list.open else {
            return;
        };
        if open.filtering
            || letters.trim().is_empty()
            || letters.chars().any(char::is_control)
            || (mods.control != mods.alt)
            || mods.platform
        {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
        open.filtering = true;
        w.focus(&open.query.focus_handle(cx), cx);
        let query = open.query.clone();
        query.update(cx, |query, cx| query.set_value(letters.clone(), w, cx));
        self.change_actions(|model| model.filter(&letters), cx);
    }

    pub(super) fn action_list_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(open) = &self.action_list.open else {
            return false;
        };
        let has_keys = open.focus.is_focused(w) || open.query.focus_handle(cx).is_focused(w);
        if !has_keys || w.has_pending_keystrokes() || open.query.read(cx).is_composing() {
            return false;
        }
        let Some(id) = command(key, open.filtering, cx.platform_info().os) else {
            return false;
        };
        !self.takes_key(id, key, w, cx) && self.action_list_command(id, w, cx)
    }

    /// Runs a command of the list. Tells whether it is one.
    pub(super) fn action_list_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !handles(id) {
            return false;
        }
        let Some(open) = &self.action_list.open else {
            return true;
        };
        if !allows(id, open.filtering) {
            return true;
        }
        let chosen = open.model.chosen;
        match id {
            ACCEPT | PREVIEW => {
                if let Some(Line::Action(_)) = chosen {
                    self.accept_action(chosen, id == PREVIEW, w, cx);
                }
            }
            HIDE => self.hide_actions(true, w, cx),
            CLEAR => {
                let (query, focus) = (open.query.clone(), open.focus.clone());
                query.update(cx, |query, cx| query.set_value("", w, cx));
                if let Some(open) = &mut self.action_list.open {
                    open.filtering = false;
                }
                w.focus(&focus, cx);
                self.change_actions(|model| model.filter(""), cx);
            }
            NEXT => self.change_actions(|model| model.step(false), cx),
            PREVIOUS => self.change_actions(|model| model.step(true), cx),
            CLOSE_GROUP => self.change_actions(|model| model.set_open(false), cx),
            OPEN_GROUP => self.change_actions(|model| model.set_open(true), cx),
            _ => self.accept_action(chosen, false, w, cx),
        }
        true
    }

    #[cfg(feature = "smoke")]
    pub(super) fn point_at_title(&mut self, title: &str, cx: &mut Context<Self>) {
        let model = self.action_list.open.as_ref().map(|open| &open.model);
        let ix = model.and_then(|model| model.items.iter().position(|item| item.label == title));
        self.point_at_action(Line::Action(ix.unwrap()), cx);
    }

    /// The text that the chosen action is about.
    pub(super) fn action_marks(&self, editor: &Entity<EditorState>, cx: &App) -> Vec<Range<usize>> {
        let open = self.action_list.open.as_ref();
        let Some(open) = open.filter(|open| open.editor == *editor) else {
            return vec![];
        };
        let Some(Line::Action(ix)) = open.model.chosen else {
            return vec![];
        };
        let text = editor.read(cx).text();
        let marks = open.model.items[ix].marks.iter();
        marks
            .map(|[start, end]| start.byte(text)..end.byte(text))
            .filter(|range| range.start < range.end)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(all: bool) -> Model {
        let item = |label: &str, group, off: bool| ActionItem {
            label: label.into(),
            group: Some(group),
            disabled: off.then(|| "Not here".to_owned()),
            ..Default::default()
        };
        let items = vec![
            item("Add import", 0, false),
            item("Extract method", 1, true),
            item("Extract constant", 1, false),
            item("Sort imports", 2, false),
        ];
        let group = |title: &str| ActionGroup {
            title: title.into(),
            icon: None,
        };
        let groups = ["Quick Fix", "Extract", "Source Action"].map(group);
        Model::new(items, groups.into(), all)
    }

    use Line::{Action, Group};

    #[test]
    fn the_arrow_keys_skip_titles_and_go_around() {
        let mut list = model(false);
        let lines = [
            Group(0),
            Action(0),
            Group(1),
            Action(2),
            Group(2),
            Action(3),
        ];
        assert_eq!(
            (&list.lines[..], list.chosen),
            (&lines[..], Some(Action(0)))
        );
        list.step(false);
        assert_eq!(list.chosen, Some(Action(2)));
        list.step(false);
        list.step(false);
        assert_eq!(list.chosen, Some(Action(0)));
        list.step(true);
        assert_eq!(list.chosen, Some(Action(3)));
    }

    #[test]
    fn what_cannot_run_is_shown_but_not_chosen() {
        let mut list = model(true);
        assert!(list.has_more() && list.lines.contains(&Action(1)));
        list.step(false);
        assert_eq!(list.chosen, Some(Action(2)));
        // Without anything else it is always there.
        let mut items = std::mem::take(&mut list.items);
        items.truncate(2);
        items.remove(0);
        let list = Model::new(items, vec![], false);
        assert_eq!((list.lines.len(), list.chosen), (2, None));
        assert!(!list.has_more());
    }

    #[test]
    fn a_closed_group_keeps_its_title() {
        let mut list = model(false);
        list.step(false);
        list.set_open(true);
        assert_eq!(list.chosen, Some(Action(2)));
        list.set_open(false);
        assert_eq!(list.chosen, Some(Group(1)));
        assert!(!list.lines.contains(&Action(2)));
        // The title is a row for the keys now.
        list.step(true);
        list.step(false);
        assert_eq!(list.chosen, Some(Group(1)));
        list.set_open(true);
        assert_eq!(list.chosen, Some(Action(2)));
        // Closing another one moves nothing.
        list.toggle(0);
        assert_eq!(list.chosen, Some(Action(2)));
    }

    #[test]
    fn a_filter_finds_in_closed_groups_too() {
        let mut list = model(false);
        list.toggle(2);
        list.filter("IMPORT");
        assert_eq!(list.lines, [Action(0), Action(3)]);
        list.filter("sort");
        assert_eq!(list.chosen, Some(Action(3)));
        list.filter("nothing");
        assert_eq!((list.lines.len(), list.chosen), (0, None));
        list.step(false);
        list.filter("");
        assert_eq!(list.lines.last(), Some(&Group(2)));
        assert_eq!(list.chosen, Some(Action(0)));
    }

    #[test]
    fn keys_depend_on_the_filter() {
        use OperatingSystem::{Mac, Windows};
        let read = |keys: &'static str, filtering, os| {
            command(&Keystroke::parse(keys).unwrap(), filtering, os)
        };
        assert_eq!(read("escape", false, Windows), Some(HIDE));
        assert_eq!(read("escape", true, Windows), Some(CLEAR));
        assert_eq!(read("left", false, Windows), Some(CLOSE_GROUP));
        assert_eq!(read("left", true, Windows), None);
        assert_eq!(read("space", true, Windows), None);
        assert_eq!(read("ctrl-.", true, Windows), Some(ACCEPT));
        assert_eq!(read("ctrl-enter", false, Windows), Some(PREVIEW));
        assert_eq!(read("cmd-enter", false, Mac), Some(PREVIEW));
        assert_eq!(read("ctrl-n", false, Mac), Some(NEXT));
        assert_eq!(read("ctrl-n", false, Windows), None);
        assert!(keys(Mac).chain(keys(Windows)).all(|(id, _)| handles(id)));
    }

    #[test]
    fn the_word_of_a_problem_has_a_name() {
        assert_eq!(word_around("let né_1 = 2;", 4), "né_1");
        assert_eq!(word_around("let né_1 = 2;", 7), "né_1");
        assert_eq!(word_around("a = 2;", 1), "a");
        assert_eq!((word_around("a = 2;", 2), word_around("é", 1)), ("", ""));
    }

    #[test]
    fn the_most_specific_shortcut_belongs_to_an_action() {
        let key = |id: &str, args, label: &str| (id.to_owned(), args, label.to_owned());
        let keys = [
            key(code_actions::IMPORTS, Value::Null, "Sort"),
            key(
                code_actions::REFACTOR,
                json!({"kind":"refactor.extract"}),
                "Extract",
            ),
            key(code_actions::REFACTOR, json!({"kind":"refactor"}), "Any"),
            key(
                code_actions::ANY,
                json!({"kind":"quickfix", "preferred":true}),
                "Fix",
            ),
            key(code_actions::REFACTOR, Value::Null, "Menu"),
        ];
        let find = |kind, preferred| key_of(kind, preferred, &keys).map(String::as_str);
        assert_eq!(find("refactor.extract.function", false), Some("Extract"));
        assert_eq!(find("refactor.extracted", false), Some("Any"));
        assert_eq!(find("source.organizeImports", false), Some("Sort"));
        assert_eq!(find("quickfix", true), Some("Fix"));
        assert_eq!(find("quickfix", false), None);
    }
}
