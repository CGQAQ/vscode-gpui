//! The console input has its own history and completion lifetime. It must
//! never edit a source buffer or apply a suggestion from a different pause.
pub(super) mod ansi;
#[cfg(test)]
mod cases;
mod commands;
mod consoles;
mod filter;
mod rows;
mod transcript;
mod trees;
use super::*;
use crate::workbench::locale::Hint;
pub(super) use commands::{FILTER, FIND, Part, handles};
use consoles::Consoles;
use filter::Filter;
use gpui::{App, FocusHandle, Keystroke, ScrollHandle};
use gpui_kit::component::input::TextareaState;
use host::debug::{ConsoleItem, Output};
use regex::Regex;
pub(super) use rows::{Look, Rows};
use std::ops::Range;
pub(super) use transcript::{Key, Limits, Line, Tone, preferences};

pub(super) struct Repl {
    pub input: Entity<TextareaState>,
    consoles: Consoles,
    focus_requested: Option<String>,
    pub context: Option<String>,
    pub menu: Option<Request>,
    triggers: Option<Vec<String>>,
    generation: u64,
    accepted: Option<SharedString>,
    pub lines_focus: FocusHandle,
    pub filter_field: Entity<InputState>,
    filter: Filter,
    /// How often the filter changed.
    edits: u64,
    pub find_field: Entity<InputState>,
    find_word: Option<Regex>,
    pub is_finding: bool,
}

pub(super) struct Request {
    pub id: u64,
    pub items: Vec<ConsoleItem>,
    pub selected: usize,
    pub scroll: ScrollHandle,
    text: SharedString,
    cursor: usize,
    sent: bool,
}

impl Request {
    fn valid(&self, input: &TextareaState) -> bool {
        !input.is_composing()
            && input.selected_range() == (self.cursor..self.cursor)
            && input.value() == self.text
    }
}

#[derive(Default)]
struct History {
    entries: VecDeque<String>,
    browsing: Option<(usize, String)>,
}

impl History {
    fn record(&mut self, text: &str) {
        self.browsing = None;
        if text.len() > 32768 {
            return;
        }
        self.entries.retain(|old| old != text);
        self.entries.push_back(text.to_owned());
        if self.entries.len() > 100 {
            self.entries.pop_front();
        }
    }

    fn step(&mut self, backwards: bool, draft: &str) -> Option<String> {
        if self.entries.is_empty() || (!backwards && self.browsing.is_none()) {
            return None;
        }
        let (index, _) = self
            .browsing
            .get_or_insert_with(|| (self.entries.len(), draft.to_owned()));
        *index = if backwards {
            index.saturating_sub(1)
        } else {
            *index + 1
        };
        if *index == self.entries.len() {
            return self.browsing.take().map(|(_, original)| original);
        }
        self.entries.get(*index).cloned()
    }

    /// What was typed before and fits the text at the cursor, newest first.
    fn suggest(&self, text: &str, cursor: usize) -> Vec<ConsoleItem> {
        let start = text[..cursor].rfind('\n').map_or(0, |at| at + 1);
        let (above, typed) = text[..cursor].split_at(start);
        let letters = typed.to_lowercase();
        let fits = |entry: &&String| {
            let rest = entry.strip_prefix(above);
            rest.is_some_and(|rest| rest != typed && rest.to_lowercase().contains(&letters))
        };
        let entries = self.entries.iter().rev().filter(fits);
        entries
            .map(|entry| ConsoleItem {
                label: entry.replace('\n', " "),
                kind: "history".into(),
                insert: entry[start..].to_owned(),
                start,
                end: cursor,
                anchor: entry.len() - start,
                head: entry.len() - start,
                ..ConsoleItem::default()
            })
            .collect()
    }
}

impl Repl {
    fn new_input(window: &mut Window, cx: &mut Context<Workbench>) -> Entity<TextareaState> {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 4)
                .hint("Evaluate expression", window, cx)
        });
        cx.subscribe_here(
            &input,
            window,
            |app, input, event: &InputEvent, window, cx| {
                // A blur or programmatic edit queued by a previous console
                // cannot cancel suggestions or history in the current one.
                if *input != app.repl.input || !app.repl.enabled() {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        if let Some(current) = app.repl.consoles.current_mut() {
                            current.history.browsing = None;
                        }
                        // Programmatic replace emits Change as well. Don't open
                        // the same completion menu over a newly accepted edit.
                        if app
                            .repl
                            .accepted
                            .take()
                            .is_none_or(|t| t != app.repl.input.read(cx).value())
                        {
                            app.request_console_items(false, window, cx);
                        }
                    }
                    InputEvent::Blur => app.dismiss_console_items(cx),
                    _ => {}
                }
            },
        )
        .detach();
        cx.observe_here(&input, window, |app, input, _, cx| {
            if input == app.repl.input
                && app
                    .repl
                    .menu
                    .as_ref()
                    .is_some_and(|menu| !menu.valid(input.read(cx)))
            {
                app.dismiss_console_items(cx);
            }
        })
        .detach();
        input
    }

    fn new_field(
        hint: &'static str,
        window: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Entity<InputState> {
        let field = cx.new(|cx| InputState::new(window, cx).hint(hint, window, cx));
        cx.subscribe(&field, |app, field, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                app.repl.read_fields(cx);
                if field == app.repl.filter_field {
                    let text = field.read(cx).value().to_string();
                    app.note_search(page_searches::Field::Console, text, cx);
                }
                cx.notify();
            }
        })
        .detach();
        field
    }

    pub(super) fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        Self {
            input: Self::new_input(window, cx),
            consoles: Consoles::default(),
            focus_requested: None,
            menu: None,
            triggers: None,
            context: None,
            generation: 0,
            accepted: None,
            lines_focus: cx.focus_handle().tab_stop(true),
            filter_field: Self::new_field("Filter (e.g. text, !exclude, \\escape)", window, cx),
            filter: Filter::default(),
            edits: 0,
            find_field: Self::new_field("Find", window, cx),
            find_word: None,
            is_finding: false,
        }
    }

    pub(super) fn reset(&mut self, window: &mut Window, cx: &mut Context<Workbench>) {
        self.sync(&[], None, true, window, cx);
        self.focus_requested = None;
    }

    /// The ids and titles of all consoles.
    pub(super) fn console_names(&self) -> Vec<(String, String)> {
        let choices = self.consoles.choices().into_iter();
        choices.map(|(id, title, _)| (id, title)).collect()
    }

    pub(super) fn enabled(&self) -> bool {
        self.context.is_some()
            && self.consoles.selected == self.consoles.focused
            && self.consoles.current().is_some_and(|entry| entry.live)
    }

    #[cfg(feature = "smoke")]
    pub(super) fn output(&self) -> &VecDeque<Line> {
        self.consoles.output()
    }

    pub(super) fn append(&mut self, session: &str, owner: &str, output: &Output, limits: Limits) {
        self.consoles.append(session, owner, output, limits);
    }

    pub(super) fn receive_values(
        &mut self,
        console: &str,
        line: u64,
        parent: i64,
        items: Vec<host::debug::Variable>,
    ) {
        self.consoles.receive(console, line, parent, items);
    }

    pub(super) fn label(&self) -> Option<String> {
        self.consoles.label()
    }

    // Keep separate editor states so drafts, selection, undo and IME state
    // cannot move between unrelated programs when selecting a new console.
    fn bind_input(&mut self, window: &mut Window, cx: &mut Context<Workbench>) {
        self.menu = None;
        self.accepted = None;
        self.input = if let Some(item) = self.consoles.current_mut().filter(|c| c.live) {
            item.input
                .get_or_insert_with(|| Self::new_input(window, cx))
                .clone()
        } else {
            Self::new_input(window, cx)
        };
    }

    pub(super) fn sync(
        &mut self,
        sessions: &[host::debug::Session],
        selected: Option<&str>,
        focus_changed: bool,
        window: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let previous = self.consoles.selected.clone();
        let was_live = self.consoles.current().is_some_and(|c| c.live);
        self.consoles.sync(sessions, selected, focus_changed);
        if focus_changed {
            self.configure(None, None);
        }
        if previous != self.consoles.selected
            || (was_live && !self.consoles.current().is_some_and(|c| c.live))
        {
            self.bind_input(window, cx);
        }
        if self.focus_requested != self.consoles.selected {
            self.focus_requested = None;
        }
    }

    pub(super) fn restart(&mut self, from: &str, to: &str) {
        self.consoles.restart(from, to);
        if self.focus_requested.as_deref() == Some(from) {
            self.focus_requested = Some(to.to_owned());
        }
    }

    pub(super) fn configure(&mut self, context: Option<String>, triggers: Option<Vec<String>>) {
        self.context = context;
        self.triggers = triggers;
        self.menu = None;
    }

    pub(super) fn receive(
        &mut self,
        id: u64,
        context: String,
        mut items: Vec<ConsoleItem>,
        recalls: bool,
        cx: &App,
    ) {
        if self.context.as_ref() == Some(&context)
            && let Some(menu) = self.menu.as_mut().filter(|m| m.id == id)
        {
            let history = self.consoles.current().map(|console| &console.history);
            let typed = history.filter(|_| recalls);
            let typed = typed.map(|history| history.suggest(&menu.text, menu.cursor));
            for item in typed.into_iter().flatten() {
                if !items.iter().any(|other| other.label == item.label) {
                    items.push(item);
                }
            }
            if items.is_empty() || !menu.valid(self.input.read(cx)) {
                self.menu = None;
            } else {
                menu.items = items;
            }
        }
    }
}

impl Workbench {
    pub(super) fn choose_debug_console(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.repl.consoles.get(id) else {
            return;
        };
        let live = item.live;
        self.dismiss_console_items(cx);
        if self.repl.consoles.selected.as_deref() != Some(id) {
            self.repl.consoles.selected = Some(id.to_owned());
            self.repl.bind_input(window, cx);
        }
        self.repl.focus_requested = None;
        if live && self.repl.consoles.focused.as_deref() != Some(id) {
            self.repl.focus_requested = Some(id.to_owned());
            self.send(json!({"type":"debug","action":"focusConsole","id":id}));
        }
        self.show_bottom(Bottom::Debug, window, cx);
    }

    pub(super) fn debug_console_command(
        &mut self,
        action: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            "evaluate" => {
                // The user may be reading a finished program's output.
                if let Some(id) = self.repl.consoles.focused.clone() {
                    self.choose_debug_console(&id, window, cx);
                } else {
                    self.show_bottom(Bottom::Debug, window, cx);
                }
            }
            "selectConsole" => self.pick(
                Picker::DebugConsoles(self.repl.consoles.choices()),
                window,
                cx,
            ),
            "clearConsole" => {
                let previous = self.repl.consoles.selected.clone();
                self.repl.consoles.clear();
                if self.repl.consoles.selected != previous {
                    self.repl.bind_input(window, cx);
                }
                if self.tab_open(Bottom::Debug) && self.repl.enabled() {
                    window.focus(&self.repl.input.focus_handle(cx), cx);
                }
                cx.notify();
            }
            "copyConsole" => {
                let text = self.repl.visible_text(false);
                if !text.is_empty() {
                    self.copy_text(text, cx);
                }
            }
            _ => {
                if let Some(id) = self.repl.consoles.neighbor(action == "nextConsole") {
                    self.choose_debug_console(&id, window, cx);
                }
            }
        }
    }

    pub(super) fn restore_console_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.repl.focus_requested.take().is_some()
            && self.repl.enabled()
            && self.tab_open(Bottom::Debug)
            && self.picker.is_none()
        {
            window.focus(&self.repl.input.focus_handle(cx), cx);
        }
    }

    pub(super) fn preserve_console_focus(&mut self, window: &Window, cx: &App) {
        if self.tab_open(Bottom::Debug) && self.repl.input.focus_handle(cx).is_focused(window) {
            self.repl
                .focus_requested
                .clone_from(&self.repl.consoles.selected);
        }
    }

    pub(super) fn console_focused(&self, window: &Window, cx: &App) -> bool {
        self.tab_open(Bottom::Debug)
            && self.picker.is_none()
            && self.repl.enabled()
            && self.repl.input.focus_handle(cx).is_focused(window)
    }

    fn submit_console(&mut self, expression: &str, cx: &mut Context<Self>) -> bool {
        if expression.trim().is_empty() || !self.require_trust_in_folder(cx) {
            return false;
        }
        self.send(
            json!({"type":"debug","action":"repl","sessionId":self.debug.session_id,
            "context":self.repl.context,"expression":expression}),
        );
        if let Some(item) = self.repl.consoles.current_mut() {
            item.history.record(expression);
            item.rows.borrow().follow();
        }
        true
    }

    /// Evaluate text of an editor. The focus stays there.
    pub(super) fn evaluate_in_console(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.repl.consoles.selected != self.repl.consoles.focused {
            self.repl
                .consoles
                .selected
                .clone_from(&self.repl.consoles.focused);
            self.repl.bind_input(window, cx);
        }
        self.raise_tab(Bottom::Debug);
        if self.repl.enabled() {
            self.submit_console(text, cx);
        } else {
            self.message("info", "The program can't evaluate text right now.", cx);
        }
        cx.notify();
    }

    fn accept_console_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_console_items(cx);
        let expression = self.repl.input.read(cx).value();
        if self.repl.enabled() && self.submit_console(&expression, cx) {
            let input = &self.repl.input;
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    fn dismiss_console_items(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.repl.menu.take() {
            if request.sent && request.items.is_empty() {
                self.send(json!({"type":"debug","action":"cancelCompletions","sessionId":self.debug.session_id,"id":request.id}));
            }
            cx.notify();
        }
    }

    fn request_console_items(&mut self, explicit: bool, window: &Window, cx: &mut Context<Self>) {
        self.dismiss_console_items(cx);
        let Some(triggers) = &self.repl.triggers else {
            return;
        };
        if !self.console_focused(window, cx) {
            return;
        }
        let input = self.repl.input.read(cx);
        let text = input.value();
        let cursor = input.cursor();
        if input.is_composing()
            || !input.selected_range().is_empty()
            || text.len() > 32768
            || text.encode_utf16().count() > 8192
            || text.contains('\0')
        {
            return;
        }
        let prefix = &text[..cursor];
        if !explicit
            && !triggers.iter().any(|t| prefix.ends_with(t))
            && !prefix.ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '$')
        {
            return;
        }
        let offset = prefix.encode_utf16().count();
        self.repl.generation += 1;
        let id = self.repl.generation;
        self.repl.menu = Some(Request {
            id,
            text,
            cursor,
            sent: false,
            selected: 0,
            items: vec![],
            scroll: ScrollHandle::new(),
        });
        cx.spawn_in(window, async move |app, cx| {
            if !explicit {
                cx.background_executor()
                    .timer(Duration::from_millis(90))
                    .await;
            }
            let _ = app.update_here(cx, |app, window, cx| {
                if !app.console_focused(window, cx) {
                    return;
                }
                let Some(menu) = app.repl.menu.as_mut().filter(|m| m.id == id) else {
                    return;
                };
                if !menu.valid(app.repl.input.read(cx)) {
                    return;
                }
                menu.sent = true;
                let text = menu.text.clone();
                app.send(json!({
                    "type":"debug","action":"completions","sessionId":app.debug.session_id,
                    "context":app.repl.context,"id":id,"offset":offset,"text":text.as_ref()
                }));
            });
        })
        .detach();
    }

    pub(super) fn choose_console_item(
        &mut self,
        id: u64,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.console_focused(window, cx) || self.repl.menu.as_ref().is_none_or(|m| m.id != id) {
            return;
        }
        let menu = self.repl.menu.take().unwrap();
        cx.notify();
        let Some(item) = menu.items.get(index) else {
            return;
        };
        if !menu.valid(self.repl.input.read(cx))
            || menu.text.get(item.start..item.end).is_none()
            || item.insert.get(item.anchor..item.head).is_none()
        {
            return;
        }
        if let Some(item) = self.repl.consoles.current_mut() {
            item.history.browsing = None;
        }
        self.repl.accepted = Some(self.repl.input.update(cx, |q, cx| {
            q.set_selected_range(item.start..item.end, cx);
            q.replace(item.insert.clone(), window, cx);
            q.set_selected_range(item.start + item.anchor..item.start + item.head, cx);
            q.value()
        }));
    }

    pub(super) fn console_cycle_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui::Modifiers;
        if !self.console_focused(window, cx) || self.repl.input.read(cx).is_composing() {
            return false;
        }
        let (modifiers, previous, next) = if cfg!(target_os = "macos") {
            (Modifiers::command() | Modifiers::shift(), "[", "]")
        } else {
            (Modifiers::control(), "pageup", "pagedown")
        };
        if key.modifiers != modifiers {
            return false;
        }
        let action = if key.key == previous {
            "prevConsole"
        } else if key.key == next {
            "nextConsole"
        } else {
            return false;
        };
        self.debug_console_command(action, window, cx);
        true
    }

    pub(super) fn console_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.console_focused(window, cx) || self.repl.input.read(cx).is_composing() {
            return false;
        }
        if key.key == "space" && key.modifiers == gpui::Modifiers::control() {
            self.request_console_items(true, window, cx);
            return true;
        }
        if key.modifiers.modified() {
            return false;
        }
        if key.key == "escape" {
            if self.repl.menu.is_some() {
                self.dismiss_console_items(cx);
            } else {
                self.focus_editor(window, cx);
            }
            return true;
        }
        let accepts = self
            .settings
            .get("debug.console.acceptSuggestionOnEnter", "")
            == "on";
        if key.key == "enter" && !accepts {
            self.accept_console_input(window, cx);
            return true;
        }
        if let Some(menu) = self.repl.menu.as_mut().filter(|m| !m.items.is_empty()) {
            let count = menu.items.len();
            match key.key.as_str() {
                "down" => menu.selected = (menu.selected + 1) % count,
                "up" => menu.selected = (menu.selected + count - 1) % count,
                "pageup" => menu.selected = menu.selected.saturating_sub(6),
                "pagedown" => menu.selected = (menu.selected + 6).min(count - 1),
                "tab" | "enter" => {
                    let (id, index) = (menu.id, menu.selected);
                    self.choose_console_item(id, index, window, cx);
                    return true;
                }
                _ => return false,
            }
            menu.scroll.scroll_to_item(menu.selected);
            cx.notify();
            return true;
        }
        if key.key == "enter" {
            self.accept_console_input(window, cx);
            return true;
        }
        false
    }

    /// Show the expression before or after the one in the input.
    pub(super) fn step_console(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_console_items(cx);
        let expression = self.repl.input.read(cx).value();
        if let Some(item) = self.repl.consoles.current_mut()
            && let Some(value) = item.history.step(back, &expression)
        {
            self.repl.input.update(cx, |q, cx| {
                let end = value.len();
                q.set_value(value, window, cx);
                q.set_selected_range(end..end, cx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_restores_draft_and_bounds_recent_unique_entries() {
        let mut history = History::default();
        assert_eq!(history.step(true, "draft"), None);
        for i in 0..102 {
            history.record(&i.to_string());
        }
        history.record("42");
        assert_eq!(history.entries.len(), 100);
        assert_eq!(history.step(true, "🌕").as_deref(), Some("42"));
        assert_eq!(history.step(true, "42").as_deref(), Some("101"));
        assert_eq!(history.step(false, "101").as_deref(), Some("42"));
        assert_eq!(history.step(false, "42").as_deref(), Some("🌕"));
        assert_eq!(history.step(false, "🌕"), None);
    }

    #[test]
    fn suggests_what_was_typed_before() {
        let mut history = History::default();
        for text in ["count + 1", "total", "Count", "if a:\ncount"] {
            history.record(text);
        }
        let labels = |text: &str| {
            let items = history.suggest(text, text.len()).into_iter();
            items
                .map(|i| (i.label, i.insert, i.start))
                .collect::<Vec<_>>()
        };
        assert_eq!(labels("Count").len(), 2);
        assert_eq!(labels("co")[0].0, "if a: count");
        assert_eq!(
            labels("co")[1..],
            [
                ("Count".into(), "Count".into(), 0),
                ("count + 1".into(), "count + 1".into(), 0)
            ]
        );
        assert_eq!(
            labels("if a:\nc"),
            [("if a: count".into(), "count".into(), 6)]
        );
        assert_eq!(labels("").len(), 4);
        assert!(labels("x").is_empty());
    }
}
