//! Chat sessions and drafts live in this window. The host keeps the model's
//! conversation separately, so UI history can never be sent to a different model.
use super::*;
use gpui::{Keystroke, ScrollHandle, px};
use gpui_kit::component::{input::TextareaState, text::TextViewState};
use host::chat::{Button, Done, Followup, Model, Participant, Progress};
mod attachments;
mod participants;
mod tools;
use attachments::{Attachment, Choice};
use host::chat::Tool;
use participants::{Message, Suggestion};

const MAX_CHATS: usize = 12;
const MAX_TURNS: usize = 40;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Menu {
    Models,
    History,
    Suggestions,
    Context,
    Tools,
}

pub(super) struct Chat {
    pub input: Entity<TextareaState>,
    pub models: Vec<Model>,
    pub participants: Vec<Participant>,
    pub tools: Vec<Tool>,
    pub suggestions: Vec<Suggestion>,
    pub context_choices: Vec<Choice>,
    pub loading: bool,
    pub opened: bool,
    pub error: Option<String>,
    pub current: Session,
    pub history: VecDeque<Session>,
    pub menu: Option<Menu>,
    pub cursor: usize,
    pub menu_scroll: ScrollHandle,
    sequence: u64,
}

#[derive(Default)]
pub(super) struct Session {
    pub id: u64,
    pub model: Option<String>,
    pub turns: VecDeque<Turn>,
    pub scroll: ScrollHandle,
    pub draft: SharedString,
    pub tools: Vec<Tool>,
    pub attachments: Vec<Attachment>,
}

pub(super) struct Turn {
    pub id: u64,
    pub prompt: String,
    pub tools: Vec<Tool>,
    pub attachments: Vec<Attachment>,
    pub label: String,
    pub response: String,
    pub markdown: Entity<TextViewState>,
    pub running: bool,
    pub stopping: bool,
    pub participant: Option<String>,
    pub status: Option<String>,
    pub buttons: Vec<Button>,
    pub followups: Vec<Followup>,
    pub vote: Option<bool>,
    pub error: Option<String>,
}

impl Session {
    pub fn running(&self) -> Option<&Turn> {
        self.turns.back().filter(|turn| turn.running)
    }

    fn follow_output(&self) {
        if self.scroll.max_offset().y + self.scroll.offset().y < px(24.) {
            self.scroll.scroll_to_bottom();
        }
    }
}

impl Chat {
    pub fn new(window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 7)
                .placeholder("Ask a question")
        });
        cx.subscribe(&input, |app, input, event: &InputEvent, cx| {
            if input == app.chat.input && matches!(event, InputEvent::Change) {
                app.chat.suggest(false, cx);
                cx.notify();
            }
        })
        .detach();
        Self {
            input,
            models: vec![],
            participants: vec![],
            tools: vec![],
            suggestions: vec![],
            context_choices: vec![],
            loading: false,
            opened: false,
            error: None,
            current: Session {
                id: 1,
                ..Default::default()
            },
            history: VecDeque::new(),
            menu: None,
            cursor: 0,
            menu_scroll: ScrollHandle::new(),
            sequence: 1,
        }
    }

    pub fn model(&self) -> Option<&Model> {
        let id = self.current.model.as_ref()?;
        self.models.iter().find(|m| &m.id == id)
    }

    pub fn discovered(&mut self, models: Vec<Model>, error: Option<String>) {
        self.loading = false;
        self.error = error;
        self.models = models;
        if self.current.model.is_none() && self.models.len() == 1 {
            self.current.model = Some(self.models[0].id.clone());
        }
        if self.menu == Some(Menu::Models) {
            self.cursor = 0;
            if self.models.is_empty() {
                self.menu = None;
            }
        }
    }

    fn active(&mut self, session: u64, id: u64) -> Option<&mut Turn> {
        let session = std::iter::once(&mut self.current)
            .chain(self.history.iter_mut())
            .find(|s| s.id == session && s.running().is_some_and(|t| t.id == id))?;
        session.follow_output();
        session.turns.back_mut()
    }

    pub fn progress(&mut self, part: Progress, cx: &mut Context<Workbench>) {
        let Some(turn) = self.active(part.session, part.id) else {
            return;
        };
        if turn.stopping {
            return;
        }
        if let Some(status) = part.status {
            turn.status = Some(status);
        }
        if let Some(button) = part.button {
            turn.buttons.push(button);
        }
        if let Some(text) = part.text {
            turn.response.push_str(&text);
            turn.markdown.update(cx, |md, cx| md.push_str(&text, cx));
        }
    }

    pub fn done(&mut self, result: Done) {
        let Some(turn) = self.active(result.session, result.id) else {
            return;
        };
        turn.running = false;
        turn.followups = result.followups;
        turn.stopping = false;
        turn.error = if result.cancelled {
            Some("Stopped".into())
        } else {
            result.error
        };
    }

    fn menu_len(&self, menu: Menu) -> usize {
        match menu {
            Menu::Models => self.models.len(),
            Menu::History => self.history.len(),
            Menu::Suggestions => self.suggestions.len(),
            Menu::Context => self.context_choices.len(),
            Menu::Tools => self.tools.len(),
        }
    }

    fn next_id(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }
}

impl Workbench {
    pub(super) fn open_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let enabled = !self.disable_extensions && self.trust.trusted;
        if enabled && self.host.is_none() {
            self.start_host(window, cx);
        }
        self.secondary.visible = true;
        self.secondary.chat = true;
        self.secondary.selected = None;
        self.chat.menu = None;
        self.chat.opened = true;
        self.sync_panels();
        if enabled && self.host.is_some() && !self.chat.loading {
            self.chat.loading = true;
            self.send(json!({"type":"chat","op":"models"}));
        }
        window.focus(&self.chat.input.focus_handle(cx), cx);
        cx.notify();
    }

    fn replace_prompt(&self, text: SharedString, w: &mut Window, cx: &mut Context<Self>) {
        let end = text.len();
        self.chat.input.update(cx, |input, cx| {
            input.set_value(text, w, cx);
            input.set_selected_range(end..end, cx);
        });
        w.focus(&self.chat.input.focus_handle(cx), cx);
    }

    fn switch_chat(
        &mut self,
        mut next: Session,
        keep_draft: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = self.chat.input.read(cx).value();
        if keep_draft {
            next.draft = draft;
            next.tools = std::mem::take(&mut self.chat.current.tools);
            next.attachments = std::mem::take(&mut self.chat.current.attachments);
        } else {
            self.chat.current.draft = draft;
        }
        let prompt = std::mem::take(&mut next.draft);
        let previous = std::mem::replace(&mut self.chat.current, next);
        if !previous.turns.is_empty()
            || !previous.draft.is_empty()
            || !previous.tools.is_empty()
            || !previous.attachments.is_empty()
        {
            self.chat.history.push_front(previous);
        }
        if self.chat.history.len() >= MAX_CHATS {
            let ix = self
                .chat
                .history
                .iter()
                .rposition(|s| s.running().is_none())
                .unwrap_or(MAX_CHATS - 1);
            self.remove_chat(ix, cx);
        }
        self.chat.menu = None;
        self.replace_prompt(prompt, w, cx);
        cx.notify();
    }

    pub(super) fn remove_chat(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(old) = self.chat.history.remove(index) {
            self.send(json!({"type":"chat","op":"clear","session":old.id}));
        }
        self.chat.cursor = self
            .chat
            .cursor
            .min(self.chat.history.len().saturating_sub(1));
        if self.chat.history.is_empty() {
            self.chat.menu = None;
        }
        cx.notify();
    }

    pub(super) fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.chat.model().map(|m| m.id.clone());
        let session = Session {
            id: self.chat.next_id(),
            model,
            ..Default::default()
        };
        self.switch_chat(session, false, window, cx);
    }

    pub(super) fn chat_menu(&mut self, menu: Menu, w: &mut Window, cx: &mut Context<Self>) {
        if menu == Menu::Context {
            self.chat.context_choices = self.context_choices(cx);
        }
        self.chat.menu =
            (self.chat.menu != Some(menu) && self.chat.menu_len(menu) > 0).then_some(menu);
        self.chat.cursor = match menu {
            Menu::Models => self
                .chat
                .models
                .iter()
                .position(|m| Some(&m.id) == self.chat.current.model.as_ref())
                .unwrap_or(0),
            Menu::History | Menu::Suggestions | Menu::Context | Menu::Tools => 0,
        };
        self.chat.menu_scroll.scroll_to_item(self.chat.cursor);
        w.focus(&self.chat.input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn choose_chat(
        &mut self,
        menu: Menu,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chat.menu = None;
        match menu {
            Menu::Models => {
                let Some(model) = self.chat.models.get(index).map(|m| m.id.clone()) else {
                    return;
                };
                if self.chat.current.turns.is_empty() {
                    self.chat.current.model = Some(model);
                } else if self.chat.current.model.as_ref() != Some(&model) {
                    let next = Session {
                        id: self.chat.next_id(),
                        model: Some(model),
                        ..Default::default()
                    };
                    self.switch_chat(next, true, w, cx);
                }
            }
            Menu::Context => self.choose_context(index, w, cx),
            Menu::Tools => self.pick_tool(index, cx),
            Menu::Suggestions => {
                if let Some(choice) = self.chat.suggestions.get(index) {
                    self.replace_prompt(choice.value.clone().into(), w, cx);
                }
            }
            Menu::History => {
                if let Some(next) = self.chat.history.remove(index) {
                    self.switch_chat(next, false, w, cx);
                }
            }
        }
        w.focus(&self.chat.input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn submit_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.chat.current.running().is_some() || self.chat.input.read(cx).is_composing() {
            return;
        }
        let prompt = self.chat.input.read(cx).value().to_string();
        if prompt.trim().is_empty() || !self.require_trust(cx) {
            return;
        }
        if prompt.encode_utf16().count() > 65536 {
            self.message("warn", "Shorten your message to 65,536 UTF-16 units.", cx);
            return;
        }
        let Some(model) = self.chat.model() else {
            self.chat_menu(Menu::Models, w, cx);
            return;
        };
        match participants::parse(&self.chat.participants, &prompt, &model.name) {
            Ok(message) => self.send_chat_message(message, true, w, cx),
            Err(error) => self.message("warn", error, cx),
        }
    }

    fn send_chat_message(
        &mut self,
        message: Message,
        clear_input: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Message {
            participant,
            command,
            body,
            display: prompt,
            label,
        } = message;
        // Follow-up buttons may be clicked while a separate draft is pending.
        let tool_refs = if clear_input && participant.is_some() {
            match tools::references(&body, &self.chat.tools, &self.chat.current.tools) {
                Ok(references) => references,
                Err(error) => {
                    self.message("warn", error, cx);
                    return;
                }
            }
        } else {
            Vec::new()
        };
        let attachments = if clear_input {
            let Some(items) = self.take_context(participant.as_deref(), cx) else {
                return;
            };
            self.chat.current.tools.clear();
            items
        } else {
            Vec::new()
        };
        let id = self.chat.next_id();
        let session = &self.chat.current;
        self.send(
            json!({"type":"chat","op":"send","session":session.id,"id":id,"model":session.model,
            "prompt":body,"participant":participant,"command":command,"attachments":attachments,
            "toolReferences":tool_refs}),
        );
        let session = &mut self.chat.current;
        session.turns.push_back(Turn {
            id,
            prompt,
            attachments,
            tools: tools::distinct(tool_refs),
            label,
            response: String::new(),
            markdown: cx.new(|cx| TextViewState::markdown("", cx)),
            running: true,
            stopping: false,
            participant,
            status: None,
            buttons: vec![],
            followups: vec![],
            vote: None,
            error: None,
        });
        if session.turns.len() > MAX_TURNS {
            session.turns.pop_front();
        }
        session.scroll.scroll_to_bottom();
        self.chat.menu = None;
        if clear_input {
            self.replace_prompt(SharedString::default(), w, cx);
        } else {
            w.focus(&self.chat.input.focus_handle(cx), cx);
        }
        cx.notify();
    }

    pub(super) fn stop_chat(&mut self, cx: &mut Context<Self>) {
        let session = self.chat.current.id;
        if let Some(turn) = self
            .chat
            .current
            .turns
            .back_mut()
            .filter(|t| t.running && !t.stopping)
        {
            turn.stopping = true;
            let id = turn.id;
            self.send(json!({"type":"chat","op":"cancel","session":session,"id":id}));
            cx.notify();
        }
    }

    pub(super) fn chat_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.secondary.visible
            || !self.secondary.chat
            || !self.chat.input.focus_handle(cx).is_focused(w)
            || self.chat.input.read(cx).is_composing()
            || key.modifiers.modified()
        {
            return false;
        }
        if key.key == "escape" {
            if self.chat.menu.take().is_none() {
                if self.chat.current.running().is_some() {
                    self.stop_chat(cx);
                } else {
                    self.focus_editor(w, cx);
                }
            }
        } else if let Some(menu) = self.chat.menu {
            let len = self.chat.menu_len(menu);
            match key.key.as_str() {
                "up" => self.chat.cursor = (self.chat.cursor + len - 1) % len,
                "down" => self.chat.cursor = (self.chat.cursor + 1) % len,
                "tab" if menu == Menu::Suggestions => {
                    self.choose_chat(menu, self.chat.cursor, w, cx)
                }
                "enter" => self.choose_chat(menu, self.chat.cursor, w, cx),
                _ => return false,
            }
            self.chat.menu_scroll.scroll_to_item(self.chat.cursor);
        } else if key.key == "enter" {
            self.submit_chat(w, cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }
}
