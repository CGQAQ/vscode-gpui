//! Open immutable comparison snapshots. Only the provider handles review
//! actions, so displaying or closing a diff never writes either resource.
use super::*;
use diff::{DiffEditor, Prepared};

impl Workbench {
    pub(super) fn diff_uri(&self) -> Option<&str> {
        match self.tabs.get(self.active)? {
            Tab::Diff(editor, _) => Some(&editor.modified),
            _ => None,
        }
    }

    fn show_diff(
        &mut self,
        editor: DiffEditor,
        preserve_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Preserve focus in the terminal, panel or sidebar. Don't leave a
        // hidden text input receiving keystrokes after switching tabs.
        let focus = window.focused(cx).filter(|_| {
            preserve_focus
                && !self
                    .tabs
                    .get(self.active)
                    .and_then(Tab::doc)
                    .is_some_and(|doc| doc.editor.focus_handle(cx).is_focused(window))
        });
        let ix = if let Some((ix, current)) =
            self.tabs.iter_mut().enumerate().find_map(|(i, tab)| {
                if let Tab::Diff(current, _) = tab
                    && current.original == editor.original
                    && current.modified == editor.modified
                {
                    return Some((i, current));
                }
                None
            }) {
            **current = editor;
            // Refresh the host's virtual documents even if the URIs and
            // title stayed the same while the proposed contents changed.
            self.last_tabs = None;
            ix
        } else {
            self.version += 1;
            self.tabs.push(Tab::Diff(Box::new(editor), self.version));
            self.tabs.len() - 1
        };
        self.activate(ix, false, window, cx);
        if let Some(focus) = focus {
            window.focus(&focus, cx);
        }
    }

    pub(super) fn open_diff(
        &self,
        request: host::Diff,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let host::Diff {
            request_id,
            title,
            original,
            modified,
            before,
            after,
            preserve_focus,
        } = request;
        let model = cx.background_spawn(async move { Prepared::new(before, after) });
        cx.spawn_in(window, async move |this, cx| {
            let prepared = model.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // Extension-host restarts invalidate both URIs and request IDs.
                if this
                    .host
                    .as_ref()
                    .is_some_and(|h| h.sender.same_channel(&sender))
                {
                    this.show_diff(
                        DiffEditor::new(title, original, modified, prepared),
                        preserve_focus,
                        window,
                        cx,
                    );
                    this.reply(request_id, true, Value::Null);
                }
            });
        })
        .detach();
    }

    pub(super) fn compare_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Doc(doc)) = self.tabs.get(self.active) else {
            return self.message(
                "info",
                "Open a text file to compare it with the saved version.",
                cx,
            );
        };
        let Some(path) = doc.path.clone() else {
            return self.message("info", "Save this file before comparing it.", cx);
        };
        let Ok(file) = url::Url::from_file_path(&path) else {
            return self.message("error", "Cannot compare this file path.", cx);
        };
        let title = format!("{} (Saved ↔ Working)", doc.title);
        let original = file.as_str().replacen("file:", "code-gpui-saved:", 1);
        let version = doc.version;
        let text = doc.text.clone();
        let model = cx.background_spawn(async move {
            let saved = document::read(&path)?.text;
            for source in [&saved, &text] {
                anyhow::ensure!(
                    source.len() <= 16 * 1024 * 1024 && source.matches('\n').count() < 100_000,
                    "Diff sources are limited to 16 MiB and 100,000 lines per side"
                );
            }
            anyhow::Ok(Prepared::new(saved.to_string(), text.to_string()))
        });
        cx.spawn_in(window, async move |this, cx| {
            let prepared = model.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !matches!(this.tabs.get(this.active), Some(Tab::Doc(doc)) if doc.version == version) {
                    return;
                }
                match prepared {
                    Ok(prepared) => this.show_diff(DiffEditor::new(title, original, file.into(), prepared), false, window, cx),
                    Err(err) => this.message("error", err.to_string(), cx),
                }
            });
        }).detach();
    }
}
