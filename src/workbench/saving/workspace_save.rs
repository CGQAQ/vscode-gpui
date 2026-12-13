//! Save As requests from extensions. Only the native picker supplies paths.
//! Re-find the original model after every await, even for inactive editors.
use super::*;
use anyhow::{Context as _, ensure};
use host::SaveTarget;

fn matches_target(target: &SaveTarget, tab: &Tab) -> bool {
    match target {
        SaveTarget::Text { path, version } => tab
            .doc()
            .is_some_and(|d| d.path.as_ref() == Some(path) && d.version == *version),
        SaveTarget::Virtual {
            uri,
            model,
            version,
        } => matches!(tab, Tab::Virtual(d)
            if &d.uri == uri && d.model == *model && d.version == *version && !d.saving()),
        SaveTarget::Notebook { path, id, revision } => matches!(tab, Tab::Notebook(b)
            if &b.path == path && &b.id == id && b.revision == *revision && !b.saving()),
        SaveTarget::Binary { path, id, revision } => tab
            .binary()
            .is_some_and(|b| &b.path == path && &b.pane.id == id && b.revision == *revision),
        SaveTarget::Untitled => tab.doc().is_some_and(|d| d.path.is_none() && d.dirty()),
    }
}

struct Source {
    editor: Option<Entity<EditorState>>,
    version: Option<u64>,
    folder: PathBuf,
    title: String,
}

impl Source {
    fn current(&self, target: &SaveTarget, tab: &Tab) -> bool {
        matches_target(target, tab)
            && tab.editor() == self.editor.as_ref()
            && tab.doc().map(|d| d.version) == self.version
    }
}

impl Workbench {
    pub(in crate::workbench) fn workspace_save_as(
        &mut self,
        target: SaveTarget,
        request: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let sources: Vec<_> = self
            .tabs
            .iter()
            .filter(|tab| matches_target(&target, tab))
            .map(|tab| {
                let (path, title) = match tab {
                    Tab::Notebook(book) => {
                        (Some(book.path.as_path()), format!("Copy of {}", book.title))
                    }
                    Tab::Virtual(doc) => (None, doc.title.clone()),
                    _ => (
                        tab.path(),
                        tab.doc()
                            .map_or_else(|| tab.title().to_owned(), |doc| doc.title.clone()),
                    ),
                };
                Source {
                    editor: tab.editor().cloned(),
                    version: tab.doc().map(|d| d.version),
                    folder: path
                        .and_then(Path::parent)
                        .unwrap_or(&self.workspace.root)
                        .to_owned(),
                    title,
                }
            })
            .collect();
        if sources.is_empty() {
            self.reply(request, matches!(target, SaveTarget::Untitled), Value::Null);
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let mut value = None;
            for source in sources {
                let picker = this.update(cx, |app, cx| {
                    if !app
                        .host
                        .as_ref()
                        .is_some_and(|h| h.sender.same_channel(&sender))
                        || !app.tabs.iter().any(|t| source.current(&target, t))
                    {
                        return None;
                    }
                    Some(app.workspace_destination(&source, cx))
                });
                let Ok(Some(picker)) = picker else {
                    value = None;
                    break;
                };
                let Some(path) = picker.await else {
                    value = None;
                    break;
                };
                value = this
                    .update_in(cx, |app, w, cx| {
                        if !app
                            .host
                            .as_ref()
                            .is_some_and(|h| h.sender.same_channel(&sender))
                        {
                            return None;
                        }
                        let ix = app.tabs.iter().position(|t| source.current(&target, t))?;
                        match app.save_workspace_target(ix, path, w, cx) {
                            Ok(result) => Some(result),
                            Err(error) => {
                                app.message("error", error.to_string(), cx);
                                None
                            }
                        }
                    })
                    .ok()
                    .flatten();
                if value.is_none() {
                    break;
                }
            }
            let _ = sender.send(
                json!({"type":"result","requestId":request,"ok":value.is_some(),"value":value}),
            );
        })
        .detach();
    }

    fn workspace_destination(
        &mut self,
        source: &Source,
        cx: &mut Context<Self>,
    ) -> std::pin::Pin<Box<dyn Future<Output = Option<PathBuf>>>> {
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            return Box::pin(std::future::ready(
                self.saves.destinations.pop_front().flatten(),
            ));
        }
        let prompt = cx.prompt_for_new_path(&source.folder, Some(&source.title));
        Box::pin(async move { prompt.await.ok()?.ok()? })
    }

    fn save_workspace_target(
        &mut self,
        ix: usize,
        destination: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<Value> {
        let path =
            workspace::canonicalize(destination.parent().context("Missing destination folder")?)?
                .join(destination.file_name().context("Missing file name")?);
        let tab = &self.tabs[ix];
        if tab.binary().is_some() {
            let (path, action) = self.binary_save_as_action(ix, path)?;
            return Ok(json!({"path":path,"action":action}));
        }
        if matches!(tab, Tab::Notebook(_)) {
            let (path, action) = self.notebook_save_as_action(ix, path)?;
            return Ok(json!({"path":path,"action":action}));
        }
        if let Tab::Virtual(doc) = tab {
            ensure!(
                doc.editor.read(cx).value() == doc.text,
                "Provider document changed during Save As"
            );
            ensure!(
                self.index(&path).is_none() && self.notebook_index(&path).is_none(),
                "The destination is open in another tab"
            );
            document::save_eol(&path, &doc.text, &Default::default(), true, doc.crlf)?;
            self.workspace.refresh();
            if self.active == ix {
                self.open_encoded(
                    &path,
                    Some(document::Encoding::Utf8),
                    Default::default(),
                    w,
                    cx,
                );
            }
            return Ok(json!({"path":path}));
        }
        let doc = tab.doc().context("No text editor")?;
        ensure!(
            doc.editor.read(cx).value() == doc.text,
            "Document changed during Save As"
        );
        self.save(ix, Some(path), w, cx)?;
        Ok(json!({"path":self.tabs[ix].doc().and_then(|d| d.path.as_ref())}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_require_document_identity_or_explicit_untitled_scope() {
        let parse = |target: Value| {
            serde_json::from_value::<host::Event>(json!({
                "type": "saveAsRequest", "requestId": 8, "target": target
            }))
        };
        assert!(matches!(
            parse(json!({"kind":"text","path":"sample.js","version":7})),
            Ok(host::Event::SaveAsRequest {
                request_id: 8,
                target: SaveTarget::Text { version: 7, .. }
            })
        ));
        assert!(matches!(
            parse(json!({"kind":"untitled"})),
            Ok(host::Event::SaveAsRequest {
                target: SaveTarget::Untitled,
                ..
            })
        ));
        for invalid in [
            Value::Null,
            json!({"kind":"text","path":"sample.js"}),
            json!({"kind":"virtual","uri":"provider://sample","version":7}),
            json!({"kind":"notebook","path":"sample.gpnb","id":"book"}),
            json!({"kind":"binary","path":"sample.bin","revision":2}),
        ] {
            assert!(parse(invalid).is_err());
        }
    }
}
