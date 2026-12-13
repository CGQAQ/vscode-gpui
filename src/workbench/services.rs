//! UI requests are answered on the originating host connection, even when
//! the user reloads extensions while a system dialog is open.
use super::*;
use gpui::PromptButton;

struct MessageActions {
    buttons: Vec<PromptButton>,
    handles: Vec<Option<u64>>,
}

impl MessageActions {
    fn new(actions: Vec<host::MessageButton>) -> Self {
        // Code - OSS treats the last explicit close affordance as Cancel.
        // Assign roles explicitly so a regular action named "Cancel" keeps
        // its own handle and never implicitly receives Escape.
        let mut buttons = Vec::new();
        let mut handles = Vec::new();
        let mut close = None;
        for action in actions {
            if action.is_close_affordance {
                close = Some(action);
            } else {
                buttons.push(PromptButton::new(action.label));
                handles.push(Some(action.handle));
            }
        }
        let (button, handle) = match close {
            Some(action) => (PromptButton::cancel(action.label), Some(action.handle)),
            None if buttons.is_empty() => (PromptButton::ok("OK"), None),
            None => (PromptButton::cancel("Cancel"), None),
        };
        buttons.push(button);
        handles.push(handle);
        Self { buttons, handles }
    }

    fn choice(&self, index: usize) -> Option<u64> {
        self.handles.get(index).copied().flatten()
    }
}

impl Workbench {
    pub(super) fn modal_message(
        &self,
        message: host::ModalMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let id = message.request_id;
        #[cfg(feature = "smoke")]
        if smoke_test() && cx.try_global::<smoke::MessageProbe>().is_none() {
            self.reply(id, false, Value::Null);
            return;
        }
        let level = match message.level.as_str() {
            "error" => PromptLevel::Critical,
            "warn" => PromptLevel::Warning,
            _ => PromptLevel::Info,
        };
        let actions = MessageActions::new(message.buttons);
        let prompt = window.prompt(
            level,
            &message.text,
            message.detail.as_deref(),
            &actions.buttons,
            cx,
        );
        cx.spawn_in(window, async move |_, _| {
            let handle = prompt.await.ok().and_then(|i| actions.choice(i));
            let _ = sender.send(json!({
                "type":"result", "requestId":id, "ok":handle.is_some(), "value":handle
            }));
        })
        .detach();
    }

    pub(super) fn paste_action(
        &mut self,
        text_only: bool,
        arg: Option<Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.get(self.active).and_then(Tab::doc).is_none() {
            return;
        }
        self.cancel_completion(cx);
        if text_only || self.active_path().is_none() || !self.trust.trusted {
            self.focus_editor(window, cx);
            self.extension_paste.bypass = true;
            window.dispatch_action(Box::new(gpui_kit::component::input::Paste), cx);
            // dispatch_action queues its callback before this one.
            cx.defer_in(window, |this, _, _| this.extension_paste.bypass = false);
            return;
        }
        if self.host.is_some() || self.start_host(window, cx) {
            let args = arg.into_iter().collect::<Vec<_>>();
            self.send(json!({"type":"command", "id":"editor.action.pasteAs", "args":args}));
        }
    }

    pub(super) fn clipboard_request(
        &self,
        id: u64,
        operation: &str,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let question = match operation {
            "read" => "Allow an extension to read text from your clipboard?",
            "paste" => {
                "Allow extensions to read clipboard text, an image or copied files for Paste As?"
            }
            "write" if text.is_some() => "Allow an extension to replace your clipboard text?",
            _ => {
                self.reply(id, false, Value::Null);
                return;
            }
        };
        if smoke_test() {
            #[cfg(feature = "smoke")]
            if operation == "paste" && std::env::var_os("CODE_GPUI_PASTE_PROBE").is_some() {
                let value = self
                    .extension_paste
                    .clipboard
                    .as_ref()
                    .map(|item| paste::clipboard_value(item, true))
                    .unwrap_or_else(|| json!("name"));
                self.reply(id, true, value);
                return;
            }
            self.reply(id, false, Value::Null);
            return;
        }
        let rich = operation == "paste";
        let read = rich || operation == "read";
        let prompt = window.prompt(
            PromptLevel::Warning,
            question,
            Some(if rich {
                "Copied files may share their paths and contents. Allow only if you requested this paste and trust the extensions in this workspace."
            } else {
                "Only allow this if you expected an extension to use the clipboard."
            }),
            &["Cancel", "Allow Once"],
            cx,
        );
        cx.spawn_in(window, async move |_, cx| {
            let value = if matches!(prompt.await, Ok(1)) {
                cx.update(|_, cx| {
                    if read {
                        let Some(item) = cx.read_from_clipboard() else {
                            return (json!(""), None);
                        };
                        let id = rich
                            .then(|| paste::copy_id(&item))
                            .flatten()
                            .map(str::to_owned);
                        (paste::clipboard_value(&item, rich), id)
                    } else {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                            text.unwrap_or_default(),
                        ));
                        (Value::Null, None)
                    }
                })
                .ok()
            } else {
                None
            };
            let ok = value.is_some();
            let (value, copy_id) = value.unwrap_or_default();
            let _ = sender.send(
                json!({"type":"result","requestId":id,"ok":ok,"value":value,"copyId":copy_id}),
            );
        })
        .detach();
    }

    pub(super) fn file_dialog(
        &self,
        dialog: host::FileDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let id = dialog.request_id;
        if smoke_test() {
            self.reply(id, false, Value::Null);
            return;
        }
        match dialog.operation.as_str() {
            "open" if dialog.files || dialog.directories => {
                let picker = cx.prompt_for_paths(PathPromptOptions {
                    files: dialog.files,
                    directories: dialog.directories,
                    multiple: dialog.multiple,
                    prompt: dialog.label.or(dialog.title).map(Into::into),
                });
                cx.spawn_in(window, async move |_, _| {
                    let paths = picker
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .flatten()
                        .map(|paths| {
                            paths
                                .into_iter()
                                .map(workspace::normalize)
                                .collect::<Vec<_>>()
                        });
                    let _ = sender.send(
                        json!({"type":"result","requestId":id,"ok":paths.is_some(),"value":paths}),
                    );
                })
                .detach();
            }
            "save" => {
                let default = dialog.default_path.as_ref().unwrap_or(&self.workspace.root);
                let (directory, name) = if default.is_dir() {
                    (default.as_path(), None)
                } else {
                    (
                        default.parent().unwrap_or(&self.workspace.root),
                        default.file_name().and_then(|s| s.to_str()),
                    )
                };
                let picker = cx.prompt_for_new_path(directory, name);
                cx.spawn_in(window, async move |_, _| {
                    let path = picker
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .flatten()
                        .map(workspace::normalize);
                    let _ = sender.send(
                        json!({"type":"result","requestId":id,"ok":path.is_some(),"value":path}),
                    );
                })
                .detach();
            }
            _ => self.reply(id, false, Value::Null),
        }
    }
}

pub(super) fn smoke_test() -> bool {
    cfg!(feature = "smoke")
        && std::env::args_os()
            .nth(1)
            .is_some_and(|a| a == "--smoke-test")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(handle: u64, label: &str, close: bool) -> host::MessageButton {
        host::MessageButton {
            handle,
            label: label.into(),
            is_close_affordance: close,
        }
    }

    #[test]
    fn modal_buttons_move_close_last_without_renumbering_handles() {
        let actions = MessageActions::new(vec![
            action(0, "Earlier close", true),
            action(2, "Keep", false),
            action(4, "Stop", true),
            action(5, "Keep", false),
        ]);
        assert_eq!(
            actions.buttons,
            [
                PromptButton::new("Keep"),
                PromptButton::new("Keep"),
                PromptButton::cancel("Stop")
            ]
        );
        assert_eq!(actions.choice(0), Some(2));
        assert_eq!(actions.choice(1), Some(5));
        assert_eq!(actions.choice(2), Some(4));
        assert_eq!(actions.choice(3), None);
    }

    #[test]
    fn modal_synthetic_buttons_do_not_select_an_extension_command() {
        let empty = MessageActions::new(vec![]);
        assert_eq!(empty.buttons, [PromptButton::ok("OK")]);
        assert_eq!(empty.choice(0), None);
        let choices = MessageActions::new(vec![action(0, "Cancel", false)]);
        assert_eq!(
            choices.buttons,
            [PromptButton::new("Cancel"), PromptButton::cancel("Cancel")]
        );
        assert_eq!(choices.choice(0), Some(0));
        assert_eq!(choices.choice(1), None);
        let close = MessageActions::new(vec![action(0, "Dismiss", true)]);
        assert_eq!(close.buttons, [PromptButton::cancel("Dismiss")]);
        assert_eq!(close.choice(0), Some(0));
    }
}
