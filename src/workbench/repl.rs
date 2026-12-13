//! The console input has its own history and completion lifetime. It must
//! never edit a source buffer or apply a suggestion from a different pause.
use super::*;
use gpui::{App, Keystroke, ScrollHandle};
use gpui_kit::component::input::TextareaState;
use host::debug::ConsoleItem;

pub(super) struct Repl {
    pub input: Entity<TextareaState>,
    pub scroll: ScrollHandle,
    pub context: Option<String>,
    pub menu: Option<Request>,
    triggers: Option<Vec<String>>,
    generation: u64,
    history: History,
    accepted: Option<SharedString>,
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
}

impl Repl {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 4)
                .placeholder("Evaluate expression")
        });
        cx.subscribe_in(
            &input,
            window,
            |app, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    app.repl.history.browsing = None;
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
            },
        )
        .detach();
        cx.observe_in(&input, window, |app, input, _, cx| {
            if app
                .repl
                .menu
                .as_ref()
                .is_some_and(|menu| !menu.valid(input.read(cx)))
            {
                app.dismiss_console_items(cx);
            }
        })
        .detach();
        Self {
            input,
            scroll: ScrollHandle::new(),
            menu: None,
            triggers: None,
            context: None,
            generation: 0,
            history: History::default(),
            accepted: None,
        }
    }

    pub(super) fn reset(&mut self, window: &mut Window, cx: &mut Context<Workbench>) {
        self.configure(None, None);
        self.history = History::default();
        self.accepted = None;
        self.input.update(cx, |q, cx| q.set_value("", window, cx));
    }

    pub(super) fn configure(&mut self, context: Option<String>, triggers: Option<Vec<String>>) {
        self.context = context;
        self.triggers = triggers;
        self.menu = None;
    }

    pub(super) fn receive(&mut self, id: u64, context: String, items: Vec<ConsoleItem>, cx: &App) {
        if self.context.as_ref() == Some(&context)
            && let Some(menu) = self.menu.as_mut().filter(|m| m.id == id)
        {
            if items.is_empty() || !menu.valid(self.input.read(cx)) {
                self.menu = None;
            } else {
                menu.items = items;
            }
        }
    }
}

impl Workbench {
    fn console_focused(&self, window: &Window, cx: &App) -> bool {
        self.bottom_visible
            && self.bottom == Bottom::Debug
            && self.picker.is_none()
            && self.repl.context.is_some()
            && self.repl.input.focus_handle(cx).is_focused(window)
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
            let _ = app.update_in(cx, |app, window, cx| {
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
        self.repl.history.browsing = None;
        self.repl.accepted = Some(self.repl.input.update(cx, |q, cx| {
            q.set_selected_range(item.start..item.end, cx);
            q.replace(item.insert.clone(), window, cx);
            q.set_selected_range(item.start + item.anchor..item.start + item.head, cx);
            q.value()
        }));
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
        let expression = self.repl.input.read(cx).value();
        match key.key.as_str() {
            "up" | "down" => {
                let cursor = self.repl.input.read(cx).cursor();
                if key.key == "up" && expression[..cursor].contains('\n')
                    || key.key == "down" && expression[cursor..].contains('\n')
                {
                    return false;
                }
                self.dismiss_console_items(cx);
                if let Some(value) = self.repl.history.step(key.key == "up", &expression) {
                    self.repl.input.update(cx, |q, cx| {
                        let end = value.len();
                        q.set_value(value, window, cx);
                        q.set_selected_range(end..end, cx);
                    });
                }
            }
            "enter" => {
                self.dismiss_console_items(cx);
                if !expression.trim().is_empty() && self.require_trust(cx) {
                    self.send(
                        json!({"type":"debug","action":"repl","sessionId":self.debug.session_id,
                        "context":self.repl.context,"expression":expression.as_ref()}),
                    );
                    self.repl.history.record(&expression);
                    self.repl
                        .input
                        .update(cx, |q, cx| q.set_value("", window, cx));
                    self.repl.scroll.scroll_to_bottom();
                }
            }
            _ => return false,
        }
        true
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
}
