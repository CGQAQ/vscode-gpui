//! Automatic paste is an editor gesture, separate from clipboard access via
//! extension commands. Permission lives only for this extension host session.
use super::*;
use gpui::ClipboardItem;
use ring::rand::{SecureRandom, SystemRandom};

pub(super) fn copy_id(item: &ClipboardItem) -> Option<&str> {
    item.metadata()?
        .strip_prefix("code-gpui-copy:")
        .filter(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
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
        let item = if services::smoke_test() {
            #[cfg(feature = "smoke")]
            {
                paste.clipboard.clone()
            }
            #[cfg(not(feature = "smoke"))]
            {
                None
            }
        } else {
            cx.read_from_clipboard()
        };
        let Some(item) = item else { return false };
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
