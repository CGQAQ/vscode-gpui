//! Extension output is a stream, not a list of lines. Keep offsets in the
//! extension's byte space even after adding prefixes or trimming old chunks.
use super::*;
use host::OutputChannel;

const MAX_BYTES: usize = 1024 * 1024;
const MAX_CHUNKS: usize = 10_000;
pub(super) const LEVELS: [&str; 6] = ["Off", "Trace", "Debug", "Info", "Warning", "Error"];

#[derive(Default)]
pub(super) struct Channel {
    pub label: String,
    pub extension: String,
    language: Option<String>,
    pub level: Option<usize>,
    pub hidden: bool,
    chunks: VecDeque<(u64, String)>,
    bytes: usize,
    minimum: u64,
}

impl Channel {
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

    pub(super) fn text(&self) -> String {
        let mut text = String::with_capacity(self.bytes);
        for (_, s) in &self.chunks {
            text.push_str(s)
        }
        text.replace("\r\n", "\n")
    }
}

#[derive(Default)]
pub(super) struct Channels {
    pub items: BTreeMap<String, Channel>,
    pub selected: Option<String>,
    visible: Option<String>,
    pub editor: Option<Entity<EditorState>>,
    pub dirty: bool,
    pub locked: bool,
}
impl Channels {
    pub fn listed(&self, id: &str) -> Option<&Channel> {
        self.items.get(id).filter(|ch| !ch.hidden)
    }

    pub fn active(&self) -> Option<&Channel> {
        self.listed(self.selected.as_ref()?)
    }
    pub fn label(&self) -> &str {
        self.active().map_or("Code GPUI", |channel| &channel.label)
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
        let focused = self
            .channels
            .editor
            .as_ref()
            .is_some_and(|editor| editor.focus_handle(cx).is_focused(window));
        if id != self.channels.selected {
            self.channels.selected = id;
            self.channels.editor = None;
        }
        self.bottom = Bottom::Output;
        self.bottom_visible = true;
        self.sync_terminal_selection();
        self.sync_output(window, cx);
        if (!preserve || focused) && self.picker.is_none() {
            window.focus(&self.channels.editor.as_ref().unwrap().focus_handle(cx), cx);
        }
        cx.notify();
    }

    pub(super) fn sync_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.bottom_visible && self.bottom == Bottom::Output;
        let showing = if open {
            self.channels.selected.clone()
        } else {
            None
        };
        if self.channels.visible != showing {
            self.send(json!({"type":"visibleOutput","id":showing}));
            self.channels.visible = showing;
        }
        if !open || (self.channels.editor.is_some() && !self.channels.dirty) {
            return;
        }
        self.channels.dirty = false;
        let content = match self.channels.active() {
            Some(channel) => channel.text(),
            None => self
                .output
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        };
        let len = content.len();
        if let Some(editor) = &self.channels.editor {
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
            });
        } else {
            let language = self
                .channels
                .active()
                .and_then(|ch| ch.language.as_deref())
                .unwrap_or("plaintext");
            self.channels.editor = Some(cx.new(|cx| {
                let mut state = EditorState::new(window, cx)
                    .language(document::highlighter(language).to_owned())
                    .soft_wrap(true)
                    .line_number(false)
                    .default_value(content);
                state.set_readonly(true, cx);
                state.set_selected_range(len..len, cx);
                state
            }));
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
                if let Some(key) = &self.channels.selected {
                    if let Some(channel) = self.channels.items.get_mut(key) {
                        channel.chunks.clear();
                        channel.bytes = 0;
                    }
                } else {
                    self.output.clear()
                }
                self.channels.dirty = true;
            }
            "output.level" => {
                if let Some(key) = &self.channels.selected
                    && self.channels.active().is_some_and(|ch| ch.level.is_some())
                {
                    self.pick(Picker::LogLevel(key.clone()), window, cx)
                }
            }
            "output.lock" => self.channels.locked = !self.channels.locked,
            _ => return,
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
                self.channels.items.insert(
                    id,
                    Channel {
                        label,
                        extension,
                        language,
                        level,
                        hidden,
                        ..Default::default()
                    },
                );
            }
            OutputChannel::Show { id, preserve_focus } => {
                self.choose_output(Some(id), preserve_focus, window, cx)
            }
            OutputChannel::Hide { id } => {
                if self.bottom == Bottom::Output
                    && self.bottom_visible
                    && self.channels.selected.as_ref() == Some(&id)
                {
                    self.bottom_visible = false;
                    if self
                        .channels
                        .editor
                        .as_ref()
                        .is_some_and(|e| e.focus_handle(cx).is_focused(window))
                    {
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
                if self.channels.selected.as_ref() == Some(id) {
                    let focused = self
                        .channels
                        .editor
                        .as_ref()
                        .is_some_and(|e| e.focus_handle(cx).is_focused(window));
                    self.channels.selected = None;
                    self.channels.editor = None;
                    if focused && self.bottom_visible && self.bottom == Bottom::Output {
                        self.choose_output(None, false, window, cx);
                    }
                }
            }
            OutputChannel::Truncate { id, till } => {
                if let Some(channel) = self.channels.items.get_mut(&id) {
                    channel.truncate(till);
                    self.channels.dirty |= self.channels.selected.as_ref() == Some(&id);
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
                Some(Picker::OutputChannels(_) | Picker::LogLevel(_))
            )
        {
            self.filter(cx);
        }
    }
    pub(super) fn append_output(&mut self, id: String, offset: u64, text: String) {
        if let Some(channel) = self.channels.items.get_mut(&id) {
            channel.append(offset, text);
            self.channels.dirty |= self.channels.selected.as_ref() == Some(&id);
        }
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
