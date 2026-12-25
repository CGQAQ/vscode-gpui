//! Save As requests from extensions. The native picker supplies paths, except
//! for a new text that was opened with one.
//! Re-find the original model after every await, even for inactive editors.
use super::*;
use crate::workbench::file_dialogs::{Ask, Kind};
use anyhow::{Context as _, ensure};
use host::SaveTarget;

fn matches_target(target: &SaveTarget, tab: &Tab) -> bool {
    match target {
        SaveTarget::Text { path, version } => tab
            .doc()
            .is_some_and(|d| d.key() == Some(path) && d.version == *version),
        SaveTarget::Virtual {
            uri,
            model,
            version,
            ..
        } => matches!(tab, Tab::Virtual(d)
            if &d.uri == uri && d.model == *model && d.version == *version && !d.saving()),
        SaveTarget::Notebook { path, id, revision } => matches!(tab, Tab::Notebook(b)
            if &b.path == path && &b.id == id && b.revision == *revision && !b.saving()),
        SaveTarget::Binary { path, id, revision } => tab
            .binary()
            .is_some_and(|b| &b.path == path && &b.pane.id == id && b.revision == *revision),
        SaveTarget::Search { id } => matches!(tab, Tab::Search(page) if page.id() == *id),
        SaveTarget::Untitled => tab.doc().is_some_and(|d| d.path.is_none() && d.dirty()),
        SaveTarget::ActiveDraft => false,
    }
}

pub(super) struct Source {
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
        let reason = Reason::Extension(request);
        if !matches!(target, SaveTarget::ActiveDraft) {
            return self.prompt_workspace_save(target, reason, window, cx);
        }
        let tab = self.tabs.get(self.active).filter(|tab| tab.dirty());
        match tab.and_then(Tab::save_target) {
            Some(target) => {
                let source = self.save_source(self.active);
                self.prompt_destinations(vec![(target, source)], reason, window, cx);
            }
            None => self.reply(request, true, Value::Null),
        }
    }

    pub(in crate::workbench) fn prompt_workspace_save(
        &mut self,
        target: SaveTarget,
        reason: Reason,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sources: Vec<_> = (0..self.tabs.len())
            .filter(|&ix| matches_target(&target, &self.tabs[ix]))
            .map(|ix| (target.clone(), self.save_source(ix)))
            .collect();
        if sources.is_empty() {
            if let Reason::Extension(request) = reason {
                self.reply(request, matches!(target, SaveTarget::Untitled), Value::Null);
            }
            return;
        }
        self.prompt_destinations(sources, reason, window, cx);
    }

    pub(super) fn save_source(&self, ix: usize) -> Source {
        let tab = &self.tabs[ix];
        let (path, title) = match tab {
            Tab::Notebook(book) => match book.path.as_deref() {
                Some(path) => (Some(path), format!("Copy of {}", name(path))),
                None if book.is_interactive() && !book.is_repl() => {
                    (None, format!("{}.ipynb", book.title))
                }
                None => (None, book.title.clone()),
            },
            Tab::Virtual(doc) => (None, doc.title.clone()),
            Tab::Search(page) => (page.path(), page.file_name.clone()),
            _ => (
                tab.path(),
                tab.doc().map_or_else(
                    || tab.title().to_owned(),
                    |doc| self.new_file_name(ix).unwrap_or_else(|| doc.title.clone()),
                ),
            ),
        };
        Source {
            editor: tab.editor().cloned(),
            version: tab.doc().map(|d| d.version),
            folder: path
                .and_then(Path::parent)
                .map_or_else(|| self.file_folder(), Path::to_owned),
            title,
        }
    }

    /// Ask where to save each document in turn. Stop when the user cancels.
    pub(super) fn prompt_destinations(
        &mut self,
        sources: Vec<(SaveTarget, Source)>,
        reason: Reason,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Only the extension host that asked may receive the answer.
        let sender = self.host.as_ref().map(|host| host.sender.clone());
        let same_host = |app: &Self, sender: &Option<host::Sender>| match (&app.host, sender) {
            (Some(host), Some(sender)) => host.sender.same_channel(sender),
            (host, sender) => host.is_none() && sender.is_none(),
        };
        cx.spawn_in(window, async move |this, cx| {
            let mut value = None;
            for (target, source) in sources {
                let picker = this.update_here(cx, |app, w, cx| {
                    if !same_host(app, &sender)
                        || !app.tabs.iter().any(|t| source.current(&target, t))
                    {
                        return None;
                    }
                    let known = match &target {
                        SaveTarget::Virtual { path, .. } => path.clone(),
                        _ => None,
                    };
                    let free = |path: &PathBuf| {
                        path.is_absolute()
                            && path.parent().is_some_and(Path::is_dir)
                            && std::fs::symlink_metadata(path).is_err()
                    };
                    let known = known.filter(|path| app.trust.trusted && free(path));
                    Some(app.workspace_destination(&source, known, w, cx))
                });
                let Ok(Some(picker)) = picker else {
                    value = None;
                    break;
                };
                let Some(path) = picker.await else {
                    value = None;
                    break;
                };
                let saved = this
                    .update_here(cx, |app, w, cx| {
                        if !same_host(app, &sender) {
                            return None;
                        }
                        let ix = app.tabs.iter().position(|t| source.current(&target, t))?;
                        // The serializer owns the final write. A close request
                        // must wait for the replacement notebook to arrive.
                        if matches!(target, SaveTarget::Notebook { .. })
                            && !matches!(reason, Reason::Extension(_))
                        {
                            return match app.save_notebook_as(ix, path, reason == Reason::Close) {
                                Ok(()) => Some((Value::Null, None)),
                                Err(error) => {
                                    app.message("error", error.to_string(), cx);
                                    None
                                }
                            };
                        }
                        if matches!(target, SaveTarget::Binary { .. })
                            && !matches!(reason, Reason::Extension(_))
                        {
                            return match app.save_binary_as(ix, path, reason == Reason::Close) {
                                Ok(()) => Some((Value::Null, None)),
                                Err(error) => {
                                    app.message("error", error.to_string(), cx);
                                    None
                                }
                            };
                        }
                        match app.save_workspace_target(ix, path, w, cx) {
                            Ok(result) => {
                                let close = reason == Reason::Close;
                                let done = if matches!(app.tabs.get(ix), Some(Tab::Doc(_))) {
                                    Some(app.finish_save_as(ix, close, w, cx))
                                } else {
                                    if close {
                                        app.remove(ix, w, cx);
                                    }
                                    None
                                };
                                Some((result, done))
                            }
                            Err(error) => {
                                app.message("error", error.to_string(), cx);
                                None
                            }
                        }
                    })
                    .ok()
                    .flatten();
                let Some((result, done)) = saved else {
                    value = None;
                    break;
                };
                // The caller can read the file once formatting is written too.
                if let Some(done) = done {
                    let _ = done.recv().await;
                }
                value = Some(result);
            }
            if let Reason::Extension(request) = reason
                && let Some(sender) = sender
            {
                let _ = sender.send(
                    json!({"type":"result","requestId":request,"ok":value.is_some(),"value":value}),
                );
            }
        })
        .detach();
    }

    fn workspace_destination(
        &mut self,
        source: &Source,
        known: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> std::pin::Pin<Box<dyn Future<Output = Option<PathBuf>>>> {
        if known.is_some() {
            return Box::pin(std::future::ready(known));
        }
        #[cfg(feature = "smoke")]
        if services::smoke_test() && !self.simple_dialogs() {
            return Box::pin(std::future::ready(
                self.saves.destinations.pop_front().flatten(),
            ));
        }
        let ask = Ask::new(Kind::Save, source.folder.clone())
            .title("Save As")
            .name(&source.title);
        self.ask_path(ask, w, cx)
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
            if let Some(draft) = &doc.draft {
                // First save replaces the draft in its own pane. Keep the
                // draft intact if encoding, revision or destination checks fail.
                let format = document::TextEncoding::parse(&draft.encoding)
                    .context("Unknown untitled document encoding")?;
                let crlf = doc.crlf;
                let saved = document::save_as(&path, &doc.text, &Default::default(), crlf, format)?;
                let (anchor, active) = doc.current(cx);
                self.add_doc(Some(path.clone()), saved, w, cx);
                self.tabs[ix] = self.tabs.pop().unwrap();
                let doc = self.tabs[ix].doc_mut().unwrap();
                doc.crlf = crlf;
                doc.saved.crlf = crlf;
                self.set_selection(ix, anchor, active, cx);
                let doc = self.tabs[ix].doc_mut().unwrap();
                doc.capture_selections(cx);
                let snapshot = doc.snapshot(ix == self.active);
                self.send(snapshot);
                self.send(json!({"type":"save","path":path}));
                self.workspace.refresh();
                self.record_recent(recent::Entry::File(path.clone()), cx);
                self.title(w);
                if self.active == ix {
                    self.activate(ix, w, cx);
                }
                self.refresh_git(cx);
                cx.notify();
                return Ok(json!({"path":path}));
            }
            let format = Default::default();
            document::save_as(&path, &doc.text, &Default::default(), doc.crlf, format)?;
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
        if matches!(tab, Tab::Search(_)) {
            self.save_search_file(ix, Some(path), w, cx)?;
            return Ok(json!({"path":self.tabs[ix].path()}));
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
