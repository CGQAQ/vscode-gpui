//! Extension output is a stream, not a list of lines. Keep offsets in the
//! extension's byte space even after adding prefixes or trimming old chunks.
mod entries;
mod files;
mod levels;
mod logs;
mod quiet;
use super::*;
use crate::workbench::locale::Hint;
use crate::workbench::locale::say;
use gpui::{App, HighlightStyle, rgba};
use gpui_kit::component::input::{TextDecoration, TextDecorationCollection};
use host::OutputChannel;
use levels::Defaults;
pub(super) use logs::*;
use std::{io::Write as _, ops::Range};

pub(super) type Memory = entries::Filter;

const MAX_BYTES: usize = 1024 * 1024;
const MAX_CHUNKS: usize = 10_000;
/// A log from a file is there to be read, so more of it stays.
const MAX_IMPORT: u64 = 20 * 1024 * 1024;
pub(super) const INFO: usize = 3;
pub(super) const WARNING: usize = 4;
pub(super) const ERROR: usize = 5;
pub(super) const LEVELS: [&str; 6] = ["Off", "Trace", "Debug", "Info", "Warning", "Error"];

#[derive(Default)]
pub(super) struct Channel {
    pub label: String,
    pub extension: String,
    language: Option<String>,
    pub level: Option<usize>,
    pub hidden: bool,
    /// Made by the user, out of other logs or from files.
    user: bool,
    /// The log of a part of the app.
    native: bool,
    /// The logs that show together in this one. Nothing stands for the log
    /// of the app.
    sources: Vec<Option<String>>,
    /// Logs that show together keep their text. This one starts after a time.
    since: Option<String>,
    file: Option<PathBuf>,
    chunks: VecDeque<(u64, String)>,
    bytes: usize,
    minimum: u64,
}

impl Channel {
    pub(super) fn is_log(&self) -> bool {
        self.level.is_some() || self.user
    }

    /// Whether extensions know nothing about it.
    fn is_ours(&self) -> bool {
        self.user || self.native
    }

    fn drop_first(&mut self) {
        if let Some((_, text)) = self.chunks.pop_front() {
            self.bytes -= text.len();
        }
    }

    fn append(&mut self, offset: u64, mut text: String) {
        if offset < self.minimum || text.is_empty() {
            return;
        }
        if text.len() > MAX_BYTES {
            text = text.split_off(text.ceil_char_boundary(text.len() - MAX_BYTES));
        }
        while self.bytes + text.len() > MAX_BYTES || self.chunks.len() >= MAX_CHUNKS {
            self.drop_first();
        }
        self.push(offset, text);
    }

    fn push(&mut self, offset: u64, text: String) {
        self.bytes += text.len();
        self.chunks.push_back((offset, text));
    }

    fn truncate(&mut self, till: u64) {
        self.minimum = self.minimum.max(till);
        while self
            .chunks
            .front()
            .is_some_and(|(start, _)| *start < self.minimum)
        {
            self.drop_first();
        }
    }

    fn clear(&mut self) {
        self.chunks.clear();
        self.bytes = 0;
        if !self.sources.is_empty() {
            self.since = Some(entries::now());
        }
    }

    pub(super) fn text(&self) -> String {
        let mut text = String::with_capacity(self.bytes);
        for (_, s) in &self.chunks {
            text.push_str(s)
        }
        text.replace("\r\n", "\n")
    }
}

pub(super) struct Channels {
    pub items: BTreeMap<String, Channel>,
    /// What the app says itself.
    own: Channel,
    pub selected: Option<String>,
    visible: Option<String>,
    pub editor: Option<Entity<EditorState>>,
    pub dirty: bool,
    pub locked: bool,
    /// The one that an extension showed while Output was closed.
    quiet: Option<String>,
    pub query: Entity<InputState>,
    filter: entries::Filter,
    marks: Option<TextDecorationCollection>,
    /// Where the app put the cursor. Elsewhere the user did.
    placed: Range<usize>,
    /// The filter whose lines were counted last.
    told: String,
    /// Counts the texts in the editor.
    pub version: u64,
    files: Option<files::Files>,
    defaults: Defaults,
    /// The level of logs without one of their own.
    base: usize,
    /// The logs in the list with checkboxes.
    picking: Vec<Option<String>>,
    made: usize,
}

impl Channels {
    pub fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(w, cx).hint("Filter (e.g. text, !excludeText, text1,text2)", w, cx)
        });
        cx.subscribe_here(&query, w, |app, field, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let text = field.read(cx).value().to_string();
                app.note_search(page_searches::Field::Output, text.clone(), cx);
                app.channels.filter.text = text;
                app.channels.dirty = true;
                cx.notify();
            }
        })
        .detach();
        // A check without a profile of its own must not write to the real one.
        let own = !services::smoke_test() || std::env::var_os("CODE_GPUI_DATA_DIR").is_some();
        let profile = settings::profile().ok().filter(|_| own);
        let files = profile.as_deref().map(files::Files::new);
        let defaults = profile.as_deref().map(Defaults::read).unwrap_or_default();
        let asked = crate::cli::session().log.default.and_then(levels::number);
        let base = asked.unwrap_or(defaults.level(None));
        Self {
            items: Default::default(),
            own: Channel {
                label: "Code GPUI".to_owned(),
                language: Some("log".to_owned()),
                level: Some(base),
                file: files.as_ref().map(|files| files.folder.join("window.log")),
                ..Default::default()
            },
            selected: None,
            visible: None,
            editor: None,
            dirty: false,
            locked: false,
            quiet: None,
            query,
            filter: Default::default(),
            marks: None,
            placed: 0..0,
            told: String::new(),
            version: 0,
            files,
            defaults,
            base,
            picking: vec![],
            made: 0,
        }
    }

    /// The channels of extensions go away with them.
    pub fn host_stopped(&mut self) {
        self.items.retain(|_, channel| channel.is_ours());
        self.visible = None;
        self.dirty = true;
        if self.active().is_none() {
            self.selected = None;
            self.editor = None;
        }
    }

    /// Where extensions keep their logs.
    pub fn extension_logs(&self) -> Option<PathBuf> {
        self.files.as_ref().map(files::Files::extensions)
    }

    pub fn listed(&self, id: &str) -> Option<&Channel> {
        self.items.get(id).filter(|ch| !ch.hidden)
    }

    pub fn active(&self) -> Option<&Channel> {
        self.listed(self.selected.as_ref()?)
    }

    /// The channel that shows, which is the log of the app without another.
    pub fn shown(&self) -> &Channel {
        self.active().unwrap_or(&self.own)
    }

    pub fn language(&self) -> Option<&str> {
        self.shown().language.as_deref()
    }

    fn find(&self, id: Option<&str>) -> Option<&Channel> {
        match id {
            Some(id) => self.items.get(id),
            None => Some(&self.own),
        }
    }

    pub fn label(&self) -> &str {
        &self.shown().label
    }

    /// Several logs have the level of the one that tells most.
    fn level_of(&self, channel: &Channel) -> Option<usize> {
        if channel.sources.is_empty() {
            return channel.level;
        }
        let sources = channel.sources.iter();
        (sources.filter_map(|id| self.find(id.as_deref())?.level)).min()
    }

    pub fn level(&self) -> Option<usize> {
        self.level_of(self.shown())
    }

    /// Whether messages can be told apart by their level.
    pub fn is_log(&self) -> bool {
        self.shown().is_log()
    }

    pub fn hidden_levels(&self) -> [bool; 5] {
        self.filter.hidden
    }

    fn text_of(&self, id: Option<&str>) -> String {
        let Some(channel) = self.find(id) else {
            return String::new();
        };
        if channel.sources.is_empty() {
            return channel.text();
        }
        let since = channel.since.as_deref();
        self.merged(&channel.sources, since)
    }

    fn merged(&self, ids: &[Option<String>], since: Option<&str>) -> String {
        let logs: Vec<_> = (ids.iter())
            .filter_map(|id| self.find(id.as_deref()))
            .map(|log| (log.label.clone(), log.text()))
            .collect();
        let logs = logs
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str()));
        entries::merge(logs, since)
    }

    /// The view has to change when this channel is in it.
    fn touch(&mut self, id: Option<&str>) {
        let sources = &self.shown().sources;
        let inside = sources.iter().any(|source| source.as_deref() == id);
        self.dirty |= inside || self.selected.as_deref() == id;
    }

    /// Add a message of the app to its log.
    pub fn say(&mut self, level: usize, text: &str) {
        self.write(None, level, text);
    }

    /// The same for a part of the app with a log of its own.
    pub fn say_in(&mut self, part: (&str, &str), level: usize, text: &str) {
        self.begin(part);
        self.write(Some(part.0), level, text);
    }

    /// Make the log of a part of the app, by its id and name.
    pub fn begin(&mut self, (id, label): (&str, &str)) {
        if self.items.contains_key(id) {
            return;
        }
        let files = self.files.as_ref();
        let channel = Channel {
            label: label.to_owned(),
            language: Some("log".to_owned()),
            level: Some(self.base),
            native: true,
            file: files.map(|files| files.path("", label, |_| false)),
            ..Default::default()
        };
        self.items.insert(id.to_owned(), channel);
    }

    /// The channels that the app writes itself. Extensions have the others.
    fn native(&mut self, id: Option<&str>) -> Option<&mut Channel> {
        match id {
            Some(id) => self.items.get_mut(id).filter(|channel| channel.native),
            None => Some(&mut self.own),
        }
    }

    fn write(&mut self, id: Option<&str>, level: usize, text: &str) {
        let Some(channel) = self.native(id) else {
            return;
        };
        let least = channel.level.unwrap_or(INFO);
        if least == 0 || level < least {
            return;
        }
        let line = entries::line(level, text);
        if crate::cli::session().verbose {
            // Nobody may read this any more.
            let _ = writeln!(std::io::stderr(), "{}", line.trim_end());
        }
        channel.append(0, line.clone());
        let path = channel.file.clone();
        if let (Some(files), Some(path)) = (&self.files, path) {
            files.append(&path, line);
        }
        self.touch(id);
    }
}

/// How the text looks.
pub(super) fn letters(cx: &App) -> (fonts::Letters, gpui::Pixels) {
    let letters = fonts::Letters {
        font: gpui::font(fonts::mono(cx)),
        size: gpui::px(12.),
    };
    (letters, gpui::px(18.))
}

/// What a screen reader says about the lines that a filter leaves.
fn left(lines: usize) -> String {
    match lines {
        0 => say("No results").into(),
        1 => "1 line".into(),
        _ => format!("{lines} lines"),
    }
}

impl Workbench {
    pub(super) fn choose_output(
        &mut self,
        id: Option<String>,
        preserve: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id
            .as_ref()
            .is_some_and(|key| self.channels.listed(key).is_none())
        {
            return;
        }
        let focused = self.output_focused(window, cx);
        if id != self.channels.selected {
            self.channels.selected = id;
            self.channels.editor = None;
            self.channels.locked = false;
        }
        self.raise_tab(Bottom::Output);
        self.sync_output(window, cx);
        if (!preserve || focused) && self.picker.is_none() {
            window.focus(&self.channels.editor.as_ref().unwrap().focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn output_focused(&self, window: &Window, cx: &App) -> bool {
        let editor = self.channels.editor.as_ref();
        editor.is_some_and(|editor| editor.focus_handle(cx).is_focused(window))
    }

    pub(super) fn sync_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.tab_open(Bottom::Output);
        let showing = if open {
            let channel = self.channels.selected.clone();
            channel.filter(|id| !self.channels.items[id].is_ours())
        } else {
            None
        };
        if open {
            self.channels.quiet = None;
        }
        if self.channels.visible != showing {
            self.send(json!({"type":"visibleOutput","id":showing}));
            self.channels.visible = showing;
        }
        if !open || (self.channels.editor.is_some() && !self.channels.dirty) {
            return;
        }
        self.channels.dirty = false;
        let text = self.channels.text_of(self.channels.selected.as_deref());
        let log = self.channels.is_log();
        let (content, found) = self.channels.filter.apply(text, log);
        let len = content.len();
        let lines = content.lines().count();
        self.channels.version += 1;
        if let Some(editor) = &self.channels.editor {
            let old = editor.read(cx).text().clone();
            editor.update(cx, |s, cx| {
                let selection = s.selected_range();
                let y = s.scroll_y_f64();
                let reversed = s.is_selection_reversed();
                s.set_value(content, window, cx);
                if self.channels.locked || !selection.is_empty() {
                    s.set_selected_range_with_direction(selection, reversed, cx);
                    s.set_scroll_y_f64(y, cx);
                } else {
                    s.set_selected_range(len..len, cx);
                }
                self.channels.placed = s.selected_range();
            });
            let version = self.channels.version;
            self.decorations.replaced(editor, &old, version, cx);
        } else {
            let language = self.channels.shown().language.as_deref();
            let language = document::highlighter(language.unwrap_or("plaintext")).to_owned();
            let editor = cx.new(|cx| {
                let mut state = EditorState::new(window, cx)
                    .language(language)
                    .soft_wrap(true)
                    .line_number(false)
                    // It has the find widget of the editors.
                    .searchable(false)
                    .default_value(content);
                state.set_readonly(true, cx);
                state.set_selected_range(len..len, cx);
                state
            });
            cx.observe(&editor, Self::output_cursor_moved).detach();
            self.attach_hints(&editor, cx);
            self.channels.placed = len..len;
            self.channels.marks = None;
            self.channels.editor = Some(editor);
        }
        self.mark_output(found, cx);
        self.say_output_left(lines, window, cx);
    }

    /// Say what a new filter leaves. Lines that come later say nothing.
    fn say_output_left(&mut self, lines: usize, w: &Window, cx: &mut Context<Self>) {
        let filter = self.channels.filter.text.trim();
        if self.channels.told == filter {
            return;
        }
        self.channels.told = filter.to_owned();
        if !filter.is_empty() && self.filters_output(w, cx) {
            self.speak(&left(lines), cx);
        }
    }

    /// Show the words of the filter like matches of a search.
    fn mark_output(&mut self, found: Vec<Range<usize>>, cx: &mut Context<Self>) {
        let Some(editor) = &self.channels.editor else {
            return;
        };
        if found.is_empty() && self.channels.marks.is_none() {
            return;
        }
        let key = "editor.findMatchHighlightBackground";
        let color = theme::ink(cx, key, 0xea5c0055, 0xea5c0055);
        let style = HighlightStyle {
            background_color: Some(rgba(color).into()),
            ..Default::default()
        };
        let found = found.into_iter();
        let found: Vec<_> = found.map(|at| TextDecoration::new(at, style)).collect();
        let marks = self.channels.marks.get_or_insert_with(|| {
            editor.update(cx, |state, cx| {
                state.create_decorations_collection(vec![], cx)
            })
        });
        marks.set(found, cx);
    }

    /// Going to a line stops the scrolling, and going to the last one starts
    /// it again.
    fn output_cursor_moved(&mut self, editor: Entity<EditorState>, cx: &mut Context<Self>) {
        if self.channels.editor.as_ref() != Some(&editor) {
            return;
        }
        let state = editor.read(cx);
        let selection = state.selected_range();
        if self.channels.placed == selection {
            return;
        }
        let text = state.text();
        let line = |offset| Pos::at(text, offset).line;
        let last = line(state.cursor()) == line(text.len());
        self.channels.placed = selection;
        let smart = self.settings.get("output.smartScroll.enabled", "") != false;
        if smart && self.channels.locked == last {
            self.channels.locked = !last;
            cx.notify();
        }
    }

    pub(super) fn output_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            "workbench.action.showOutputChannels" => {
                let mut entries = vec![None];
                entries.extend(
                    self.channels
                        .items
                        .iter()
                        .filter(|(_, c)| !c.hidden)
                        .map(|(id, _)| Some(id.clone())),
                );
                self.pick(Picker::OutputChannels(entries), window, cx);
            }
            "workbench.output.action.clearOutput" => {
                match &self.channels.selected {
                    Some(key) => {
                        if let Some(channel) = self.channels.items.get_mut(key) {
                            channel.clear();
                        }
                    }
                    None => {
                        self.channels.own.clear();
                        self.output.clear()
                    }
                }
                self.channels.dirty = true;
            }
            "output.lock" => {
                self.channels.locked = !self.channels.locked;
                if !self.channels.locked
                    && let Some(editor) = &self.channels.editor
                {
                    let end = editor.update(cx, |state, cx| {
                        let end = state.text().len();
                        state.set_selected_range(end..end, cx);
                        end
                    });
                    self.channels.placed = end..end;
                }
            }
            _ => return self.log_command(id, window, cx),
        }
        cx.notify();
    }

    pub(super) fn channel_event(
        &mut self,
        event: OutputChannel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let membership_changed = matches!(
            event,
            OutputChannel::Visibility { .. } | OutputChannel::Dispose { .. }
        );
        match event {
            OutputChannel::Register {
                id,
                label,
                extension,
                language,
                level,
                hidden,
            } => {
                let taken = |path: &Path| {
                    let mut others = self.channels.items.iter();
                    others.any(|(key, other)| *key != id && other.file.as_deref() == Some(path))
                };
                let files = self.channels.files.as_ref();
                let file = files.map(|files| files.path(&extension, &label, taken));
                self.channels.items.insert(
                    id,
                    Channel {
                        label,
                        extension,
                        language,
                        level,
                        hidden,
                        file,
                        ..Default::default()
                    },
                );
            }
            OutputChannel::Show { id, preserve_focus } => {
                self.reveal_output(id, preserve_focus, window, cx)
            }
            OutputChannel::Hide { id } => {
                if self.tab_open(Bottom::Output) && self.channels.selected.as_ref() == Some(&id) {
                    self.lower_tab(Bottom::Output);
                    if self.output_focused(window, cx) {
                        self.focus_editor(window, cx);
                    }
                }
            }
            OutputChannel::Visibility { id, visible: true } => {
                if let Some(channel) = self.channels.items.get_mut(&id) {
                    channel.hidden = false;
                }
            }
            OutputChannel::Visibility {
                ref id,
                visible: false,
            }
            | OutputChannel::Dispose { ref id } => {
                if matches!(event, OutputChannel::Dispose { .. }) {
                    self.channels.items.remove(id);
                } else if let Some(channel) = self.channels.items.get_mut(id) {
                    channel.hidden = true;
                }
                self.leave_output(id, window, cx);
            }
            OutputChannel::Truncate { id, till } => {
                if let Some(channel) = self.channels.items.get_mut(&id) {
                    channel.truncate(till);
                    if let (Some(files), Some(path)) = (&self.channels.files, &channel.file) {
                        files.empty(path);
                        files.append(path, channel.text());
                    }
                    self.channels.touch(Some(&id));
                }
            }
            OutputChannel::Level { id, level } => {
                if let Some(channel) = self.channels.items.get_mut(&id) {
                    channel.level = Some(level);
                }
            }
            OutputChannel::Toggle => self.command(&Cmd("output"), window, cx),
            OutputChannel::Pick => {
                self.output_command("workbench.action.showOutputChannels", window, cx)
            }
            OutputChannel::ClearActive => {
                self.output_command("workbench.output.action.clearOutput", window, cx)
            }
        }
        if membership_changed
            && matches!(
                self.picker,
                Some(Picker::OutputChannels(_) | Picker::Logs(_))
            )
        {
            self.filter(cx);
        }
    }

    /// Show the log of the app instead of a channel that is gone.
    fn leave_output(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.channels.selected.as_deref() != Some(id) {
            return;
        }
        let focused = self.output_focused(window, cx);
        self.channels.selected = None;
        self.channels.editor = None;
        if focused && self.tab_open(Bottom::Output) {
            self.choose_output(None, false, window, cx);
        }
    }

    pub(super) fn append_output(&mut self, id: String, offset: u64, text: String) {
        if let Some(channel) = self.channels.items.get_mut(&id) {
            if let (Some(files), Some(path)) = (&self.channels.files, &channel.file) {
                files.append(path, text.clone());
            }
            channel.append(offset, text);
            self.channels.touch(Some(&id));
        }
    }

    pub(super) fn output_memory(&self) -> Memory {
        self.channels.filter.clone()
    }

    pub(super) fn recall_output(&mut self, filter: Memory, w: &mut Window, cx: &mut Context<Self>) {
        let text = filter.text.clone();
        self.channels.filter = filter;
        self.channels.dirty = true;
        let query = self.channels.query.clone();
        query.update(cx, |field, cx| field.set_value(text, w, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clear_and_replace_preserve_raw_offsets_and_fragment_boundaries() {
        let mut ch = Channel::default();
        ch.append(0, "中🙂".into());
        ch.append(7, "old\n".into());
        ch.append(11, "new\r".into());
        ch.truncate(11);
        ch.append(15, "\n".into());
        assert_eq!(ch.text(), "new\n");
        ch.truncate(24);
        ch.append(16, "delayed".into());
        ch.append(24, "next".into());
        assert_eq!(ch.text(), "next");
    }
    #[test]
    fn scrollback_has_utf8_safe_size_and_chunk_limits() {
        let mut ch = Channel::default();
        ch.append(0, "中".repeat(MAX_BYTES / 3 + 1));
        assert!(ch.text().len() <= MAX_BYTES);
        for i in 0..=MAX_CHUNKS {
            ch.append((MAX_BYTES + i) as u64, "a".into());
        }
        assert_eq!(ch.text(), "a".repeat(MAX_CHUNKS));
    }
}
