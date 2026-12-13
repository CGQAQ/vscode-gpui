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

    pub(super) fn show_diff(
        &mut self,
        mut editor: DiffEditor,
        placement: host::Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Refreshing a comparison keeps its tab but replaces the immutable snapshot.
        self.version += 1;
        editor.version = self.version;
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
            ix
        } else {
            self.tabs.push(Tab::Diff(Box::new(editor), self.version));
            self.tabs.len() - 1
        };
        self.place_tab(ix, placement, false, window, cx);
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
            modified_encoding,
            before,
            after,
            placement,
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
                    let mut editor = DiffEditor::new(title, original, modified, prepared);
                    editor.encoding = modified_encoding
                        .as_deref()
                        .and_then(document::TextEncoding::parse)
                        .unwrap_or_default();
                    this.show_diff(editor, placement, window, cx);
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
        let encoding = doc.format();
        let text = doc.text.clone();
        let fallback = doc.saved.format().fallback();
        let model = cx.background_spawn(async move {
            let saved = document::read_as(&path, None, fallback)?.text;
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
                    Ok(prepared) => {
                        let mut editor = DiffEditor::new(title, original, file.into(), prepared);
                        editor.encoding = encoding;
                        this.show_diff(editor, Default::default(), window, cx);
                    }
                    Err(err) => this.message("error", err.to_string(), cx),
                }
            });
        }).detach();
    }
}
