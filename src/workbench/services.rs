//! UI requests are answered on the originating host connection, even when
//! the user reloads extensions while a system dialog is open.
use super::*;

impl Workbench {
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
            "write" if text.is_some() => "Allow an extension to replace your clipboard text?",
            _ => {
                self.reply(id, false, Value::Null);
                return;
            }
        };
        if smoke_test() {
            self.reply(id, false, Value::Null);
            return;
        }
        let read = operation == "read";
        let prompt = window.prompt(
            PromptLevel::Warning,
            question,
            Some("Only allow this if you expected an extension to use the clipboard."),
            &["Cancel", "Allow Once"],
            cx,
        );
        cx.spawn_in(window, async move |_, cx| {
            let value = if matches!(prompt.await, Ok(1)) {
                cx.update(|_, cx| {
                    if read {
                        Value::String(
                            cx.read_from_clipboard()
                                .and_then(|item| item.text())
                                .unwrap_or_default(),
                        )
                    } else {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                            text.unwrap_or_default(),
                        ));
                        Value::Null
                    }
                })
                .ok()
            } else {
                None
            };
            let _ = sender
                .send(json!({"type":"result","requestId":id,"ok":value.is_some(),"value":value}));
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

fn smoke_test() -> bool {
    cfg!(feature = "smoke")
        && std::env::args_os()
            .nth(1)
            .is_some_and(|a| a == "--smoke-test")
}
