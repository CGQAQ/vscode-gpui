//! Commands for one terminal that people need now and then: its size, a
//! signal, a copy with colors, and a recording.
use super::{commands::Kind, *};
use crate::terminal::{Recording, SIGNALS, fixed_count, sequence};
use gpui::App;

/// A recording ends when nothing happened for so long.
const PATIENCE: Duration = Duration::from_secs(5);

pub(super) struct Tape {
    record: Recording,
    _task: gpui::Task<()>,
}

impl Terminals {
    /// What the workbench does belongs to a recording too.
    pub(in crate::workbench) fn note_command(&self, id: &str) {
        if let Some(tape) = &self.tape {
            tape.record.lock().unwrap().command(id);
        }
    }

    pub(in crate::workbench) fn records(&self) -> bool {
        self.tape.is_some()
    }
}

impl Workbench {
    pub(super) fn terminal_tool(
        &mut self,
        name: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match name {
            "recordSession" => self.record_terminal(w, cx),
            "writeDataToTerminal" => {
                if self.current_terminal_id().is_none() {
                    self.new_panel_shell(w, cx);
                }
                if let Some(id) = self.current_terminal_id() {
                    self.bring_shell(id, w, cx);
                    self.ask_terminal(id, Kind::Data, vec![], "", w, cx);
                }
            }
            "detachSession" => self.detach_shell(w, cx),
            "attachToSession" => self.ask_session(w, cx),
            "switchTerminal" => self.switch_terminal(arg.as_str().unwrap_or_default(), w, cx),
            "setDimensions" | "sizeToContentWidth" | "sendSignal" | "copySelectionAsHtml" => {
                let Some(id) = self.current_terminal_id() else {
                    return true;
                };
                let term = self.terminals.panes[&id].terminal.clone();
                match name {
                    "setDimensions" => self.ask_size(id, Kind::Columns, w, cx),
                    "sizeToContentWidth" => {
                        term.update(cx, |term, cx| term.toggle_content_width(cx));
                    }
                    "sendSignal" => match arg["signal"].as_str() {
                        Some(signal) if !signal.is_empty() => self.send_signal(id, signal, cx),
                        _ => self.ask_signal(id, w, cx),
                    },
                    _ => {
                        let html = term.read(cx).selected_html(cx);
                        let text = term.read(cx).selected_text();
                        self.copy_html(html, text, cx);
                    }
                }
            }
            _ => return self.act_on_tabs(name, w, cx),
        }
        true
    }

    pub(super) fn copy_html(
        &mut self,
        html: Option<String>,
        text: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let (Some(html), Some(text)) = (html, text) else {
            return self.message("warn", "The terminal has no selection to copy", cx);
        };
        if let Err(error) = clipboard::put_html(&html, &text, cx) {
            self.message("error", format!("Could not copy. {error:#}"), cx);
        }
    }

    fn ask_size(&mut self, id: Id, kind: Kind, w: &mut Window, cx: &mut Context<Self>) {
        let (cols, rows) = self.terminals.panes[&id].terminal.read(cx).fixed_size();
        let now = if matches!(kind, Kind::Columns) {
            cols
        } else {
            rows
        };
        let now = now.map_or(String::new(), |now| now.to_string());
        self.ask_terminal(id, kind, vec![], &now, w, cx);
    }

    fn ask_signal(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.terminals.panes[&id].terminal.read(cx).on_windows() {
            return self.message("warn", "Windows has no signals.", cx);
        }
        let row = |title: &str, detail: &str, text: &str| commands::Row {
            title: title.to_owned(),
            detail: detail.to_owned(),
            group: None,
            text: text.to_owned(),
            other: None,
        };
        let rows = SIGNALS.map(|(name, about)| row(name, about, name));
        let other = row("Manually enter signal", "", "");
        let rows = rows.into_iter().chain([other]).collect();
        self.ask_terminal(id, Kind::Signal, rows, "", w, cx);
    }

    fn send_signal(&mut self, id: Id, signal: &str, cx: &mut Context<Self>) {
        let term = self.terminals.panes[&id].terminal.clone();
        if let Err(error) = term.update(cx, |term, _| term.send_signal(signal)) {
            self.message("error", format!("{error:#}"), cx);
        }
    }

    /// What someone answered to one of the questions here.
    pub(super) fn answer_tool(
        &mut self,
        id: Id,
        kind: Kind,
        row: Option<String>,
        typed: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // It can have ended since the question.
        let Some(pane) = self.terminals.panes.get(&id) else {
            return;
        };
        let term = pane.terminal.clone();
        match kind {
            Kind::Columns | Kind::Rows => match fixed_count(typed) {
                Err(why) => {
                    self.message("error", why, cx);
                    self.ask_size(id, kind, w, cx);
                }
                Ok(size) if matches!(kind, Kind::Columns) => {
                    term.update(cx, |term, cx| term.fix_columns(size, cx));
                    self.ask_size(id, Kind::Rows, w, cx);
                }
                Ok(size) => term.update(cx, |term, cx| term.fix_rows(size, cx)),
            },
            Kind::Signal => match row.as_deref() {
                Some("") => self.ask_terminal(id, Kind::SignalName, vec![], "", w, cx),
                Some(signal) => self.send_signal(id, signal, cx),
                None => {}
            },
            Kind::Data if !typed.is_empty() => {
                term.update(cx, |term, cx| term.show_data(&sequence(typed), cx));
            }
            Kind::SignalName if !typed.trim().is_empty() => self.send_signal(id, typed.trim(), cx),
            _ => {}
        }
    }

    /// Take what the list of a panel without tabs gives: `2: zsh`, or the
    /// name of a profile as in `New zsh`.
    fn switch_terminal(&mut self, item: &str, w: &mut Window, cx: &mut Context<Self>) {
        let number = item
            .split_once(": ")
            .and_then(|(n, _)| n.parse::<usize>().ok());
        if let Some(number) = number {
            let groups = &self.terminals.layout.groups;
            let group = number.checked_sub(1).and_then(|ix| groups.get(ix));
            if let Some(slot) = group.and_then(|group| group.first()) {
                self.terminals.layout.selected = Some(slot.id);
                self.show_bottom(Bottom::Terminal, w, cx);
            }
        } else if let Some(name) = item.strip_prefix("New ") {
            self.create_shell_named(name, w, cx);
        }
    }

    /// Record a new terminal until nothing happens any more.
    fn record_terminal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let before = self.current_terminal_id();
        self.new_panel_shell(w, cx);
        let id = self.current_terminal_id().filter(|id| before != Some(*id));
        let Some(pane) = id.and_then(|id| self.terminals.panes.get(&id)) else {
            return;
        };
        let record = pane.terminal.update(cx, |term, _| term.record());
        let (term, events) = (pane.terminal.downgrade(), record.clone());
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                if events.lock().unwrap().idle() >= PATIENCE {
                    break;
                }
            }
            let _ = this.update(cx, |app, cx| {
                let _ = term.update(cx, |term, _| term.end_record());
                let text = events.lock().unwrap().text();
                clipboard::put(gpui::ClipboardItem::new_string(text), cx);
                app.terminals.tape = None;
                cx.notify();
            });
        });
        self.terminals.tape = Some(Tape {
            record,
            _task: task,
        });
        cx.notify();
    }

    pub(super) fn terminal_tool_hidden(&self, name: &str, cx: &App) -> bool {
        match name {
            "sendSignal" => match self.current_terminal() {
                Some(term) => term.read(cx).on_windows(),
                None => crate::remote::on_windows(&self.workspace.root),
            },
            "copySelectionAsHtml" => {
                let id = self.current_terminal_id();
                let pane = id.and_then(|id| self.terminals.panes.get(&id));
                !pane.is_some_and(|pane| pane.terminal.read(cx).has_selection())
            }
            "joinActiveTab" => !self.chose_terminals(),
            "switchTerminal" => true,
            name => name.ends_with("ActiveTab"),
        }
    }
}
