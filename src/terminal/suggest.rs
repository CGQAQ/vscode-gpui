//! Suggestions while someone types a command. The screen between the marks of
//! the shell says what is typed. It is never made up from keystrokes, and
//! providers never get anything else of the terminal.
//!
//! When to ask, what to keep and what a suggestion types follow
//! `terminalSuggestAddon.ts` of Code - OSS.
use super::*;
use crate::{
    host::terminals::{Completion, CompletionOptions},
    workbench::completions::layout::Drag,
};
use gpui::{ScrollHandle, Task, UniformListScrollHandle};
use gpui_kit::component::text::TextViewState;
use items::{FILE, FOLDER, FOLDER_LINK, INLINE, INLINE_TOP, Item, Row};
use std::{cell::Cell, time::Duration};

mod items;
mod prompt;
mod rules;
mod widget;
use prompt::Seen;
pub(super) use prompt::{Line, Prompt};
use rules::{Inline, Run, Selection};
pub use rules::{Kept, Rules};
pub use widget::Dress;

const RIGHT: [&str; 2] = ["\x1b[C", "\x1bOC"];

/// An answer that is still to come.
struct Asked {
    line: Line,
    explicit: bool,
    _slow: Option<Task<()>>,
}

struct List {
    items: Vec<Item>,
    rows: Vec<Row>,
    selected: Option<usize>,
    /// How much was typed when it opened, in bytes.
    typed: usize,
    /// What folders have in their names, if there are any.
    separator: Option<char>,
    /// Someone chose a row since the last letter.
    chosen: bool,
    scroll: UniformListScrollHandle,
}

#[derive(Default)]
struct View {
    drag: Option<Drag>,
    /// The size of the panel with details.
    size: Option<(f32, f32)>,
    /// The arrow keys scroll the panel.
    focused: bool,
    scroll: ScrollHandle,
    /// The formatted text of the selected suggestion.
    docs: Option<(String, Entity<TextViewState>)>,
    page: Cell<usize>,
    frames: Cell<Option<[Option<Bounds<Pixels>>; 2]>>,
}

#[derive(Default)]
pub(super) struct Suggest {
    rules: Rules,
    kept: Kept,
    /// Nothing if no extension has suggestions.
    options: Option<CompletionOptions>,
    /// The shell told that it has marks.
    ready: bool,
    session: u64,
    asked: Option<Asked>,
    /// The command line as it was last.
    seen: Option<Line>,
    list: Option<List>,
    message: Option<&'static str>,
    /// Someone asked for the list. It did not open by itself.
    explicit: bool,
    /// Someone went to another row than the first one.
    navigated: bool,
    /// What someone typed last. Nothing after a suggestion or a paste.
    key: Option<String>,
    /// Ask again as soon as the blank after a suggestion is there.
    again: bool,
    view: View,
    /// The details say why a suggestion is there.
    explain: bool,
    dress: Option<Dress>,
}

/// What a change of the command line means for the list.
#[derive(Debug, Default, PartialEq)]
struct Step {
    ask: bool,
    hide: bool,
}

fn slash(ch: char) -> bool {
    matches!(ch, '/' | '\\')
}

/// Keys that move the cursor and don't type anything.
fn arrow(key: &str, names: &str) -> bool {
    let rest = key.strip_prefix('\x1b').unwrap_or_default();
    let rest = rest.strip_prefix(['[', 'O']).unwrap_or(rest);
    rest.len() == 1 && names.contains(rest)
}

impl Suggest {
    fn available(&self) -> bool {
        self.rules.enabled && self.options.is_some()
    }

    fn row(&self) -> Option<&Item> {
        let list = self.list.as_ref()?;
        let row = list.rows.get(list.selected?)?;
        list.items.get(row.item)
    }

    /// Where the selected suggestion comes from and why it has its place.
    fn explained(&self) -> Option<(String, String)> {
        let list = self.list.as_ref()?;
        let row = list.rows.get(list.selected?)?;
        let item = list.items.get(row.item)?;
        let line = self.seen.as_ref()?;
        let before = &line.text[..line.cursor];
        let units = |at: usize| {
            line.text
                .get(..at)
                .map_or(0, |text| text.encode_utf16().count())
        };
        let word = before.get(item.start..).filter(|word| !word.is_empty());
        let provider = match item.inline() {
            true => "core:inlineSuggestion",
            false => &item.data.provider,
        };
        let about = [
            format!("score: {}", row.score.value),
            format!("prefix: {}", word.unwrap_or("(no prefix)")),
            format!(
                "valueSelection: [{}, {}]",
                units(item.start),
                units(line.cursor)
            ),
            format!("index: {}", row.item),
            format!("promptInputModel: {before}|{}", &line.text[line.cursor..]),
        ];
        Some((format!("Provider: {provider}"), about.join("\n")))
    }

    fn folders(&self) -> bool {
        (self.list.as_ref()).is_some_and(|list| list.separator.is_some())
    }

    /// Only keys that type something ask, or arrows inside of the list.
    fn may_ask(&self) -> bool {
        self.key.as_deref().is_some_and(|key| {
            !arrow(key, "AB") && key != "\t" && (!key.contains('\x1b') || self.list.is_some())
        })
    }

    fn step(&mut self, before: Option<&Line>, now: &Line) -> Step {
        let open = self.list.is_some();
        let typed = now.prefix();
        let (from, to) = (before.map_or(0, |line| line.cursor), now.cursor);
        let mut ask = std::mem::take(&mut self.again);
        let starts = |text: &str| {
            let triggers = self.options.iter().flat_map(|options| &options.triggers);
            let mut triggers = triggers.filter(|trigger| !trigger.is_empty());
            self.folders() && text.ends_with(slash)
                || triggers.any(|trigger| text.ends_with(trigger.as_str()))
        };
        if to > from {
            let argument = typed.trim().contains(char::is_whitespace);
            let quick = if argument {
                self.rules.arguments
            } else {
                self.rules.commands
            };
            ask |= !open && quick && !typed.ends_with(char::is_whitespace);
            // A dash inside of a word would close a list that still fits.
            let dash =
                (typed.strip_suffix('-')).is_some_and(|text| text.ends_with(char::is_whitespace));
            ask |= self.rules.on_triggers && (dash || starts(typed));
        } else if let Some(before) = before
            && to < from
            && to > 0
            && open
        {
            ask |= self.rules.on_triggers && starts(before.prefix());
        }
        let ask = ask && self.may_ask();
        let key = self.key.as_deref().unwrap_or_default();
        let finished = arrow(key, "C")
            && now.ghost.is_none()
            && before.is_some_and(|line| line.ghost.is_some() && line.text == now.text);
        let blank = to > 1 && typed.ends_with(' ') && !arrow(key, "ABCD");
        // Going back over the start of a word leaves nothing that fits.
        let left = (self.list.as_ref()).is_some_and(|list| to < list.typed)
            && (to == 0
                || before.is_some_and(|line| {
                    let next = line.text.get(to..).and_then(|rest| rest.chars().next());
                    next.is_some_and(|ch| slash(ch) || ch.is_whitespace())
                }));
        Step {
            ask,
            hide: finished || blank || left,
        }
    }

    /// Whether the first row only shows what Tab would insert.
    fn partial(&self) -> bool {
        let chosen = self.list.as_ref().is_some_and(|list| list.chosen);
        !self.explicit && !chosen && self.rules.selection == Selection::Partial
    }

    fn refilter(&mut self, line: &Line, inline: bool) {
        let first = self.explicit || self.rules.selection != Selection::Never;
        let Some(list) = &mut self.list else {
            return;
        };
        if list.items.last().is_some_and(Item::inline) {
            list.items.pop();
        }
        let kind = match self.rules.inline {
            Inline::Off => None,
            Inline::Top => Some(INLINE_TOP),
            Inline::Usual => Some(INLINE),
        };
        let own = kind
            .zip(line.ghost)
            .filter(|_| inline)
            .map(|(kind, ghost)| {
                let start = line.text[..ghost].rfind(' ').map_or(0, |at| at + 1);
                let label = line.text[start..].to_owned();
                // The shell only knows the text. An extension can know more.
                let same = |item: &Item| item.data.label == label.trim();
                let known = list.items.iter().position(same);
                let data = Completion {
                    kind: Some(kind),
                    ..known.map_or_else(
                        || Completion {
                            label: label.clone(),
                            ..Default::default()
                        },
                        |ix| list.items[ix].data.clone(),
                    )
                };
                (Item::new(data, start, list.separator), known)
            });
        let known = own.and_then(|(item, known)| {
            list.items.push(item);
            known
        });
        list.rows = items::filter(&list.items, line, list.separator);
        list.rows.retain(|row| Some(row.item) != known);
        list.selected = (first && !list.rows.is_empty()).then_some(0);
        list.chosen = false;
        list.scroll = Default::default();
        self.view.scroll = Default::default();
    }

    /// What to type for the selected suggestion.
    fn insertion(&self, line: &Line, runs: bool, shell: Shell, arrows: bool) -> Option<String> {
        let item = self.row()?;
        let mut out = if item.inline() {
            RIGHT[usize::from(arrows)].to_owned()
        } else {
            replace(line, item, runs.then_some(self.rules.run), shell)?
        };
        let folder = matches!(item.data.kind, Some(FOLDER | FOLDER_LINK));
        if self.rules.space && !folder && !out.ends_with('\r') {
            out.push(' ');
        }
        Some(out)
    }
}

/// The keys that turn what is typed into the suggestion.
fn replace(line: &Line, item: &Item, run: Option<Run>, shell: Shell) -> Option<String> {
    let unsafe_ = |ch: char| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}');
    if item.data.label.is_empty() || item.data.label.contains(unsafe_) {
        return None;
    }
    let old = line.text.get(item.start..line.cursor)?;
    let new = item.insertion(shell);
    let right = &line.typed()[line.cursor..];
    let count = |text: &str| text.chars().count();
    let same = old.chars().zip(new.chars()).take_while(|(a, b)| a == b);
    let common: usize = same.map(|(ch, _)| ch.len_utf8()).sum();
    let rest = &new[common..];
    let after = &line.text[line.cursor..];
    if !after.is_empty() && common == old.len() && after.starts_with(rest) {
        return Some("\x1bOC".repeat(count(rest)));
    }
    // The end of the word that the cursor is in goes as well.
    let tail = match count(right) {
        0 | 1 => "",
        _ => right.split(' ').next().unwrap_or_default(),
    };
    let equal = old.to_lowercase() == new.to_lowercase();
    let stem = || {
        let dot = new.rfind('.').filter(|&at| at + 1 < new.len());
        dot.is_some_and(|at| old.to_lowercase() == new[..at].to_lowercase())
    };
    let runs = match run {
        None | Some(Run::Never) => false,
        Some(Run::Always) => true,
        Some(Run::Exact) => equal,
        Some(Run::ExactStem) => equal || item.data.file && stem(),
    };
    Some(format!(
        "{}{}{rest}{}",
        "\x7f".repeat(count(&old[common..])),
        "\x1b[3~".repeat(count(tail)),
        if runs { "\r" } else { "" }
    ))
}

impl Terminal {
    pub fn set_completion_providers(
        &mut self,
        options: Option<CompletionOptions>,
        cx: &mut Context<Self>,
    ) {
        if self.suggest.options != options {
            self.dismiss_suggestions(cx);
            self.suggest.options = options;
        }
    }

    /// Another shell runs here now.
    pub(super) fn restart_suggestions(&mut self, cx: &mut Context<Self>) {
        self.forget_typing(cx);
        self.suggest.ready = false;
        self.suggest.seen = None;
    }

    /// What the settings say, and what all windows remember.
    pub fn set_suggest_rules(&mut self, rules: Rules, kept: Kept, cx: &mut Context<Self>) {
        if !rules.enabled {
            self.dismiss_suggestions(cx);
        } else if !self.suggest.rules.enabled && self.has_prompts() {
            cx.emit(TerminalEvent::Ready);
        }
        if (self.suggest.rules, self.suggest.kept) != (rules, kept) {
            (self.suggest.rules, self.suggest.kept) = (rules, kept);
            cx.notify();
        }
    }

    /// Whether the shell tells where its prompts are, so that there can be
    /// suggestions.
    pub fn has_prompts(&self) -> bool {
        self.buffer().callbacks().prompt.known()
    }

    /// Text that nobody typed letter by letter does not open the list.
    pub(super) fn forget_typing(&mut self, cx: &mut Context<Self>) {
        self.dismiss_suggestions(cx);
        self.suggest.key = None;
    }

    pub(super) fn dismiss_suggestions(&mut self, cx: &mut Context<Self>) {
        self.cancel_request(cx);
        self.hide_suggestions(cx);
    }

    fn cancel_request(&mut self, cx: &mut Context<Self>) {
        if self.suggest.asked.take().is_some() {
            let session = self.suggest.session;
            cx.emit(TerminalEvent::CancelCompletion { session });
        }
    }

    fn hide_suggestions(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.suggest;
        state.explicit = state.asked.as_ref().is_some_and(|asked| asked.explicit);
        state.navigated = false;
        state.explain = false;
        state.view.drag = None;
        state.view.focused = false;
        state.view.frames.set(None);
        if state.list.take().is_some() | state.message.take().is_some() {
            cx.notify();
        }
    }

    fn look_at_prompt(&self) -> Seen {
        let buffer = self.buffer();
        buffer.callbacks().prompt.look(buffer.screen())
    }

    /// What is typed at the prompt, if the shell tells where it begins.
    pub fn typed_text(&self) -> Option<String> {
        let buffer = self.buffer();
        let line = buffer.callbacks().prompt.line(buffer.screen())?;
        Some(line.typed().to_owned())
    }

    /// Follow what appears at the prompt. Input that never does, such as a
    /// password or a key that the shell uses, asks for nothing.
    pub(super) fn follow_prompt(&mut self, cx: &mut Context<Self>) {
        if !self.suggest.ready && self.has_prompts() {
            self.suggest.ready = true;
            if self.suggest.rules.enabled {
                cx.emit(TerminalEvent::Ready);
            }
        }
        if !self.suggest.available() {
            return;
        }
        let now = match self.look_at_prompt() {
            Seen::Busy => return,
            Seen::Gone => {
                self.suggest.seen = None;
                return self.dismiss_suggestions(cx);
            }
            Seen::At(line) => line,
        };
        let before = self.suggest.seen.replace(now.clone());
        if before.as_ref() == Some(&now) {
            return;
        }
        let before = before.filter(|line| line.generation == now.generation);
        if before.is_none() {
            self.hide_suggestions(cx);
        }
        let step = self.suggest.step(before.as_ref(), &now);
        if step.ask {
            self.request_suggestions(now.clone(), false, cx);
        }
        if step.hide || self.suggest.message.is_some() {
            return self.hide_suggestions(cx);
        }
        if self.suggest.list.is_some() {
            self.show_rows(&now, cx);
        }
    }

    fn show_rows(&mut self, line: &Line, cx: &mut Context<Self>) {
        // Only these shells suggest a command by themselves.
        let inline = matches!(
            self.shell,
            Shell::Pwsh | Shell::GitBash | Shell::Bash | Shell::Zsh | Shell::Fish
        );
        self.suggest.refilter(line, inline);
        if (self.suggest.list.as_ref()).is_some_and(|list| list.rows.is_empty()) {
            self.hide_suggestions(cx);
        }
        cx.notify();
    }

    pub fn trigger_suggest(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.suggest.available() || !self.focus.is_focused(window) {
            return false;
        }
        let Seen::At(line) = self.look_at_prompt() else {
            return false;
        };
        self.suggest.seen = Some(line.clone());
        self.request_suggestions(line, true, cx);
        true
    }

    fn request_suggestions(&mut self, line: Line, explicit: bool, cx: &mut Context<Self>) {
        self.cancel_request(cx);
        let state = &mut self.suggest;
        state.session = state.session.wrapping_add(1);
        state.explicit |= explicit;
        let slow = explicit.then(|| {
            cx.spawn(async move |this, cx| {
                let timer = cx.background_executor().timer(Duration::from_millis(250));
                timer.await;
                let _ = this.update(cx, |this, cx| {
                    if this.suggest.list.is_none() {
                        this.suggest.message = Some("Loading...");
                        cx.notify();
                    }
                });
            })
        });
        cx.emit(TerminalEvent::Complete {
            session: state.session,
            command_line: line.typed().to_owned(),
            cursor_index: line.prefix().encode_utf16().count(),
            explicit,
        });
        state.asked = Some(Asked {
            line,
            explicit,
            _slow: slow,
        });
    }

    /// Something that a person typed, which can open the list, and what the
    /// key means to most programs.
    pub(super) fn typed_input(&mut self, text: String, means: String, cx: &mut Context<Self>) {
        if means.contains('\r') {
            self.dismiss_suggestions(cx);
        }
        self.write_as(text, &means, cx);
        self.suggest.key = Some(means);
    }

    pub fn receive_completions(
        &mut self,
        session: u64,
        found: Vec<Completion>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if session != self.suggest.session {
            return;
        }
        let Some(asked) = self.suggest.asked.take() else {
            return;
        };
        self.suggest.message = None;
        cx.notify();
        let now = self.suggest.seen.clone();
        let now = now.filter(|line| line.generation == asked.line.generation);
        let Some(now) = now.filter(|_| self.focus.is_focused(window)) else {
            return self.hide_suggestions(cx);
        };
        if !asked.explicit && found.is_empty() {
            return self.hide_suggestions(cx);
        }
        let folder = found.iter().find(|item| item.kind == Some(FOLDER));
        let separator = folder.and_then(|item| item.label.chars().find(|ch| slash(*ch)));
        let items = found.into_iter().filter_map(|data| {
            let start = asked.line.place(data.start)?;
            // Something else can be there by now, from the history perhaps.
            let kept = now.text.get(..start)? == &asked.line.text[..start];
            (kept && start <= now.cursor).then(|| Item::new(data, start, separator))
        });
        self.suggest.list = Some(List {
            items: items.collect(),
            rows: vec![],
            selected: None,
            typed: now.cursor,
            separator,
            chosen: false,
            scroll: Default::default(),
        });
        let explicit = self.suggest.explicit;
        self.show_rows(&now, cx);
        if self.suggest.list.is_none() && explicit {
            self.suggest.message = Some("No suggestions.");
        }
    }

    /// Type the selected suggestion. `runs` also starts the command, if the
    /// settings want that.
    fn accept_suggestion(&mut self, runs: bool, cx: &mut Context<Self>) {
        let Seen::At(line) = self.look_at_prompt() else {
            return self.dismiss_suggestions(cx);
        };
        let arrows = self.buffer().screen().application_cursor();
        let text = self.suggest.insertion(&line, runs, self.shell, arrows);
        let folder = (self.suggest.row()).is_some_and(|item| item.data.kind == Some(FOLDER));
        let key = self.suggest.key.take();
        self.dismiss_suggestions(cx);
        let Some(text) = text else {
            return;
        };
        let more = self.suggest.rules.space && text.ends_with(' ');
        if !text.is_empty() {
            self.write(text, cx);
        }
        // The next letter asks again. A folder can go on at once.
        self.suggest.key = key.or(Some(String::new())).filter(|_| folder || more);
        self.suggest.again = more;
    }

    /// Another row. `by` counts rows, or pages with `pages`.
    fn move_suggestion(&mut self, by: isize, pages: bool, cx: &mut Context<Self>) {
        let page = self.suggest.view.page.get().max(1);
        let Some(list) = &mut self.suggest.list else {
            return;
        };
        let last = list.rows.len() - 1;
        let row = match list.selected {
            None if by < 0 && !pages => last,
            None => 0,
            Some(row) if pages => row.saturating_add_signed(by * page as isize).min(last),
            Some(0) if by < 0 => last,
            Some(row) if by > 0 && row == last => 0,
            Some(row) => row.saturating_add_signed(by),
        };
        list.selected = Some(row);
        list.chosen = true;
        list.scroll
            .scroll_to_item(row, gpui::ScrollStrategy::Nearest);
        self.suggest.navigated |= row != 0;
        self.suggest.view.scroll = Default::default();
        cx.notify();
    }

    /// Commands for the list, by the last part of their names.
    pub fn suggest_command(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match name {
            "triggerSuggest" => {
                self.trigger_suggest(window, cx);
            }
            "selectPrevSuggestion" => self.move_suggestion(-1, false, cx),
            "selectNextSuggestion" => self.move_suggestion(1, false, cx),
            "selectPrevPageSuggestion" => self.move_suggestion(-1, true, cx),
            "selectNextPageSuggestion" => self.move_suggestion(1, true, cx),
            "acceptSelectedSuggestion" => self.accept_suggestion(false, cx),
            "acceptSelectedSuggestionEnter" => self.accept_suggestion(true, cx),
            "hideSuggestWidget" => self.dismiss_suggestions(cx),
            "hideSuggestWidgetAndNavigateHistory" => {
                self.dismiss_suggestions(cx);
                self.write("\x1b[A".into(), cx);
                self.suggest.key = None;
            }
            "suggestToggleDetails" => self.toggle_details(cx),
            "suggestToggleDetailsFocus" => self.toggle_details_focus(cx),
            "terminalSuggestToggleExplainMode" => self.toggle_explain(cx),
            _ => return false,
        }
        true
    }

    fn toggle_details(&mut self, cx: &mut Context<Self>) {
        let open = self.suggest.kept.details;
        let more = |item: &Item| widget::expands(&item.data);
        if open || self.suggest.explain || self.suggest.row().is_some_and(more) {
            self.suggest.view.focused = false;
            cx.emit(Wish::Suggest(Ask::Details(!open)));
        }
    }

    fn toggle_explain(&mut self, cx: &mut Context<Self>) {
        if self.suggest.row().is_none() {
            return;
        }
        self.suggest.explain = !self.suggest.explain;
        if !self.suggest.kept.details {
            self.toggle_details(cx);
        }
        cx.notify();
    }

    fn toggle_details_focus(&mut self, cx: &mut Context<Self>) {
        if self.suggest.list.is_none() {
            return;
        }
        let focus = !self.suggest.view.focused;
        if focus && !self.suggest.kept.details {
            self.toggle_details(cx);
        }
        self.suggest.view.focused = focus;
        cx.notify();
    }

    /// Keys that scroll the details while those have the keyboard.
    pub fn details_key(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let state = &mut self.suggest;
        let shown = state
            .view
            .frames
            .get()
            .is_some_and(|[_, panel]| panel.is_some());
        if !state.view.focused || !shown || key.modifiers.modified() {
            return false;
        }
        let line = f32::from(self.look.cell.height);
        let height = f32::from(state.view.scroll.bounds().size.height);
        let by = match key.key.as_str() {
            "up" => -line,
            "down" => line,
            "pageup" => -height,
            "pagedown" => height,
            "home" => f32::MIN,
            "end" => f32::MAX,
            "escape" => {
                state.view.focused = false;
                cx.notify();
                return true;
            }
            _ => {
                state.view.focused = false;
                return false;
            }
        };
        let most = f32::from(state.view.scroll.max_offset().y);
        let mut offset = state.view.scroll.offset();
        offset.y = px((f32::from(offset.y) - by).clamp(-most, 0.));
        state.view.scroll.set_offset(offset);
        cx.notify();
        true
    }

    pub fn suggest_state(&self) -> Now {
        let state = &self.suggest;
        let list = state.list.as_ref();
        let row = list.and_then(|list| list.selected);
        let waits = state.asked.as_ref().is_some_and(|asked| asked.explicit);
        let partial = !state.explicit && state.rules.selection == Selection::Partial;
        Now {
            available: state.available() && self.has_prompts(),
            visible: list.is_some() || state.message.is_some() || waits,
            row,
            navigated: state.navigated,
            explicit: state.explicit,
            enter: row.is_some_and(|row| !partial || row != 0 || state.navigated),
            history: state.rules.history && !state.navigated,
            runs: row.is_some() && state.rules.run != Run::Never,
        }
    }

    #[cfg(feature = "smoke")]
    pub fn selected_suggestion(&self) -> Option<&str> {
        self.suggest.row().map(|item| item.data.label.as_str())
    }

    /// What stands beside the list while it explains itself.
    #[cfg(feature = "smoke")]
    pub fn explained(&self) -> Option<(String, String)> {
        self.suggest.explained().filter(|_| self.suggest.explain)
    }

    /// The names in the list, best first.
    #[cfg(feature = "smoke")]
    pub fn suggestions(&self) -> Vec<&str> {
        let list = self.suggest.list.as_ref();
        let names = list.map(|list| {
            let rows = list.rows.iter();
            rows.map(|row| list.items[row.item].data.label.as_str())
                .collect()
        });
        names.unwrap_or_default()
    }

    /// Where the list and its details are in the window.
    #[cfg(feature = "smoke")]
    pub fn suggestion_frames(&self) -> [Option<Bounds<Pixels>>; 2] {
        self.suggest.view.frames.get().unwrap_or_default()
    }

    #[cfg(feature = "smoke")]
    pub fn suggestion_message(&self) -> Option<&'static str> {
        self.suggest.message
    }
}

/// What the keys of the list depend on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now {
    pub available: bool,
    pub visible: bool,
    pub row: Option<usize>,
    pub navigated: bool,
    pub explicit: bool,
    /// Enter inserts the selected row.
    pub enter: bool,
    /// Up goes to the last command.
    pub history: bool,
    /// Enter can run the command.
    pub runs: bool,
}

/// What the list wants from the workbench.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// Show or hide the panel with details, in all windows.
    Details(bool),
    /// Keep the size of the list. Nothing means the usual one.
    Size(Option<(f32, f32)>),
    /// A button below the list.
    Command(&'static str),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Line {
        Line {
            generation: 1,
            text: text.replace('|', ""),
            cursor: text.find('|').unwrap_or(text.len()),
            ghost: None,
        }
    }

    fn item(label: &str, kind: u8) -> Completion {
        Completion {
            label: label.into(),
            kind: Some(kind),
            ..Default::default()
        }
    }

    fn state(settings: serde_json::Value) -> Suggest {
        Suggest {
            rules: Rules::read(|key| settings[key].clone()),
            options: Some(CompletionOptions {
                triggers: vec!["=".into()],
            }),
            key: Some("a".into()),
            ..Default::default()
        }
    }

    fn list(state: &mut Suggest, typed: &str, start: usize, items: Vec<Completion>) {
        let folder = items.iter().any(|item| item.kind == Some(FOLDER));
        let items = items.into_iter().map(|data| Item::new(data, start, None));
        state.list = Some(List {
            items: items.collect(),
            rows: vec![],
            selected: None,
            typed: line(typed).cursor,
            separator: folder.then_some('/'),
            chosen: false,
            scroll: Default::default(),
        });
        state.refilter(&line(typed), true);
    }

    fn asks(state: &mut Suggest, before: &str, now: &str) -> bool {
        state.step(Some(&line(before)), &line(now)).ask
    }

    fn hides(state: &mut Suggest, before: &str, now: &str) -> bool {
        state.step(Some(&line(before)), &line(now)).hide
    }

    #[test]
    fn typing_asks_only_where_the_settings_want_it() {
        let quick = |commands: &str, arguments: &str| serde_json::json!({ "quickSuggestions": { "commands": commands, "arguments": arguments } });
        let mut off = state(serde_json::json!({}));
        assert!(!asks(&mut off, "gi", "git") && !asks(&mut off, "git ", "git -"));
        let mut commands = state(quick("on", "off"));
        assert!(asks(&mut commands, "gi", "git"));
        assert!(!asks(&mut commands, "git", "git ") && !asks(&mut commands, "git ", "git s"));
        let mut arguments = state(quick("off", "on"));
        assert!(!asks(&mut arguments, "gi", "git") && asks(&mut arguments, "git ", "git s"));
        // The history, completion by the shell and going through the line.
        for key in ["\x1b[A", "\x1bOB", "\t", "\x1b[C"] {
            commands.key = Some(key.into());
            assert!(!asks(&mut commands, "", "git"), "{key:?}");
        }
        commands.key = None;
        assert!(!asks(&mut commands, "gi", "git"));
    }

    #[test]
    fn some_characters_ask_again_with_an_open_list() {
        let mut it = state(serde_json::json!({ "suggestOnTriggerCharacters": true }));
        assert!(asks(&mut it, "git ", "git -") && asks(&mut it, "a --b", "a --b="));
        assert!(!asks(&mut it, "git cherry", "git cherry-"));
        // Names of branches have slashes as well.
        assert!(!asks(&mut it, "cd src", "cd src/"));
        list(&mut it, "cd s", 3, vec![item("src/", FOLDER)]);
        assert!(asks(&mut it, "cd src", "cd src/") && asks(&mut it, "cd src/", "cd src"));
        let mut off = state(serde_json::json!({}));
        list(&mut off, "cd s", 3, vec![item("src/", FOLDER)]);
        assert!(!asks(&mut off, "cd src", "cd src/"));
    }

    #[test]
    fn the_list_closes_where_nothing_fits_any_more() {
        let mut it = state(serde_json::json!({}));
        list(&mut it, "git st", 4, vec![item("status", 4)]);
        assert!(!hides(&mut it, "git st", "git sta") && !hides(&mut it, "git st", "git s"));
        assert!(hides(&mut it, "git st", "git st "));
        assert!(hides(&mut it, "git st", "git| st"));
        assert!(hides(&mut it, "g", ""));
        it.key = Some("\x1b[D".into());
        assert!(!hides(&mut it, "git s", "git |s"));
        // The right arrow took the text that the shell suggested.
        it.key = Some("\x1b[C".into());
        let ghost = Line {
            ghost: Some(6),
            ..line("git st|atus")
        };
        assert!(it.step(Some(&ghost), &line("git status")).hide);
    }

    #[test]
    fn a_suggestion_of_the_shell_is_a_row() {
        let ghost = Line {
            ghost: Some(6),
            ..line("git st|atus --short")
        };
        let rows = |settings, line: &Line| {
            let mut it = state(settings);
            let mut known = item("status --short", 4);
            known.detail = "Show changes".into();
            list(&mut it, "git st", 4, vec![item("stash", 4), known]);
            it.refilter(line, true);
            let list = it.list.unwrap();
            let rows = list.rows.iter().map(|row| &list.items[row.item].data);
            let row = |data: &Completion| (data.label.clone(), data.kind, data.detail.clone());
            rows.map(row).collect::<Vec<_>>()
        };
        let top = rows(serde_json::json!({}), &ghost);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].0, "status --short");
        assert_eq!(
            (top[0].1, top[0].2.as_str()),
            (Some(INLINE_TOP), "Show changes")
        );
        let off = rows(serde_json::json!({ "inlineSuggestion": "off" }), &ghost);
        assert!(off.iter().all(|row| row.1 == Some(4)));
        let none = rows(serde_json::json!({}), &line("git st"));
        assert!(none.iter().all(|row| row.1 == Some(4)));
    }

    #[test]
    fn a_suggestion_replaces_the_word_and_never_types_control_characters() {
        let run = |text: &str, start, label: &str, how| {
            replace(
                &line(text),
                &Item::new(item(label, 0), start, None),
                how,
                Shell::Bash,
            )
        };
        assert_eq!(run("git st", 4, "status", None).unwrap(), "atus");
        assert_eq!(run("git ST", 4, "status", None).unwrap(), "\x7f\x7fstatus");
        assert_eq!(run("x 🐈b", 2, "test", None).unwrap(), "\x7f\x7ftest");
        // The rest of the word is replaced, or kept if it is the same.
        assert_eq!(
            run("cd sr|xy z", 3, "src", None).unwrap(),
            "\x1b[3~\x1b[3~c"
        );
        assert_eq!(run("cd sr|c z", 3, "src", None).unwrap(), "\x1bOC");
        for label in ["ls\r", "\x1b[2J", "\n", "\u{85}", ""] {
            assert_eq!(run("l", 0, label, None), None, "{label:?}");
        }
        assert_eq!(run("a", 3, "b", None), None);
        let folder = Item::new(item("my dir/", FOLDER), 3, None);
        let end = replace(&line("cd m"), &folder, None, Shell::Bash);
        assert_eq!(end.unwrap(), "y\\ dir/");
    }

    #[test]
    fn enter_runs_a_command_if_the_settings_want_it() {
        let run = |text: &str, label: &str, file, how| {
            let data = Completion {
                file,
                ..item(label, 2)
            };
            let item = Item::new(data, 0, None);
            replace(&line(text), &item, Some(how), Shell::Pwsh).unwrap()
        };
        assert_eq!(run("gi", "git", false, Run::Always), "t\r");
        assert_eq!(run("gi", "git", false, Run::Never), "t");
        assert_eq!(run("gi", "git", false, Run::Exact), "t");
        assert_eq!(run("git", "git", false, Run::Exact), "\r");
        assert_eq!(run("git", "git.exe", true, Run::Exact), ".exe");
        assert_eq!(run("git", "git.exe", true, Run::ExactStem), ".exe\r");
        assert_eq!(run("git", "git.exe", false, Run::ExactStem), ".exe");
    }

    #[test]
    fn a_blank_follows_everything_but_folders() {
        let mut it = state(serde_json::json!({ "insertTrailingSpace": true }));
        let end = |it: &Suggest, text| {
            it.insertion(&line(text), false, Shell::Bash, false)
                .unwrap()
        };
        list(&mut it, "git st", 4, vec![item("status", 4)]);
        assert_eq!(end(&it, "git st"), "atus ");
        list(&mut it, "cd s", 3, vec![item("src/", FOLDER)]);
        assert_eq!(end(&it, "cd s"), "rc/");
    }

    #[test]
    fn the_first_row_is_selected_unless_the_settings_say_no() {
        let mut it = state(serde_json::json!({ "selectionMode": "never" }));
        list(&mut it, "git st", 4, vec![item("status", 4)]);
        assert!(it.row().is_none());
        it.explicit = true;
        it.refilter(&line("git st"), true);
        assert_eq!(it.row().unwrap().data.label, "status");
        assert!(!it.partial());
        let mut partial = state(serde_json::json!({}));
        list(&mut partial, "git st", 4, vec![item("status", 4)]);
        assert!(partial.partial());
        partial.list.as_mut().unwrap().chosen = true;
        assert!(!partial.partial());
    }
}
