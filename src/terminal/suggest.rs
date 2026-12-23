//! A completion request is a snapshot of the echoed command between shell
//! integration markers. Never reconstruct input from keystrokes or send the
//! contents of the terminal viewport to completion providers.
use super::*;
use crate::host::terminals::{Completion, CompletionOptions};
use crate::theme::Marks as _;
use gpui::Div;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Prompt {
    start: Option<Position>,
    anchor: String,
    right: Option<u16>,
    generation: u64,
}

#[derive(Debug, PartialEq)]
struct Line {
    generation: u64,
    text: String,
    cursor: usize, // UTF-8 byte offset within text
}

impl Prompt {
    fn anchor(screen: &Screen, row: u16, col: u16) -> String {
        // A zero-column prompt has no prefix. Use the preceding row to
        // distinguish a hard newline that scrolled at the bottom of the PTY.
        let top = if col == 0 { row.saturating_sub(1) } else { row };
        screen.contents_between(top, 0, row, col)
    }

    pub(super) fn osc(&mut self, screen: &Screen, params: &[&[u8]]) {
        match params {
            [b"633" | b"133", b"B", ..] => {
                let (row, col) = screen.cursor_position();
                self.start = Some((row, col));
                self.anchor = Self::anchor(screen, row, col);
                self.generation = self.generation.wrapping_add(1);
                self.right = None;
            }
            [b"633", b"H", ..] => self.right = Some(screen.cursor_position().1),
            [b"633" | b"133", b"A" | b"C" | b"D" | b"E" | b"F", ..] => self.start = None,
            _ => {}
        }
    }

    fn line(&self, screen: &Screen) -> Option<Line> {
        let (start_row, start_col) = self.start?;
        if screen.alternate_screen() || screen.scrollback() != 0 || screen.hide_cursor() {
            return None;
        }
        let (row, col) = screen.cursor_position();
        let (height, width) = screen.size();
        // The prompt may scroll up while typing a wrapped command. Follow only
        // soft wraps, stopping at any hard newline.
        let mut first = start_row.min(row);
        if (first..row).any(|r| !screen.row_wrapped(r)) {
            return None;
        }
        while Self::anchor(screen, first, start_col) != self.anchor {
            if first == 0 || !screen.row_wrapped(first - 1) {
                return None;
            }
            first -= 1;
        }
        if first == row && col < start_col {
            return None;
        }
        let mut last = row;
        while last + 1 < height && screen.row_wrapped(last) {
            last += 1;
        }
        let mut cursor = None;
        let mut text = String::new();
        for r in first..=last {
            let from = if r == first { start_col } else { 0 };
            let to = if r == first && first == last {
                self.right.filter(|&end| end > col).unwrap_or(width)
            } else {
                width
            };
            for c in from..to {
                if (r, c) == (row, col) {
                    cursor = Some(text.len());
                }
                let cell = screen.cell(r, c)?;
                if cell.is_wide_continuation() {
                    continue;
                }
                let value = cell.contents();
                text.push_str(if value.is_empty() { " " } else { value });
                if text.len() > 16384 {
                    return None;
                }
            }
            if row == r && col == to {
                cursor = Some(text.len());
            }
        }
        let cursor = cursor?;
        text.truncate(cursor.max(text.trim_end_matches(' ').len()));
        if text.encode_utf16().count() > 4096 {
            return None;
        }
        Some(Line {
            generation: self.generation,
            text,
            cursor,
        })
    }
}

impl Line {
    fn prefix(&self) -> &str {
        &self.text[..self.cursor]
    }

    fn replace(&self, item: &Completion, application_cursor: bool) -> Option<String> {
        if item.label.is_empty()
            || item
                .label
                .chars()
                .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
        {
            return None;
        }
        // VS Code measures replacement ranges in UTF-16. A shell cursor
        // movement/backspace consumes a character, including wide characters.
        let offset = |target| {
            let mut units = 0;
            for (index, ch) in self.text.char_indices() {
                if units == target {
                    return Some(index);
                }
                units += ch.len_utf16();
            }
            (units == target).then_some(self.text.len())
        };
        let (start, end) = (offset(item.start)?, offset(item.end)?);
        if start > self.cursor || end < self.cursor {
            return None;
        }
        let right = if application_cursor {
            "\x1bOC"
        } else {
            "\x1b[C"
        };
        let mut value = right.repeat(self.text[self.cursor..end].chars().count());
        value.push_str(&"\x7f".repeat(self.text[start..end].chars().count()));
        value.push_str(&item.label);
        Some(value)
    }
}

#[derive(Default)]
pub(super) struct Suggest {
    options: Option<CompletionOptions>,
    session: u64,
    line: Option<Line>,
    items: Vec<Completion>,
    index: usize,
    debounce: Option<gpui::Task<()>>,
}

impl Suggest {
    pub fn is_visible(&self) -> bool {
        !self.items.is_empty()
    }
}

impl Terminal {
    pub fn set_completion_providers(
        &mut self,
        options: Option<CompletionOptions>,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_suggestions(cx);
        self.suggest.options = options;
    }

    pub(super) fn dismiss_suggestions(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.suggest;
        state.debounce = None;
        if state.line.take().is_some() {
            if state.items.is_empty() {
                cx.emit(TerminalEvent::CancelCompletion {
                    session: state.session,
                });
            }
            state.items.clear();
            state.index = 0;
            cx.notify();
        }
    }

    fn prompt_line(&self) -> Option<Line> {
        let parser = self.session.parser.lock().unwrap();
        parser.callbacks().prompt.line(parser.screen())
    }

    /// What is typed at the prompt, if the shell tells where it begins.
    pub(super) fn typed_text(&self) -> Option<String> {
        self.prompt_line().map(|line| line.text)
    }

    pub(super) fn validate_suggestions(&mut self, cx: &mut Context<Self>) {
        if self.suggest.line.is_some() && self.suggest.line != self.prompt_line() {
            self.dismiss_suggestions(cx);
        }
    }

    pub fn trigger_suggest(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if self.suggest.options.is_none() || !self.focus.is_focused(window) {
            return false;
        }
        let Some(line) = self.prompt_line() else {
            return false;
        };
        self.request_suggestions(line, false, cx);
        true
    }

    fn request_suggestions(&mut self, line: Line, trigger: bool, cx: &mut Context<Self>) {
        self.dismiss_suggestions(cx);
        self.suggest.session = self.suggest.session.wrapping_add(1);
        cx.emit(TerminalEvent::Complete {
            session: self.suggest.session,
            command_line: line.text.clone(),
            cursor_index: line.prefix().encode_utf16().count(),
            trigger,
        });
        self.suggest.line = Some(line);
    }

    // Wait for the PTY echo. Ignore input that never appeared on screen
    // (e.g. a hidden prompt or input consumed by a shell binding).
    pub(super) fn typed_input(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let refresh = self.suggest.line.is_some();
        let auto = self
            .suggest
            .options
            .as_ref()
            .is_some_and(|o| o.commands || o.arguments || !o.triggers.is_empty());
        let before = if (refresh || auto)
            && (!text.chars().any(char::is_control) || refresh && text == "\x7f")
        {
            self.prompt_line()
        } else {
            None
        };
        self.send(text, cx);
        if let Some(line) = before {
            self.after_typing(line, refresh, window, cx);
        }
    }

    fn after_typing(
        &mut self,
        before: Line,
        refresh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.suggest.debounce = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(75))
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.suggest.debounce = None;
                if !this.focus.is_focused(window) {
                    return;
                }
                let Some(options) = &this.suggest.options else {
                    return;
                };
                let Some(line) = this.prompt_line() else {
                    return;
                };
                if line == before || line.generation != before.generation {
                    return;
                }
                let prefix = line.prefix();
                let trigger = options
                    .triggers
                    .iter()
                    .any(|s| prefix.ends_with(s.as_str()));
                let quick = if prefix.trim_start().contains(char::is_whitespace) {
                    options.arguments
                } else {
                    options.commands
                };
                if refresh || trigger || quick {
                    this.request_suggestions(line, trigger && !refresh, cx);
                }
            });
        }));
    }

    pub fn receive_completions(
        &mut self,
        session: u64,
        items: Vec<Completion>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if session != self.suggest.session || self.suggest.line.is_none() {
            return;
        }
        if items.is_empty()
            || !self.focus.is_focused(window)
            || self.suggest.line != self.prompt_line()
        {
            self.suggest.line = None;
        } else {
            self.suggest.items = items;
        }
        cx.notify();
    }

    fn accept_suggestion(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let text = self.suggest.items.get(index).and_then(|item| {
            let parser = self.session.parser.lock().unwrap();
            let line = parser.callbacks().prompt.line(parser.screen())?;
            if self.suggest.line.as_ref() != Some(&line) {
                return None;
            }
            line.replace(item, parser.screen().application_cursor())
        });
        self.dismiss_suggestions(cx);
        if let Some(text) = text {
            self.send(text, cx);
        }
    }

    /// Whether suggestions want the key before the shell gets it.
    pub fn suggests_with(&self, key: &Keystroke) -> bool {
        let asks = key.key == "space" && key.modifiers == gpui::Modifiers::control();
        self.suggest.options.is_some() && (self.suggest.line.is_some() || asks)
    }

    pub fn suggestion_key(
        &mut self,
        key: &Keystroke,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.focus.is_focused(window) || self.suggest.options.is_none() {
            return false;
        }
        let m = key.modifiers;
        if key.key == "space" && m.control && !m.shift && !m.alt && !m.platform {
            return self.trigger_suggest(window, cx);
        }
        if m.modified() {
            return false;
        }
        let count = self.suggest.items.len();
        if key.key == "escape" && (self.suggest.line.is_some() || self.suggest.debounce.is_some()) {
            self.dismiss_suggestions(cx);
            return true;
        }
        if count == 0 {
            return false;
        }
        let index = self.suggest.index;
        match key.key.as_str() {
            "up" => self.suggest.index = (index + count - 1) % count,
            "down" => self.suggest.index = (index + 1) % count,
            "pageup" => self.suggest.index = index.saturating_sub(6),
            "pagedown" => self.suggest.index = (index + 6).min(count - 1),
            "tab" | "enter" => self.accept_suggestion(index, window, cx),
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn suggestion_widget(&self, screen: &Screen, cx: &mut Context<Self>) -> Option<Div> {
        let state = &self.suggest;
        let current = state.items.get(state.index)?;
        let palette = crate::theme::palette(cx);
        let (row, col) = screen.cursor_position();
        let (height, width) = screen.size();
        let cell = self.look.cell;
        let line = f32::from(cell.height);
        let available = cell.width * f32::from(width);
        let w = available.min(px(440.));
        let left = (cell.width * f32::from(col)).min(available - w);
        let above = row > height / 2;
        let room = if above {
            row
        } else {
            height.saturating_sub(row + 1)
        };
        let docs = !current.documentation.is_empty() && room > 3;
        let capacity = ((f32::from(room) * line / 22.) as usize).saturating_sub(usize::from(docs));
        let count = state.items.len().min(capacity.clamp(1, 6));
        let start = (state.index / count) * count;
        let visible = count.min(state.items.len() - start);
        let y = if above {
            (f32::from(row) * line - (visible + usize::from(docs)) as f32 * 22. - 2.).max(0.)
        } else {
            f32::from(row + 1) * line
        };
        let mut panel = div()
            .absolute()
            .occlude()
            .top(px(5. + y))
            .left(px(16.) + left)
            .w(w)
            .border_1()
            .border_color(rgb(palette.border))
            .shadow_md()
            .rounded(px(3.))
            .bg(rgb(palette.picker))
            .text_color(rgb(palette.text))
            .text_size(px(12.))
            .line_height(px(22.));
        for (index, item) in state.items.iter().enumerate().skip(start).take(visible) {
            let kind = match item.kind {
                Some(0 | 8) => "File",
                Some(1 | 9) => "Folder",
                Some(2) => "Method",
                Some(3) => "Alias",
                Some(4) => "Argument",
                Some(5 | 6) => "Option",
                Some(7) => "Flag",
                Some(10) => "Commit",
                Some(11) => "Branch",
                Some(12) => "Tag",
                Some(13) => "Stash",
                Some(14) => "Remote",
                Some(15 | 16) => "PR",
                _ => "",
            };
            let detail = if item.detail.is_empty() {
                kind.to_owned()
            } else {
                item.detail.clone()
            };
            let session = state.session;
            panel = panel.child(
                div()
                    .h(px(22.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .cursor_pointer()
                    .when(index == state.index, |el| {
                        el.bg(rgb(palette.active))
                            .outlined(palette)
                            .text_color(rgb(palette.active_text))
                    })
                    .when(index != state.index, |el| el.hover(|s| s.hovered(palette)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font(self.look.font.clone())
                            .child(item.label.clone()),
                    )
                    .child(div().truncate().child(detail))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            if this.suggest.session == session {
                                this.accept_suggestion(index, window, cx);
                            }
                        }),
                    ),
            );
        }
        Some(panel.when(docs, |el| {
            el.child(
                div()
                    .h(px(22.))
                    .px(px(6.))
                    .truncate()
                    .text_color(rgb(palette.dim))
                    .child(current.documentation.clone()),
            )
        }))
    }

    #[cfg(feature = "smoke")]
    pub fn selected_suggestion(&self) -> Option<&str> {
        self.suggest
            .items
            .get(self.suggest.index)
            .map(|item| item.label.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser(width: u16) -> Buffer {
        let (input, _) = mpsc::channel();
        Buffer::new(5, width, 50, input)
    }

    fn line(parser: &Buffer) -> Option<Line> {
        parser.callbacks().prompt.line(parser.screen())
    }

    #[test]
    fn captures_only_echoed_input_at_a_marked_prompt() {
        let mut p = parser(12);
        p.process(b"secret\r\n");
        assert!(line(&p).is_none());
        p.process(b"\x1b]633;A\x07$ \x1b]633;");
        assert!(line(&p).is_none());
        p.process(b"B\x07git ");
        assert_eq!(line(&p).unwrap().text, "git ");
        p.process("🐈 --version\x1b[2D".as_bytes());
        let command = line(&p).unwrap();
        assert_eq!(command.text, "git 🐈 --version");
        assert_eq!(command.prefix(), "git 🐈 --versi");
        assert_eq!(command.prefix().encode_utf16().count(), 14);
        p.process(b"\x1b]633;C\x07password:");
        assert!(line(&p).is_none());
        p.process(b"\r\n\x1b]633;B\x07cmd\r\nunmarked");
        assert!(line(&p).is_none());
    }

    #[test]
    fn excludes_right_prompts_and_invalidates_identical_commands_across_prompts() {
        let mut p = parser(24);
        p.process(b"$ \x1b]633;B\x07git\x1b[14G\x1b]633;H\x07clock\x1b]633;I\x07\x1b[6G");
        let first = line(&p).unwrap();
        assert_eq!(first.text, "git");
        p.process(b"\r\n$ \x1b]633;B\x07git");
        assert_ne!(first, line(&p).unwrap());
        p.process(b"\x1b[?1049h");
        assert!(line(&p).is_none());
    }

    #[test]
    fn replaces_utf16_ranges_without_executing_or_accepting_control_sequences() {
        let command = Line {
            text: "x 🐈bc".into(),
            cursor: "x 🐈b".len(),
            generation: 1,
        };
        let mut item = Completion {
            label: "test".into(),
            start: 2,
            end: 6,
            kind: None,
            detail: String::new(),
            documentation: String::new(),
        };
        assert_eq!(
            command.replace(&item, false).unwrap(),
            "\x1b[C\x7f\x7f\x7ftest"
        );
        item.start = 3;
        assert!(command.replace(&item, false).is_none());
        item.start = 2;
        item.end = 4;
        assert!(command.replace(&item, false).is_none());
        item.end = 6;
        for label in ["ls\r", "\x1b[2J", "\n", "\u{85}", ""] {
            item.label = label.to_owned();
            assert!(command.replace(&item, false).is_none());
        }
    }
}
