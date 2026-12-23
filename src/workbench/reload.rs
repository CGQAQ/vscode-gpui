//! Detect external edits without requiring an extension host. Capture the
//! saved bytes and buffer version before leaving the UI thread.
use super::*;
use document::{FileContents, Stamp};

pub(super) const REVERT_CLOSE: &str = "workbench.action.revertAndCloseActiveEditor";

struct Probe {
    path: PathBuf,
    version: u64,
    saved: FileContents,
    output_encoding: Option<document::TextEncoding>,
    warning: bool,
    dirty: bool,
}

impl Probe {
    fn new(doc: &Document) -> Option<Self> {
        Some(Self {
            path: doc.path.clone()?,
            version: doc.version,
            saved: doc.saved.clone(),
            output_encoding: doc.output_encoding,
            warning: doc.disk_warning,
            dirty: doc.dirty(),
        })
    }

    fn current(&self, doc: &Document) -> bool {
        doc.path.as_ref() == Some(&self.path)
            && doc.version == self.version
            && doc.output_encoding == self.output_encoding
            && self.saved.stamp == doc.saved.stamp
            && self.saved.same_bytes(&doc.saved)
    }

    fn changed(&self) -> bool {
        let stamp = Stamp::read(&self.path);
        self.warning || stamp.is_none() || self.saved.stamp != stamp
    }
}

impl Workbench {
    pub(super) fn reload_encoded(
        &mut self,
        ix: usize,
        saved: FileContents,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(probe) = self.tabs[ix].doc().and_then(Probe::new) {
            self.finish_reload(probe, Ok(saved), true, w, cx);
        }
    }

    pub(super) fn watch_files(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(950))
                    .await;
                let Ok(probes) = this.read_with(cx, |app, _| {
                    app.tabs
                        .iter()
                        .filter_map(Tab::doc)
                        .filter_map(Probe::new)
                        .collect::<Vec<_>>()
                }) else {
                    break;
                };
                let checks = cx
                    .background_spawn(async move {
                        probes
                            .into_iter()
                            .filter(|p| !(p.warning && p.dirty) && p.changed())
                            .map(|p| {
                                let result =
                                    document::read_as(&p.path, None, p.saved.format().fallback());
                                (p, result)
                            })
                            .collect::<Vec<_>>()
                    })
                    .await;
                if checks.is_empty() {
                    continue;
                }
                if this
                    .update_in(cx, |app, window, cx| {
                        for (probe, result) in checks {
                            app.finish_reload(probe, result, false, window, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// Close a text editor without keeping its changes. Other editors still
    /// ask, because their changes cannot be recovered.
    pub(super) fn revert_and_close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self.active;
        let model = self.model_index(ix);
        if self.sibling_view(ix).is_some()
            && let Some(doc) = model.and_then(|model| self.tabs[model].doc())
            && doc.dirty()
        {
            // The other view goes back to the saved text too.
            self.reload_encoded(model.unwrap(), doc.saved.clone(), w, cx);
        }
        match self.tabs.get(ix) {
            Some(Tab::Doc(_) | Tab::Linked(_)) if !self.detached_tab(ix) => self.remove(ix, w, cx),
            Some(_) => self.close(ix, w, cx),
            None => {}
        }
    }

    pub(super) fn revert(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Tab::Search(page)) = self.tabs.get(self.active) {
            self.revert_search_file(page, window, cx);
            return;
        }
        if let Some(Tab::Virtual(doc)) = self.tabs.get(self.active) {
            self.revert_virtual(doc, window, cx);
            return;
        }
        let Some(probe) = self
            .tabs
            .get(self.active)
            .and_then(Tab::doc)
            .and_then(Probe::new)
        else {
            return;
        };
        let prompt = probe.dirty.then(|| {
            window.prompt(
                PromptLevel::Warning,
                &format!("Revert {} to the version on disk?", name(&probe.path)),
                Some("Your unsaved changes will be discarded."),
                &["Cancel", "Revert"],
                cx,
            )
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Some(prompt) = prompt
                && !matches!(prompt.await, Ok(1))
            {
                return;
            }
            let fallback = probe.saved.format().fallback();
            let path = probe.path.clone();
            let result = cx
                .background_spawn(async move { document::read_as(&path, None, fallback) })
                .await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.finish_reload(probe, result, true, w, cx)
            });
        })
        .detach();
    }

    fn finish_reload(
        &mut self,
        probe: Probe,
        result: anyhow::Result<FileContents>,
        explicit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.index(&probe.path) else {
            return;
        };
        let active = self.active == ix && self.tabs[ix].pane().is_none();
        let Some(doc) = self.tabs[ix].doc_mut() else {
            return;
        };
        if !probe.current(doc)
            || doc.editor.read(cx).is_composing()
            || doc.editor.read(cx).value() != doc.text
        {
            return;
        }
        let mut saved = match result {
            Ok(saved) => saved,
            Err(err) => {
                self.coverage
                    .invalidate(&probe.path, self.host.as_ref(), cx);
                let gone = !explicit && !doc.dirty() && !probe.path.exists();
                if gone
                    && self
                        .settings
                        .at(Some(&probe.path), "workbench.editor.closeOnFileDelete", "")
                        == true
                {
                    self.close_deleted(&probe.path, window, cx);
                    return;
                }
                if !doc.disk_warning || explicit {
                    doc.disk_warning = true;
                    let title = doc.title.clone();
                    self.message("warn", format!("{title} could not be reloaded. {err}"), cx);
                }
                return;
            }
        };
        if !saved.text.contains('\n') {
            saved.crlf = if doc.saved.same_bytes(&saved) {
                doc.saved.crlf
            } else {
                self.settings
                    .default_crlf(doc.path.as_deref(), doc.language())
            };
        }
        if !explicit && doc.saved.same_bytes(&saved) {
            doc.saved = saved;
            doc.disk_warning = false;
            return;
        }
        if !explicit && doc.dirty() {
            doc.disk_warning = true;
            let title = doc.title.clone();
            self.message("warn", format!("{title} changed on disk. Use Save As to keep your edits or Revert File to reload."), cx);
            return;
        }
        self.coverage
            .invalidate(&probe.path, self.host.as_ref(), cx);
        let (anchor, position) = doc.selection;
        doc.eol_history = Default::default();
        doc.output_encoding = None;
        doc.crlf = saved.crlf;
        doc.saved = saved;
        doc.disk_warning = false;
        let text = doc.saved.text.clone();
        if doc.text != text {
            doc.snippet = None;
            doc.editor
                .update(cx, |state, cx| state.replace_all(text, window, cx));
            super::multi_cursor::set(&doc.editor, (anchor, position), &doc.secondary, cx);
            self.changed(ix, window, cx);
        } else {
            // A BOM or newline-only change still needs a new host snapshot.
            self.version += 1;
            doc.version = self.version;
            if let Some(host) = &self.host {
                host.send(doc.snapshot(active));
            }
            self.sync_linked(window, cx);
            self.sync_diagnostics(cx);
            self.title(window);
            cx.notify();
        }
        self.refresh_git(cx);
    }
}
