//! Automatic paste is an editor gesture, separate from clipboard access via
//! extension commands. Permission lives only for this extension host session.
use super::*;
use gpui::{App, ClipboardEntry, ClipboardItem};
use ring::rand::{SecureRandom, SystemRandom};
use std::ops::Range;

// The read operation used by env.clipboard is text-only. Only the separate
// Paste As prompt authorizes a file list or image for one transfer.
pub(super) fn clipboard_value(item: &ClipboardItem, rich: bool) -> Value {
    use base64::prelude::*;
    if rich {
        let files = clipboard::files::files_of(item);
        if !files.is_empty() {
            return match files.len() > 64 {
                true => json!({"error":"Paste up to 64 files at a time."}),
                false => json!({"paths":files}),
            };
        }
        for entry in item.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(paths) => {
                    let paths = paths.paths();
                    if paths.len() > 64
                        || paths
                            .iter()
                            .any(|p| !p.is_absolute() || p.to_str().is_none())
                    {
                        return json!({"error":"Paste up to 64 files with valid local paths."});
                    }
                    return json!({"paths":paths});
                }
                ClipboardEntry::Image(image) => {
                    if image.bytes.len() > 16 * 1024 * 1024 {
                        return json!({"error":"Clipboard image exceeds 16 MiB."});
                    }
                    return json!({"image":{"name":format!("image.{}",image.format.extension()),
                        "mime":image.format.mime_type(),"base64":BASE64_STANDARD.encode(&image.bytes)}});
                }
                ClipboardEntry::String(_) => {}
            }
        }
    }
    let text = item.text().unwrap_or_default();
    // An editor has other line breaks than the clipboard of Windows.
    Value::String(if rich {
        text.replace("\r\n", "\n")
    } else {
        text
    })
}

#[derive(Default)]
pub(super) struct ExtensionPaste {
    pub support: host::PasteSupport,
    pub enabled: bool,
    pub bypass: bool,
    /// What the editor pastes itself if no extension has another idea.
    waiting: Option<Waiting>,
    /// The button that offers something else.
    pub choices: Option<paste_choices::Choices>,
    /// The sign that an extension still works.
    pub wait: Option<paste_choices::Wait>,
}

impl ExtensionPaste {
    /// Without permission, only the extensions of the app itself take part.
    fn ways(&self) -> host::PasteWays {
        if self.enabled {
            self.support.all
        } else {
            self.support.builtin.ways
        }
    }
}

/// Built-in extensions do something with a single address. The editor pastes
/// all other text at once.
fn may_be_address(text: &str) -> bool {
    let text = text.trim();
    text.contains(':') && !text.contains(char::is_whitespace)
}

struct Waiting {
    path: PathBuf,
    version: u64,
    text: clipboard::Text,
}

impl Workbench {
    pub(super) fn toggle_extension_paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.extension_paste.enabled {
            self.extension_paste.enabled = false;
            self.send(json!({"type":"clearCopy"}));
            self.message("info", "Automatic extension paste disabled.", cx);
            return;
        }
        if !self.require_trust_in_folder(cx)
            || (self.host.is_none() && !self.start_host(window, cx))
        {
            return;
        }
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let prompt = window.ask(
            PromptLevel::Warning,
            "Enable automatic extension paste for this session?",
            Some("Matching extensions will receive selections you copy or cut and text you paste in saved files and may change the inserted text or apply other edits. Reloading extensions resets this permission."),
            &["Cancel", "Enable for Session"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if matches!(prompt.await, Ok(1)) {
                let _ = this.update(cx, |this, cx| {
                    if this.is_trusted()
                        && this
                            .host
                            .as_ref()
                            .is_some_and(|h| h.sender.same_channel(&sender))
                    {
                        this.extension_paste.enabled = true;
                        this.message(
                            "info",
                            "Automatic extension paste enabled for this session.",
                            cx,
                        );
                    }
                });
            }
        })
        .detach();
    }

    /// The text with the keyboard, if extensions said that they can do
    /// something there.
    fn transfer_target(
        &self,
        target: gpui::EntityId,
        window: &Window,
        cx: &gpui::App,
    ) -> Option<&crate::document::Document> {
        let doc = self.paste_target(target, window, cx)?;
        let support = &self.extension_paste.support;
        let is_known = support.path.as_deref() == doc.key()
            && support.language_id.as_deref() == Some(doc.language());
        is_known.then_some(doc)
    }

    fn paste_target(
        &self,
        target: gpui::EntityId,
        window: &Window,
        cx: &gpui::App,
    ) -> Option<&crate::document::Document> {
        let doc = self.tabs.get(self.active)?.text()?;
        let path = doc.key()?;
        if self.extension_paste.bypass
            || !self.is_trusted()
            || doc.editor.entity_id() != target
            || !doc.editor.focus_handle(cx).is_focused(window)
            || self.settings.at(
                doc.place().or(Some(path)),
                "editor.pasteAs.enabled",
                doc.language(),
            ) == false
        {
            return None;
        }
        let state = doc.editor.read(cx);
        (!state.is_composing() && state.is_editable() && state.value() == doc.text).then_some(doc)
    }

    /// Copy or cut in the active editor. Without a selection, that is the line.
    /// False if this editor is not in use or there is nothing to copy.
    pub(super) fn copy_from_editor(
        &mut self,
        target: gpui::EntityId,
        cuts: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let editor = self.clipboard_editor(target, w, cx);
        let done = editor.is_some_and(|editor| self.copy_editor(&editor, cuts, w, cx));
        if done {
            cx.stop_propagation();
        }
        done
    }

    /// Whether there was something to copy.
    pub(super) fn copy_editor(
        &mut self,
        editor: &Entity<EditorState>,
        cuts: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = editor.read(cx);
        let (text, ranges) = (state.value(), state.selections());
        let rules = self.clipboard_rules(editor);
        let block = self.has_columns(editor, cx);
        let Some((new, mut origin)) = clipboard::copied(&text, &ranges, rules, block) else {
            return false;
        };
        if self.extension_paste.ways().can_copy
            && new.len() <= 1024 * 1024
            && let Some(doc) = self.transfer_target(editor.entity_id(), w, cx)
        {
            let mut bytes = [0u8; 16];
            if SystemRandom::new().fill(&mut bytes).is_ok() {
                let id = format!("{:032x}", u128::from_ne_bytes(bytes));
                let ((anchor, active_position), secondary) =
                    crate::document::selections(doc.editor.read(cx));
                self.send(
                    json!({"type":"prepareCopy", "copyId":id, "text":new, "path":doc.key(),
                    "builtin":!self.extension_paste.enabled,
                    "version":doc.version, "anchor":anchor, "activePosition":active_position,
                    "secondary":secondary, "lines":rules.copies_lines()}),
                );
                origin.id = Some(id);
            }
        }
        clipboard::write(&new, &origin, cx);
        self.color_copied(editor, &ranges, cx);
        if cuts {
            self.editor_command("cut", &Value::Null, true, w, cx);
        }
        true
    }

    pub(super) fn copy_text(&mut self, text: String, cx: &mut Context<Self>) {
        clipboard::put(ClipboardItem::new_string(text), cx);
    }

    pub(super) fn clipboard_text(&self, cx: &App) -> Option<String> {
        Some(clipboard::text_of(&clipboard::get(cx)?)?.text)
    }

    pub(super) fn automatic_paste(
        &mut self,
        target: gpui::EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.extension_paste.waiting = None;
        if let Some(item) = clipboard::get(cx).filter(clipboard::files::has_files) {
            return self.paste_files(target, &item, window, cx);
        }
        let paste = &self.extension_paste;
        let (ways, builtin) = (paste.ways(), !paste.enabled);
        if !ways.can_paste {
            return false;
        }
        let (Some(host), Some(doc)) = (&self.host, self.transfer_target(target, window, cx)) else {
            return false;
        };
        let Some(item) = clipboard::get(cx) else {
            return false;
        };
        let texts = item
            .entries()
            .iter()
            .filter(|entry| matches!(entry, ClipboardEntry::String(_)))
            .count();
        if texts == 0 {
            // The question about other extensions names only text.
            if !paste.support.builtin.files {
                return false;
            }
            let value = clipboard_value(&item, true);
            if let Some(error) = value["error"].as_str() {
                self.message("warn", error.to_owned(), cx);
                return true;
            }
            return value.is_object() && {
                let gesture = self.paste_gesture(doc, value, true, cx);
                host.sender.send(gesture).is_ok()
            };
        }
        let id = clipboard::origin_of(&item).id;
        if texts < item.entries().len() || (id.is_none() && !ways.plain) {
            return false;
        }
        let rules = self.clipboard_rules(&doc.editor);
        let Some(new) = clipboard::read(rules, cx).filter(|new| {
            new.text.len() <= 1024 * 1024 && (!builtin || id.is_some() || may_be_address(&new.text))
        }) else {
            return false;
        };
        let content = json!({"text":new.text, "copyId":id});
        let gesture = self.paste_gesture(doc, content, builtin, cx);
        let waiting = doc.key().map(|path| Waiting {
            path: path.to_owned(),
            version: doc.version,
            text: new,
        });
        let sent = host.sender.send(gesture).is_ok();
        self.extension_paste.waiting = waiting.filter(|_| sent);
        sent
    }

    /// Copied files become their paths, or what a built-in extension makes of
    /// them. The question about other extensions names only text.
    fn paste_files(
        &mut self,
        target: gpui::EntityId,
        item: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.paste_target(target, window, cx).is_none()
            || (self.host.is_none() && !self.start_host(window, cx))
        {
            return false;
        }
        let value = clipboard_value(item, true);
        if let Some(error) = value["error"].as_str() {
            self.message("warn", error.to_owned(), cx);
            return true;
        }
        let (Some(host), Some(doc)) = (&self.host, self.paste_target(target, window, cx)) else {
            return false;
        };
        let gesture = self.paste_gesture(doc, value, true, cx);
        host.sender.send(gesture).is_ok()
    }

    fn paste_gesture(
        &self,
        doc: &crate::document::Document,
        mut content: Value,
        builtin: bool,
        cx: &App,
    ) -> Value {
        let ((anchor, active_position), secondary) =
            crate::document::selections(doc.editor.read(cx));
        let preferences = self
            .settings
            .at(doc.key(), "editor.pasteAs.preferences", doc.language());
        let gesture = json!({"type":"automaticPaste", "path":doc.key(), "version":doc.version,
            "anchor":anchor, "activePosition":active_position, "secondary":secondary,
            "preferences":preferences, "builtin":builtin,
            "chooses":self.offers_choices(false, doc.key(), doc.language())});
        if let (Some(content), Value::Object(gesture)) = (content.as_object_mut(), gesture) {
            content.extend(gesture);
        }
        content
    }

    /// No extension changed the text that was sent to it.
    pub(super) fn default_paste(
        &mut self,
        path: &Path,
        version: u64,
        choices: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(waiting) = self.extension_paste.waiting.take() else {
            return;
        };
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        // After another choice was undone, the text has a later version.
        if waiting.path == path
            && waiting.version <= version
            && doc.is_some_and(|doc| doc.key() == Some(path) && doc.version == version)
        {
            self.editor_command("paste", &waiting.text.arguments(), true, w, cx);
            if choices {
                self.show_choices(path, false, cx);
                self.extension_paste.waiting = Some(waiting);
            }
        }
    }

    pub(super) fn clipboard_rules(&self, editor: &Entity<EditorState>) -> clipboard::Rules {
        let mut texts = self.tabs.iter().filter_map(|tab| match tab {
            Tab::Doc(_) | Tab::Search(_) | Tab::Virtual(_) | Tab::Notebook(_) => tab.placed_text(),
            _ => None,
        });
        let Some((doc, path)) = texts.find(|(doc, _)| doc.editor == *editor) else {
            return self.clipboard(None, "", 4);
        };
        self.clipboard(path, doc.language(), doc.indent.tab_size)
    }

    /// Paste into a cell like into any other text. False if the user works in
    /// another text.
    pub(super) fn paste_into(
        &mut self,
        editor: &Entity<EditorState>,
        new: &clipboard::Text,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self.tabs.get(self.active).and_then(Tab::open_text);
        text.is_some_and(|doc| doc.editor == *editor)
            && self.editor_command("paste", &new.arguments(), false, w, cx)
    }

    /// Indent and format pasted text if the settings ask for it.
    pub(super) fn tidy_paste(
        &mut self,
        editor: &Entity<EditorState>,
        mut added: Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = editor.read(cx);
        let (text, ranges) = (state.value(), state.selections());
        if let Some(change) = self.indent_pasted(editor, &text, &added, &ranges) {
            let grown = change.edits.iter().map(|(range, indent)| {
                if range.start < added.end {
                    indent.len() as isize - range.len() as isize
                } else {
                    0
                }
            });
            added.end = added.end.saturating_add_signed(grown.sum());
            editor_commands::apply(editor, change, w, cx);
            self.publish_command(true, w, cx);
        }
        let tab = self.tabs.get(self.active);
        if let Some((doc, place)) = tab.and_then(Tab::placed_text)
            && tab.and_then(Tab::open_text).is_some()
            && doc.editor == *editor
            && let (Some(path), Some(host)) = (doc.key(), &self.host)
            && self
                .settings
                .at(place, "editor.formatOnPaste", doc.language())
                == true
        {
            let text = editor.read(cx).text();
            let (start, end) = (Pos::at(text, added.start), Pos::at(text, added.end));
            host.send(
                json!({"type":"formatPasted","path":path,"version":doc.version,
                "range":{"start":start,"end":end}}),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_extensions_see_only_single_addresses() {
        for text in ["https://a.b/c d", "plain", "one\ntwo: three", " "] {
            assert!(!may_be_address(text), "{text}");
        }
        for text in ["https://a.b/c", " mailto:me@a.b\n"] {
            assert!(may_be_address(text), "{text}");
        }
    }

    #[test]
    fn only_rich_paste_exposes_files_and_images() {
        let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![137, 80, 78, 71]);
        let item = ClipboardItem::new_image(&image);
        assert_eq!(clipboard_value(&item, false), json!(""));
        assert_eq!(
            clipboard_value(&item, true),
            json!({"image":{
            "mime":"image/png","name":"image.png","base64":"iVBORw=="}})
        );
        let path = std::env::temp_dir().join("a #.png");
        let mut item = ClipboardItem::new_string("plain".into());
        item.entries
            .push(gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
                [path.clone()].into_iter().collect(),
            )));
        assert_eq!(clipboard_value(&item, false), json!("plain"));
        assert_eq!(clipboard_value(&item, true), json!({"paths":[path]}));
    }
}
