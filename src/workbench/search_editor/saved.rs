//! A .code-search file owns a disk snapshot, independent of the source
//! documents. Its contents are never published as an editable text document.
use super::*;
use anyhow::{Context as _, Result, ensure};

impl Editor {
    fn load(path: &Path, w: &mut Window, cx: &mut Context<Workbench>) -> Result<Self> {
        let disk = document::read(path)?;
        let (mut query, rows) = format::parse(&disk.text)?;
        query.editor.as_mut().unwrap().path = Some(path.to_owned());
        let mut page = Self::new(query, w, cx);
        page.rows = rows;
        page.saved = Some(disk);
        page.snapshot = true;
        page.search.filters |= page.options().only_open || page.options().ignore_excludes;
        Ok(page)
    }

    fn serialize(&self, project: &workspace::Project, cx: &gpui::App) -> Result<String> {
        if self.snapshot {
            return Ok(self.saved.as_ref().unwrap().text.to_string());
        }
        ensure!(
            !self.search.searching,
            "Wait for the search to finish before saving."
        );
        ensure!(
            !self.cancelled && self.search.error.is_none(),
            "Run the search successfully before saving."
        );
        format::serialize(
            &self.search.settings(cx),
            &self.search.matches,
            &self.lines,
            project,
            self.search.truncated,
        )
    }
}

impl Workbench {
    pub(in crate::workbench) fn search_file_index(&self, path: &Path) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| matches!(tab,Tab::Search(page) if page.path()==Some(path)))
    }

    pub(super) fn search_editor_index(&self, id: u64) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| matches!(tab,Tab::Search(page) if page.id()==id))
    }

    // A tab can move, close, revert or start a different search while a
    // system dialog is open. Never act on another version or a recycled slot.
    fn pending_search(&self, id: u64, generation: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| {
            matches!(tab, Tab::Search(page)
            if page.id()==id && page.search.generation==generation)
        })
    }

    pub(in crate::workbench) fn add_search_file(
        &mut self,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<usize> {
        ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("code-search")),
            "Select a .code-search file"
        );
        ensure!(
            self.search_file_index(path).is_none(),
            "The search file is already open"
        );
        let page = Editor::load(path, w, cx)?;
        self.tabs.push(Tab::Search(Box::new(page)));
        Ok(self.tabs.len() - 1)
    }

    pub(in crate::workbench) fn save_search_file(
        &mut self,
        ix: usize,
        destination: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let Some(Tab::Search(page)) = self.tabs.get(ix) else {
            anyhow::bail!("No Search Editor selected")
        };
        let explicit_destination = destination.is_some();
        let mut target = destination
            .or_else(|| page.path().map(Path::to_owned))
            .context("Choose a search file first")?;
        if target.extension().is_none() {
            target.set_extension("code-search");
        }
        ensure!(
            target
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("code-search")),
            "Save this search with a .code-search extension"
        );
        let parent =
            workspace::canonicalize(target.parent().context("Missing destination folder")?)?;
        let path = parent.join(target.file_name().context("Missing file name")?);
        let renamed = page.path() != Some(&path);
        ensure!(
            explicit_destination || !renamed,
            "The search folder moved. Choose Save As."
        );
        ensure!(
            self.search_file_index(&path)
                .is_none_or(|other| other == ix)
                && self.index(&path).is_none()
                && self.notebook_index(&path).is_none(),
            "The destination is open in another tab"
        );
        if !renamed && !page.dirty {
            return Ok(());
        }
        let contents = page.serialize(&self.workspace.project, cx)?;
        let previous = page.saved.as_ref().cloned().unwrap_or_default();
        // Use the same atomic no-clobber and byte-for-byte conflict checks
        // as text documents. No tab state changes until persistence succeeds.
        let saved = document::save(&path, &contents, &previous, renamed)?;
        let Tab::Search(page) = &mut self.tabs[ix] else {
            unreachable!()
        };
        page.saved = Some(saved);
        page.search.editor.as_mut().unwrap().path = Some(path.clone());
        page.title = name(&path);
        page.search.generation += 1;
        page.dirty = false;
        if renamed {
            self.record_recent(recent::Entry::File(path), cx);
        }
        self.keep_preview(ix, cx);
        self.title(w);
        cx.notify();
        Ok(())
    }

    pub(in crate::workbench) fn prompt_search_file(
        &self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Search(page)) = self.tabs.get(ix) else {
            return;
        };
        let (id, generation) = (page.id(), page.search.generation);
        let root = page
            .path()
            .and_then(Path::parent)
            .unwrap_or(&self.workspace.root);
        let title = if page.path().is_some() {
            &page.title
        } else {
            "Search.code-search"
        };
        let prompt = cx.prompt_for_new_path(root, Some(title));
        cx.spawn_in(w, async move |this, cx| {
            let Ok(Ok(Some(path))) = prompt.await else {
                return;
            };
            let _ = this.update_in(cx, |app, w, cx| {
                let Some(ix) = app.pending_search(id, generation) else {
                    app.message("warn", "The search changed. Choose Save As again.", cx);
                    return;
                };
                if let Err(e) = app.save_search_file(ix, Some(path), w, cx) {
                    app.message("error", e.to_string(), cx);
                }
            });
        })
        .detach();
    }

    pub(in crate::workbench) fn close_search_file(
        &self,
        page: &Editor,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (id, generation) = (page.id(), page.search.generation);
        let prompt = w.prompt(
            PromptLevel::Warning,
            &format!("Save changes to {}?", page.title),
            Some("Your changes to this search will be lost if you don't save them."),
            &["Save", "Cancel", "Don't Save"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let answer = prompt.await;
            let _ = this.update_in(cx, |app, w, cx| {
                let Some(ix) = app.pending_search(id, generation) else {
                    return;
                };
                match answer {
                    Ok(0) => app.request_save(ix, saving::Reason::Close, w, cx),
                    Ok(2) => app.remove(ix, w, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    pub(in crate::workbench) fn revert_search_file(
        &self,
        page: &Editor,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = page.path().map(Path::to_owned) else {
            return;
        };
        let (id, generation) = (page.id(), page.search.generation);
        let ask = page.dirty.then(|| {
            w.prompt(
                PromptLevel::Warning,
                &format!("Revert {} to the version on disk?", page.title),
                Some("Your unsaved changes will be discarded."),
                &["Cancel", "Revert"],
                cx,
            )
        });
        cx.spawn_in(w, async move |this, cx| {
            if let Some(ask) = ask
                && !matches!(ask.await, Ok(1))
            {
                return;
            }
            let _ = this.update_in(cx, |app, w, cx| {
                let Some(ix) = app.pending_search(id, generation) else {
                    return;
                };
                match Editor::load(&path, w, cx) {
                    Ok(reloaded) => {
                        app.tabs[ix] = Tab::Search(Box::new(reloaded));
                        if app.active == ix {
                            app.focus_editor(w, cx);
                        }
                        app.sync_tabs();
                        cx.notify();
                    }
                    Err(e) => app.message("error", format!("Could not revert the search. {e}"), cx),
                }
            });
        })
        .detach();
    }
}
