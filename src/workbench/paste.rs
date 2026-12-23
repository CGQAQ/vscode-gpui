//! Automatic paste is an editor gesture, separate from clipboard access via
//! extension commands. Permission lives only for this extension host session.
use super::*;
use gpui::{App, ClipboardItem};
use ring::rand::{SecureRandom, SystemRandom};
use std::ops::Range;

// The read operation used by env.clipboard is text-only. Only the separate
// Paste As prompt authorizes a file list or image for one transfer.
pub(super) fn clipboard_value(item: &ClipboardItem, rich: bool) -> Value {
    use base64::prelude::*;
    use gpui::ClipboardEntry;
    if rich {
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
        if !self.require_trust(cx) || (self.host.is_none() && !self.start_host(window, cx)) {
            return;
        }
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let prompt = window.prompt(
            PromptLevel::Warning,
            "Enable automatic extension paste for this session?",
            Some("Matching extensions will receive selections you copy or cut and text you paste in saved files and may change the inserted text or apply other edits. Reloading extensions resets this permission."),
            &["Cancel", "Enable for Session"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if matches!(prompt.await, Ok(1)) {
                let _ = this.update(cx, |this, cx| {
                    if this.trust.trusted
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

    fn transfer_target(
        &self,
        target: gpui::EntityId,
        window: &Window,
        cx: &gpui::App,
    ) -> Option<&crate::document::Document> {
        let paste = &self.extension_paste;
        let doc = self.tabs.get(self.active)?.doc()?;
        let path = doc.path.as_deref()?;
        if !paste.enabled
            || paste.bypass
            || !self.trust.trusted
            || paste.support.path.as_deref() != Some(path)
            || paste.support.language_id.as_deref() != Some(doc.language())
            || doc.editor.entity_id() != target
            || !doc.editor.focus_handle(cx).is_focused(window)
            || self
                .settings
                .at(Some(path), "editor.pasteAs.enabled", doc.language())
                == false
        {
            return None;
        }
        let state = doc.editor.read(cx);
        (!state.is_composing() && state.is_editable() && state.value() == doc.text).then_some(doc)
    }

    /// Copy or cut in the active editor. Without a selection, that is the line.
    pub(super) fn copy_from_editor(
        &mut self,
        target: gpui::EntityId,
        cuts: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.clipboard_editor(target, w, cx) else {
            return;
        };
        let state = editor.read(cx);
        let (text, ranges) = (state.value(), state.selections());
        let rules = self.clipboard_rules(&editor);
        let block = self.has_columns(&editor, cx);
        let Some((new, mut origin)) = clipboard::copied(&text, &ranges, rules, block) else {
            return;
        };
        if self.extension_paste.support.can_copy
            && new.len() <= 1024 * 1024
            && let Some(doc) = self.transfer_target(target, w, cx)
        {
            let mut bytes = [0u8; 16];
            if SystemRandom::new().fill(&mut bytes).is_ok() {
                let id = format!("{:032x}", u128::from_ne_bytes(bytes));
                let ((anchor, active_position), secondary) =
                    crate::document::selections(doc.editor.read(cx));
                self.send(
                    json!({"type":"prepareCopy", "copyId":id, "text":new, "path":doc.path,
                    "version":doc.version, "anchor":anchor, "activePosition":active_position,
                    "secondary":secondary, "lines":rules.copies_lines()}),
                );
                origin.id = Some(id);
            }
        }
        clipboard::write(&new, &origin, cx);
        if cuts {
            self.editor_command("cut", &Value::Null, true, w, cx);
        }
        cx.stop_propagation();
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
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.extension_paste.waiting = None;
        let paste = &self.extension_paste;
        if !paste.support.can_paste {
            return false;
        }
        let (Some(host), Some(doc)) = (&self.host, self.transfer_target(target, window, cx)) else {
            return false;
        };
        let ((anchor, active_position), secondary) =
            crate::document::selections(doc.editor.read(cx));
        let Some(item) = clipboard::get(cx) else {
            return false;
        };
        let id = clipboard::origin_of(&item).id;
        if id.is_none() && !paste.support.plain {
            return false;
        }
        if !matches!(item.entries(), [gpui::ClipboardEntry::String(_)]) {
            return false;
        }
        let rules = self.clipboard_rules(&doc.editor);
        let Some(new) = clipboard::read(rules, cx).filter(|new| new.text.len() <= 1024 * 1024)
        else {
            return false;
        };
        let waiting = doc.path.clone().map(|path| Waiting {
            path,
            version: doc.version,
            text: new.clone(),
        });
        let text = new.text;
        let preferences = self.settings.at(
            doc.path.as_deref(),
            "editor.pasteAs.preferences",
            doc.language(),
        );
        let sent = host.sender.send(json!({"type":"automaticPaste", "text":text, "copyId":id,"path":doc.path,"version":doc.version,
            "anchor":anchor,"activePosition":active_position,"secondary":secondary,"preferences":preferences})).is_ok();
        self.extension_paste.waiting = waiting.filter(|_| sent);
        sent
    }

    /// No extension changed the text that was sent to it.
    pub(super) fn default_paste(
        &mut self,
        path: &Path,
        version: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(waiting) = self.extension_paste.waiting.take() else {
            return;
        };
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        if waiting.path == path
            && waiting.version == version
            && doc.is_some_and(|doc| doc.path.as_deref() == Some(path) && doc.version == version)
        {
            self.editor_command("paste", &waiting.text.arguments(), true, w, cx);
        }
    }

    pub(super) fn clipboard_rules(&self, editor: &Entity<EditorState>) -> clipboard::Rules {
        let tab = self.tabs.iter().find(|tab| tab.editor() == Some(editor));
        let (path, language, tab_size) = match tab {
            Some(Tab::Doc(doc)) => (doc.path.as_deref(), doc.language(), doc.indent.tab_size),
            Some(Tab::Virtual(doc)) => {
                let tab_size = self.settings.tab_size(None, &doc.language).tab_size;
                (None, doc.language.as_str(), tab_size)
            }
            _ => (None, "", 4),
        };
        self.settings.clipboard(path, language, tab_size)
    }

    /// Copying a line needs no selection.
    pub(super) fn can_copy(&self, editor: &Entity<EditorState>, cx: &App) -> bool {
        self.clipboard_rules(editor).copies_lines() || editor.read(cx).is_copyable()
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
        if let Some(Tab::Doc(doc)) = self.tabs.get(self.active)
            && doc.editor == *editor
            && let (Some(path), Some(host)) = (&doc.path, &self.host)
            && self
                .settings
                .at(Some(path), "editor.formatOnPaste", doc.language())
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
