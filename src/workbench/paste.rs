//! Automatic paste is an editor gesture, separate from clipboard access via
//! extension commands. Permission lives only for this extension host session.
use super::*;
use gpui::{App, ClipboardItem};
use ring::rand::{SecureRandom, SystemRandom};

pub(super) fn copy_id(item: &ClipboardItem) -> Option<&str> {
    item.metadata()?
        .strip_prefix("code-gpui-copy:")
        .filter(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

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
    Value::String(item.text().unwrap_or_default())
}

#[derive(Default)]
pub(super) struct ExtensionPaste {
    pub support: host::PasteSupport,
    #[cfg(feature = "smoke")]
    pub clipboard: Option<ClipboardItem>,
    pub enabled: bool,
    pub bypass: bool,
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

    pub(super) fn prepare_copy(
        &mut self,
        target: gpui::EntityId,
        cut: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.extension_paste.support.can_copy {
            cx.propagate();
            return;
        }
        let Some(doc) = self.transfer_target(target, window, cx) else {
            cx.propagate();
            return;
        };
        let state = doc.editor.read(cx);
        let mut selections = state.selections();
        selections.retain(|(range, _)| !range.is_empty());
        if !state.is_copyable()
            || selections.is_empty()
            || selections.iter().map(|(r, _)| r.len() + 1).sum::<usize>() > 1024 * 1024
        {
            cx.propagate();
            return;
        }
        selections.sort_by_key(|(r, _)| r.start);
        let text = selections
            .iter()
            .map(|(r, _)| &doc.text[r.clone()])
            .collect::<Vec<_>>()
            .join("\n");
        let mut bytes = [0u8; 16];
        if SystemRandom::new().fill(&mut bytes).is_err() {
            cx.propagate();
            return;
        }
        let id = format!("{:032x}", u128::from_ne_bytes(bytes));
        let ((anchor, active_position), secondary) = crate::document::selections(state);
        self.send(json!({"type":"prepareCopy", "copyId":id, "text":text, "path":doc.path,
            "version":doc.version, "anchor":anchor, "activePosition":active_position, "secondary":secondary}));
        let item = ClipboardItem::new_string_with_metadata(text, format!("code-gpui-copy:{id}"));
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            self.extension_paste.clipboard = Some(item);
            cx.stop_propagation();
            return;
        }
        if cut {
            // Let GPUI own deletion and undo for every selection. Tag only
            // its completed clipboard write, never replace a different value.
            cx.defer_in(window, move |_, _, cx| {
                if cx.read_from_clipboard().is_some_and(|current| {
                    current.text() == item.text() && current.metadata().is_none()
                }) {
                    cx.write_to_clipboard(item);
                }
            });
            cx.propagate();
        } else {
            cx.write_to_clipboard(item);
            cx.stop_propagation();
        }
    }

    pub(super) fn copy_text(&mut self, text: String, cx: &mut Context<Self>) {
        let item = ClipboardItem::new_string(text);
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            self.extension_paste.clipboard = Some(item);
            return;
        }
        cx.write_to_clipboard(item);
    }

    pub(super) fn clipboard_text(&self, cx: &App) -> Option<String> {
        self.clipboard_item(cx)?.text()
    }

    // Desktop checks must not touch what the user copied.
    pub(super) fn clipboard_item(&self, cx: &App) -> Option<ClipboardItem> {
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            return self.extension_paste.clipboard.clone();
        }
        cx.read_from_clipboard()
    }

    pub(super) fn automatic_paste(
        &self,
        target: gpui::EntityId,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let paste = &self.extension_paste;
        if !paste.support.can_paste {
            return false;
        }
        let (Some(host), Some(doc)) = (&self.host, self.transfer_target(target, window, cx)) else {
            return false;
        };
        let ((anchor, active_position), secondary) =
            crate::document::selections(doc.editor.read(cx));
        let Some(item) = self.clipboard_item(cx) else {
            return false;
        };
        let id = copy_id(&item);
        if id.is_none() && !paste.support.plain {
            return false;
        }
        if !matches!(item.entries(), [gpui::ClipboardEntry::String(_)]) {
            return false;
        }
        let Some(text) = item
            .text()
            .filter(|s| !s.is_empty() && s.len() <= 1024 * 1024)
        else {
            return false;
        };
        let preferences = self.settings.at(
            doc.path.as_deref(),
            "editor.pasteAs.preferences",
            doc.language(),
        );
        host.sender.send(json!({"type":"automaticPaste", "text":text, "copyId":id,"path":doc.path,"version":doc.version,
            "anchor":anchor,"activePosition":active_position,"secondary":secondary,"preferences":preferences})).is_ok()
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
