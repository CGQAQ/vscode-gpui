//! The messages that programs in terminals show as notifications of the
//! window, and what those programs hear about them.
use super::*;
use crate::{
    terminal::notify::{Message, Note, When},
    workbench::notices::{
        model::{Act, Button, Level, Notice, Owner, Reply, Source},
        text::Text,
    },
};

const SETTING: &str = "terminal.integrated.enableNotifications";

pub(super) struct Told {
    key: u64,
    term: Id,
    message: Message,
    /// Takes it away again.
    _end: Option<gpui::Task<()>>,
}

/// Who took a message away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Over {
    /// The user, with a button of the message or without one.
    Chosen(Option<usize>),
    /// The user did not want it, or its time is over.
    Dropped,
}

/// What it looks like in the window.
fn notice(message: &Message, text: String) -> Notice {
    let urgent = message.urgency == Some(2);
    let level = if urgent { Level::Warning } else { Level::Info };
    let buttons = message.buttons().into_iter().map(|(number, label)| Button {
        label,
        act: Act::Program(Reply::Button(number)),
    });
    let mut notice = Notice::new(level, Text::plain(text)).with_buttons(buttons.collect());
    notice.source = Some(Source {
        id: Some("terminal".into()),
        label: "Terminal".into(),
    });
    let more = [
        ("Dismiss", Reply::Dismiss),
        ("Disable Terminal Notifications", Reply::Never),
    ];
    let more = more.map(|(label, reply)| Button {
        label: phrase(label).into_owned(),
        act: Act::Program(reply),
    });
    notice.more = more.into();
    notice.silent = message.urgency == Some(0);
    notice.urgent = urgent;
    notice
}

impl Workbench {
    fn terminal_in_view(&self, id: Id) -> bool {
        let layout = &self.terminals.layout;
        match self.editor_index_for_terminal(id) {
            Some(ix) => self.groups.visible(ix),
            None => {
                self.tab_open(Bottom::Terminal) && layout.visible().iter().any(|slot| slot.id == id)
            }
        }
    }

    pub(super) fn terminal_note(
        &mut self,
        id: Id,
        note: &Note,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let message = match note {
            Note::Close(name) => {
                let mut own = self.terminals.notes.iter();
                let own =
                    own.find(|told| told.term == id && told.message.id.as_ref() == Some(name));
                if let Some(key) = own.map(|told| told.key) {
                    self.drop_note(key, cx);
                }
                return;
            }
            Note::Show(message) => &**message,
        };
        let here = w.is_window_active() || self.detached.active();
        let wanted = match message.when {
            When::Always => true,
            When::Unfocused => !here,
            When::Invisible => !here && !self.terminal_in_view(id),
        };
        let Some(text) = message.text().filter(|_| wanted) else {
            return;
        };
        let mut notice = notice(message, text);
        let notes = &mut self.terminals.notes;
        let same = |told: &Told| told.term == id && told.message.id == message.id;
        let old = notes.iter().position(same);
        let old = old
            .filter(|_| message.id.is_some())
            .map(|ix| notes.remove(ix));
        let key = old.map(|told| told.key).unwrap_or_else(|| {
            self.terminals.serial += 1;
            self.terminals.serial
        });
        let end = message.lasts.map(|lasts| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(lasts).await;
                let _ = this.update(cx, |app, cx| app.drop_note(key, cx));
            })
        });
        self.terminals.notes.push(Told {
            key,
            term: id,
            message: message.clone(),
            _end: end,
        });
        if let Some(name) = &message.id {
            let pane = self.terminals.panes.get(&id);
            pane.inspect(|pane| pane.terminal.read(cx).note_shows(name, true));
        }
        notice.owner = Owner::Program(key);
        // A new text for the same message does not come up again.
        let list = &mut self.notices.list;
        match list.owned(notice.owner).and_then(|at| list.get_mut(at)) {
            Some(shown) => {
                (notice.id, notice.silent) = (shown.id, shown.silent);
                notice.expanded |= shown.expanded;
                *shown = notice;
                cx.notify();
            }
            None => _ = self.post(notice, cx),
        }
    }

    fn drop_note(&mut self, key: u64, cx: &mut Context<Self>) {
        self.drop_owned(Owner::Program(key), cx);
        self.end_note(key, Over::Dropped, cx);
    }

    /// What someone chose for a message, from its buttons or its gear.
    pub(in crate::workbench) fn answer_note(
        &mut self,
        key: u64,
        reply: Reply,
        cx: &mut Context<Self>,
    ) {
        match reply {
            Reply::Button(number) => self.end_note(key, Over::Chosen(Some(number)), cx),
            Reply::Dismiss => self.drop_note(key, cx),
            Reply::Never => {
                if let Err(error) = self.write_preference(false, SETTING, json!(false), cx) {
                    self.message("warn", format!("Could not save the choice. {error:#}"), cx);
                }
                self.drop_note(key, cx);
            }
        }
    }

    /// The message is gone. The program hears what it asked for.
    pub(in crate::workbench) fn end_note(&mut self, key: u64, over: Over, cx: &mut Context<Self>) {
        let notes = &mut self.terminals.notes;
        let Some(ix) = notes.iter().position(|told| told.key == key) else {
            return;
        };
        let Told {
            term: id, message, ..
        } = notes.remove(ix);
        let Some(pane) = self.terminals.panes.get(&id) else {
            return;
        };
        if let Over::Chosen(button) = over {
            // Without a button it only counts for programs that listen.
            if message.focus && (button.is_some() || message.report) {
                cx.spawn(async move |this, cx| {
                    let _ = this.update_here(cx, |app, w, cx| app.bring_shell(id, w, cx));
                })
                .detach();
            }
        }
        pane.terminal.update(cx, |term, cx| {
            if let Over::Chosen(button) = over
                && message.report
            {
                term.answer_note(message.chosen(button), cx);
            }
            if message.reports_end {
                term.answer_note(message.ended(), cx);
            }
            if let Some(name) = &message.id {
                term.note_shows(name, false);
            }
        });
    }

    /// Give a terminal the keyboard, wherever it is.
    pub(super) fn bring_shell(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.terminals.layout.contains(id) {
            self.terminals.layout.selected = Some(id);
            self.show_bottom(Bottom::Terminal, w, cx);
        } else {
            self.reveal_terminal_editor(id, false, w, cx);
        }
    }
}
