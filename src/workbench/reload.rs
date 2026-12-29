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
    unwritten: bool,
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
            unwritten: doc.unwritten,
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
        if self.unwritten && stamp.is_none() {
            return false;
        }
        self.warning || stamp.is_none() || self.saved.stamp != stamp
    }
}

fn is_gone(path: &Path, error: &anyhow::Error) -> bool {
    if crate::remote::is(path) {
        let error = error.downcast_ref::<std::io::Error>();
        return error.is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound);
    }
    !path.exists()
}

impl Workbench {
    /// Compare an open file of another computer with what is there now.
    pub(super) fn look_again_there(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let path = path.to_owned();
        cx.spawn_in(w, async move |this, cx| {
            // The change may be our own.
            while let Ok(Some(save)) = this.read_with(cx, |app, _| app.save_of(&path)) {
                let _ = save.recv().await;
            }
            let probe = this.read_with(cx, |app, _| {
                let doc = app.index(&path).and_then(|ix| app.tabs[ix].doc());
                doc.and_then(Probe::new)
            });
            let Ok(Some(probe)) = probe else {
                return;
            };
            if probe.warning && probe.dirty {
                return;
            }
            let seen = probe.saved.stamp.filter(|_| !probe.warning);
            let mut file = crate::disk::newer(path.clone(), seen).await;
            // The answer also says who may change the file.
            let _ = this.update(cx, |app, cx| {
                if let Some(ix) = app.index(&path) {
                    app.refresh_readonly(ix, cx);
                }
            });
            if file.as_ref().is_some_and(crate::disk::Loaded::is_gone) {
                // Some programs delete a file and write it again.
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                file = crate::disk::newer(path.clone(), seen).await;
            }
            let Some(file) = file else {
                return;
            };
            if probe.unwritten && file.is_gone() {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                // A save finds out by itself what is there.
                if app.save_of(&path).is_some() {
                    return;
                }
                let fallback = probe.saved.format().fallback();
                let read = crate::disk::with(file, || document::read_as(&path, None, fallback));
                app.finish_reload(probe, read, false, w, cx);
            });
        })
        .detach();
    }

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
                let Ok((probes, books, is_behind, is_stale)) = this.read_with(cx, |app, cx| {
                    let docs = app.tabs.iter().filter_map(Tab::doc);
                    let probes = docs
                        .filter_map(Probe::new)
                        .filter(|probe| !crate::remote::is(&probe.path));
                    (
                        probes.collect::<Vec<_>>(),
                        app.watched_notebooks(),
                        app.has_notebooks_behind(cx),
                        app.folder_changes.stale && !app.folder_changes.pending,
                    )
                }) else {
                    break;
                };
                let (checks, books) = cx
                    .background_spawn(async move {
                        let books: Vec<_> = books.into_iter().filter_map(|b| b.look()).collect();
                        let checks = probes
                            .into_iter()
                            .filter(|p| !(p.warning && p.dirty) && p.changed())
                            .map(|p| {
                                let result = p.saved.read_again(&p.path);
                                (p, result)
                            })
                            .collect::<Vec<_>>();
                        (checks, books)
                    })
                    .await;
                if checks.is_empty() && books.is_empty() && !is_behind && !is_stale {
                    continue;
                }
                if this
                    .update_here(cx, |app, window, cx| {
                        for (probe, result) in checks {
                            app.finish_reload(probe, result, false, window, cx);
                        }
                        app.notebooks_changed(books);
                        app.follow_notebooks(cx);
                        if is_stale {
                            app.follow_workspace_file(window, cx);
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
        let ix = self.groups.text_tab(self.active);
        let model = self.model_index(ix);
        if self.sibling_view(ix).is_some()
            && let Some(doc) = model.and_then(|model| self.tabs[model].doc())
            && doc.dirty()
        {
            // The other view goes back to the saved text too.
            self.reload_encoded(model.unwrap(), doc.saved.clone(), w, cx);
        }
        match self.tabs.get(ix) {
            Some(Tab::Doc(_) | Tab::Linked(_)) => self.remove(ix, w, cx),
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
        let tabs = match self.active_multi_diff() {
            Some(page) => self.unsaved_listed(page),
            None => vec![self.active],
        };
        self.revert_tabs(tabs, window, cx);
    }

    /// The files of these tabs, each once, and how many have changes.
    fn reverted(&self, tabs: &[usize]) -> (Vec<Probe>, usize) {
        let models: std::collections::BTreeSet<_> = (tabs.iter())
            .filter_map(|ix| self.model_index(self.groups.text_tab(*ix)))
            .collect();
        let probes: Vec<_> = (models.into_iter())
            .filter_map(|ix| self.tabs[ix].doc().and_then(Probe::new))
            .collect();
        let dirty = probes.iter().filter(|probe| probe.dirty).count();
        (probes, dirty)
    }

    /// Bring files back to what is on disk. Unsaved changes are lost, so this
    /// asks first.
    pub(super) fn revert_tabs(
        &self,
        tabs: Vec<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (probes, _) = self.reverted(&tabs);
        let (books, mut names) = self.reverted_notebooks(&tabs);
        let texts = probes.iter().filter(|probe| probe.dirty);
        names.extend(texts.map(|probe| name(&probe.path)));
        let dirty = names.len();
        let title = match &names[..] {
            [] => String::new(),
            [name] => format!("Revert {name} to the version on disk?"),
            _ => format!("Revert {dirty} files to the versions on disk?"),
        };
        let prompt = (dirty > 0).then(|| {
            window.ask(
                PromptLevel::Warning,
                &title,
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
            let _ = this.update_here(cx, |app, w, cx| {
                app.read_again(probes, w, cx);
                app.revert_notebooks(books);
            });
        })
        .detach();
    }

    /// The same without a question, when the user has already answered one.
    pub(super) fn revert_now(&self, tabs: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let (probes, _) = self.reverted(&tabs);
        self.read_again(probes, window, cx);
        self.revert_notebooks(self.reverted_notebooks(&tabs).0);
    }

    fn read_again(&self, probes: Vec<Probe>, window: &mut Window, cx: &mut Context<Self>) {
        for probe in probes {
            cx.spawn_in(window, async move |this, cx| {
                let (path, saved) = (probe.path.clone(), probe.saved.clone());
                let result = cx
                    .background_spawn(async move { saved.read_again(&path) })
                    .await;
                let _ = this.update_here(cx, |app, w, cx| {
                    app.finish_reload(probe, result, true, w, cx)
                });
            })
            .detach();
        }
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
                let gone = !explicit && !doc.dirty() && is_gone(&probe.path, &err);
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
        // Somebody else made the file.
        doc.unwritten = false;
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
            self.warn_newer(ix, cx);
            return;
        }
        self.coverage
            .invalidate(&probe.path, self.host.as_ref(), cx);
        doc.eol_history = Default::default();
        doc.output_encoding = None;
        doc.crlf = saved.crlf;
        doc.saved = saved;
        doc.disk_warning = false;
        let text = doc.saved.text.clone();
        if doc.text != text {
            doc.snippet = None;
            self.edit_for_extension(ix, &text, &[], None, window, cx);
            self.changed(ix, window, cx);
        } else {
            // A BOM or newline-only change still needs a new host snapshot.
            doc.version += 1;
            self.version = self.version.max(doc.version);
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
