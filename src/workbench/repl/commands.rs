//! What can be done with the lines of the console: choose and copy them, leave
//! some out, and look for text.
use super::*;
use filter::places;
use gpui::Modifiers;

const ACCEPT: &str = "repl.action.acceptInput";
pub(in crate::workbench) const FILTER: &str = "repl.action.filter";
pub(in crate::workbench) const FIND: &str = "repl.action.find";
const COLLAPSE: &str = "debug.collapseRepl";
const COPY: &str = "debug.replCopy";
const PASTE: &str = "debug.replPaste";
const TOGGLE: &str = "debug.toggleReplIgnoreFocus";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(
        id,
        ACCEPT | FILTER | FIND | COLLAPSE | COPY | PASTE | TOGGLE
    )
}

/// The part of the console with the keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Part {
    Input,
    Lines,
    Filter,
    Find,
}

impl Repl {
    pub(in crate::workbench) fn part(&self, window: &Window, cx: &App) -> Option<Part> {
        let has = |focus: gpui::FocusHandle| focus.is_focused(window);
        [
            (
                self.enabled() && has(self.input.focus_handle(cx)),
                Part::Input,
            ),
            (has(self.lines_focus.clone()), Part::Lines),
            (has(self.filter_field.focus_handle(cx)), Part::Filter),
            (has(self.find_field.focus_handle(cx)), Part::Find),
        ]
        .into_iter()
        .find_map(|(yes, part)| yes.then_some(part))
    }

    pub(in crate::workbench) fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.part(window, cx).is_some()
    }

    /// The rows of the console as they are now.
    pub(in crate::workbench) fn rows(&self) -> Option<std::cell::RefMut<'_, Rows>> {
        let console = self.consoles.current()?;
        let mut rows = console.rows.borrow_mut();
        rows.sync(&console.log, &self.filter, self.edits);
        Some(rows)
    }

    /// The line in a row, and whether it is chosen. The list asks for this
    /// while it is drawn, so its rows must stay as they are.
    pub(in crate::workbench) fn row(&self, index: usize) -> Option<(Key, &Line, bool)> {
        let rows = self.consoles.current()?.rows.borrow();
        let key = rows.key(index)?;
        Some((key, self.line(key.0)?, rows.is_chosen(key)))
    }

    pub(in crate::workbench) fn line(&self, id: u64) -> Option<&Line> {
        self.consoles.current()?.log.get(id)
    }

    /// The text of the lines that have not been left out.
    pub(in crate::workbench) fn visible_text(&self, chosen: bool) -> String {
        let Some(rows) = self.rows() else {
            return String::new();
        };
        let mut lines = vec![];
        for (id, inside) in rows.keys().filter(|key| !chosen || rows.is_chosen(*key)) {
            let Some(line) = self.line(id) else {
                continue;
            };
            if inside == 0 {
                lines.extend((0..line.count).map(|_| line.text.trim_end().to_owned()));
            } else if let Some(value) = line.inside(inside) {
                lines.push(value.item.said());
            }
        }
        lines.join("\n")
    }

    /// How many lines the filter lets through, and how many there are. A group
    /// is one of them.
    pub(in crate::workbench) fn filter_counts(&self) -> Option<(usize, usize)> {
        let log = &self.consoles.current()?.log;
        let lines = || log.lines().iter().filter(|line| line.depth == 0);
        let shown = lines().filter(|line| line.shows_with(&self.filter));
        let counts = (shown.count(), lines().count());
        (counts.0 != counts.1).then_some(counts)
    }

    pub(in crate::workbench) fn found_in(&self, line: &str) -> Vec<Range<usize>> {
        let word = self.find_word.as_ref().filter(|_| self.is_finding);
        word.map(|word| places(line, word)).unwrap_or_default()
    }

    /// The place of the chosen line among the lines with the text, and their number.
    pub(in crate::workbench) fn found(&self) -> Option<(Option<usize>, usize)> {
        self.find_word.as_ref()?;
        let lines = self.lines_with_text();
        let current = self.rows()?.current();
        let at = lines.iter().position(|key| Some(*key) == current);
        Some((at, lines.len()))
    }

    fn lines_with_text(&self) -> Vec<Key> {
        let (Some(word), Some(rows)) = (&self.find_word, self.rows()) else {
            return vec![];
        };
        let has = |key: &Key| {
            let line = self.line(key.0).filter(|_| key.1 == 0);
            line.is_some_and(|line| word.is_match(&line.text))
        };
        rows.keys().filter(has).collect()
    }

    /// Choose the next line with the text, and start again after the last one.
    fn find_next(&self, backwards: bool) {
        let lines = self.lines_with_text();
        let Some(mut rows) = self.rows() else {
            return;
        };
        let next = match rows.current() {
            Some(key) if backwards => lines.iter().rfind(|other| **other < key),
            Some(key) => lines.iter().find(|other| **other > key),
            None => None,
        };
        let first = if backwards {
            lines.last()
        } else {
            lines.first()
        };
        if let Some(key) = next.or(first) {
            rows.choose(*key, false);
            rows.reveal(*key);
        }
    }

    /// Take what is in the two fields. The line that is found stays chosen
    /// while more letters follow.
    pub(super) fn read_fields(&mut self, cx: &App) {
        let text = self.filter_field.read(cx).value();
        if self.filter.text != text.as_ref() {
            self.filter = Filter::new(&text);
            self.edits += 1;
        }
        let word = filter::word(&self.find_field.read(cx).value());
        if self.find_word.as_ref().map(Regex::as_str) == word.as_ref().map(Regex::as_str) {
            return;
        }
        self.find_word = word;
        let current = self.rows().and_then(|rows| rows.current());
        let line = current.and_then(|key| self.line(key.0));
        let word = self.find_word.as_ref();
        if !line.is_some_and(|line| word.is_none_or(|word| word.is_match(&line.text))) {
            self.find_next(false);
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn console_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            TOGGLE if self.tab_open(Bottom::Debug) => {
                self.lower_tab(Bottom::Debug);
                self.focus_editor(window, cx);
                cx.notify();
            }
            TOGGLE => self.show_bottom(Bottom::Debug, window, cx),
            ACCEPT => self.accept_console_input(window, cx),
            COPY => self.copy_console_lines(cx),
            PASTE => self.paste_in_console(window, cx),
            COLLAPSE => {
                if let Some(console) = self.repl.consoles.current_mut() {
                    console.log.close_all();
                }
            }
            _ => {
                if !self.tab_open(Bottom::Debug) {
                    self.show_bottom(Bottom::Debug, window, cx);
                }
                if self.repl.consoles.current().is_none() {
                    return self.message("info", "The Debug Console has no text yet.", cx);
                }
                self.dismiss_console_items(cx);
                self.repl.is_finding |= id == FIND;
                let field = if id == FIND {
                    &self.repl.find_field
                } else {
                    &self.repl.filter_field
                };
                field.update(cx, |field, cx| {
                    field.focus(window, cx);
                    let end = field.value().len();
                    field.set_selected_range(0..end, cx);
                });
            }
        }
        cx.notify();
    }

    /// Whether a command has something to work on.
    pub(in crate::workbench) fn console_offers(&self, id: &str) -> bool {
        match id {
            ACCEPT | PASTE => self.repl.enabled(),
            COPY => self
                .repl
                .rows()
                .is_some_and(|rows| rows.current().is_some()),
            FILTER | FIND | COLLAPSE => self.repl.consoles.current().is_some(),
            _ => true,
        }
    }

    fn copy_console_lines(&mut self, cx: &mut Context<Self>) {
        let chosen: Vec<_> = match self.repl.rows() {
            Some(rows) => rows.chosen().collect(),
            None => return,
        };
        let expression = match chosen[..] {
            [] => return,
            [(id, inside)] => self.repl.line(id).and_then(|line| match inside {
                0 => line.expression.clone(),
                row => line.inside(row)?.item.evaluate_name.clone(),
            }),
            _ => None,
        };
        let text = self.repl.visible_text(true);
        match expression {
            // The debugger can have more of the value than it shows.
            Some(expression) if self.repl.enabled() => self.send(
                json!({"type":"debug","action":"copyValue","context":self.repl.context,
                "sessionId":self.debug.session_id,"view":"console","expression":expression,
                "value":text}),
            ),
            _ => self.copy_text(text, cx),
        }
    }

    fn paste_in_console(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.clipboard_text(cx).filter(|_| self.repl.enabled()) else {
            return;
        };
        self.dismiss_console_items(cx);
        self.repl.accepted = Some(self.repl.input.update(cx, |input, cx| {
            let end = input.value().len();
            input.set_selected_range(end..end, cx);
            input.replace(text, window, cx);
            input.value()
        }));
        window.focus(&self.repl.input.focus_handle(cx), cx);
    }

    /// The input, or the lines if the program has ended.
    fn leave_console_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = if self.repl.enabled() {
            self.repl.input.focus_handle(cx)
        } else {
            self.repl.lines_focus.clone()
        };
        window.focus(&focus, cx);
    }

    pub(in crate::workbench) fn close_console_find(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repl.is_finding = false;
        self.leave_console_field(window, cx);
        cx.notify();
    }

    pub(in crate::workbench) fn step_console_find(
        &mut self,
        backwards: bool,
        cx: &mut Context<Self>,
    ) {
        self.repl.find_next(backwards);
        cx.notify();
    }

    pub(in crate::workbench) fn choose_console_line(
        &mut self,
        row: Key,
        extends: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(mut rows) = self.repl.rows() {
            rows.choose(row, extends);
        }
        window.focus(&self.repl.lines_focus, cx);
        cx.notify();
    }

    /// Show the line of the program that wrote something.
    pub(in crate::workbench) fn open_console_place(
        &mut self,
        place: &host::debug::Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(uri) = &place.uri {
            self.send(json!({"type":"debug","action":"openSource","uri":uri,
                "line":place.line,"column":place.column}));
        } else if let Some(path) = &place.path {
            let place = Pos {
                line: place.line.saturating_sub(1),
                character: place.column.saturating_sub(1),
            };
            self.open_file(path, Some(place), window, cx);
        }
    }

    /// Open or close a group or a value.
    pub(in crate::workbench) fn toggle_console_row(&mut self, row: Key, cx: &mut Context<Self>) {
        let Some(console) = self.repl.consoles.current_mut() else {
            return;
        };
        if let Some((session, reference)) = console.log.toggle(row) {
            let console = console.id.clone();
            self.send(
                json!({"type":"debug","action":"consoleValues","session":session,
                "console":console,"line":row.0,"id":reference}),
            );
        }
        cx.notify();
    }

    /// The keys that open and close rows, as in other trees.
    fn fold_console_row(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        let current = self.repl.rows().and_then(|rows| rows.current());
        let Some((row, line)) = current.and_then(|row| Some((row, self.repl.line(row.0)?))) else {
            return false;
        };
        let value = line.inside(row.1);
        let open = match &value {
            Some(value) => value.item.expands().then_some(value.is_open),
            None => line.is_open(),
        };
        let around = value.and_then(|_| Some((row.0, line.tree.as_ref()?.parent(row.1))));
        match (name, open, around) {
            ("enter" | "space", Some(_), _)
            | ("right", Some(false), _)
            | ("left", Some(true), _) => {
                self.toggle_console_row(row, cx);
            }
            ("left", _, Some(around)) => {
                if let Some(mut rows) = self.repl.rows() {
                    rows.choose(around, false);
                    rows.reveal(around);
                }
            }
            _ => return false,
        }
        true
    }

    pub(in crate::workbench) fn console_part_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.tab_open(Bottom::Debug) || self.picker.is_some() {
            return false;
        }
        let Some(part) = self.repl.part(window, cx) else {
            return false;
        };
        let composes = match part {
            Part::Input => self.repl.input.read(cx).is_composing(),
            Part::Lines => false,
            Part::Filter => self.repl.filter_field.read(cx).is_composing(),
            Part::Find => self.repl.find_field.read(cx).is_composing(),
        };
        if composes {
            return false;
        }
        let primary = Modifiers::secondary_key(cx);
        let name = key.key.as_str();
        if name == "f" && key.modifiers == primary {
            self.console_command(FILTER, window, cx);
            return true;
        }
        let is_alone = key.modifiers == Modifiers::default();
        if name == "f" && key.modifiers == primary | Modifiers::alt() || name == "f3" && is_alone {
            self.console_command(FIND, window, cx);
            return true;
        }
        let shift = key.modifiers == Modifiers::shift();
        let plain = key.modifiers == Modifiers::default();
        match (part, name) {
            (Part::Input, _) => return false,
            (Part::Find, "enter") if plain || shift => self.step_console_find(shift, cx),
            (Part::Find, "escape") if plain => self.close_console_find(window, cx),
            (Part::Filter, "escape") if plain && !self.repl.filter.text.is_empty() => {
                let field = &self.repl.filter_field;
                field.update(cx, |field, cx| field.set_value("", window, cx));
                self.repl.read_fields(cx);
            }
            (Part::Filter | Part::Lines, "escape") if plain => {
                self.leave_console_field(window, cx);
                if let Some(mut rows) = self.repl.rows() {
                    rows.choose_none();
                }
            }
            (Part::Filter | Part::Find, "down") if plain => {
                window.focus(&self.repl.lines_focus, cx);
                if let Some(mut rows) = self.repl.rows()
                    && rows.current().is_none()
                {
                    rows.walk("down", false);
                }
            }
            (Part::Lines, "c") if key.modifiers == primary => self.copy_console_lines(cx),
            (Part::Lines, "a") if key.modifiers == primary => {
                if let Some(mut rows) = self.repl.rows() {
                    rows.choose_all();
                }
            }
            (Part::Lines, _) if plain || shift => {
                if !plain || !self.fold_console_row(name, cx) {
                    let rows = self.repl.rows();
                    if !rows.is_some_and(|mut rows| rows.walk(name, shift)) {
                        return false;
                    }
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}
