//! Automatic paste is an editor gesture, separate from clipboard access via
//! extension commands. Permission lives only for this extension host session.
use super::*;

#[derive(Default)]
pub(super) struct ExtensionPaste {
    pub target: Option<(PathBuf, String)>,
    pub enabled: bool,
    pub bypass: bool,
}

impl Workbench {
    pub(super) fn toggle_extension_paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.extension_paste.enabled {
            self.extension_paste.enabled = false;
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
            Some("Matching extensions will receive text you paste into saved files and may change the inserted text or apply other edits. Reloading extensions resets this permission."),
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

    pub(super) fn automatic_paste(
        &self,
        target: gpui::EntityId,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let paste = &self.extension_paste;
        if !paste.enabled || paste.bypass || !self.trust.trusted {
            return false;
        }
        let (Some(host), Some((path, language)), Some(doc)) = (
            &self.host,
            &paste.target,
            self.tabs.get(self.active).and_then(Tab::doc),
        ) else {
            return false;
        };
        if doc.path.as_ref() != Some(path)
            || doc.language() != language
            || doc.editor.entity_id() != target
            || !doc.editor.focus_handle(cx).is_focused(window)
            || self
                .settings
                .at(Some(path), "editor.pasteAs.enabled", language)
                == false
        {
            return false;
        }
        let state = doc.editor.read(cx);
        if state.is_composing() || !state.is_editable() || state.value() != doc.text {
            return false;
        }
        let ((anchor, active_position), secondary) = crate::document::selections(state);
        let item = if services::smoke_test() {
            #[cfg(feature = "smoke")]
            if std::env::var_os("CODE_GPUI_PASTE_PROBE").is_some() {
                Some(gpui::ClipboardItem::new_string("auto".into()))
            } else {
                None
            }
            #[cfg(not(feature = "smoke"))]
            None
        } else {
            cx.read_from_clipboard()
        };
        let Some(item) = item else { return false };
        if !matches!(item.entries(), [gpui::ClipboardEntry::String(_)]) {
            return false;
        }
        let Some(text) = item
            .text()
            .filter(|s| !s.is_empty() && s.len() <= 1024 * 1024)
        else {
            return false;
        };
        let preferences = self
            .settings
            .at(Some(path), "editor.pasteAs.preferences", language);
        host.sender.send(json!({"type":"automaticPaste", "text":text,"path":path,"version":doc.version,
            "anchor":anchor,"activePosition":active_position,"secondary":secondary,"preferences":preferences})).is_ok()
    }
}
