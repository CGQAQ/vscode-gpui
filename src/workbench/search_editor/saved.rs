//! A `.code-search` file: the search in its first lines and then the text of
//! the results.
use super::*;
use anyhow::{Context as _, Result, ensure};

impl Editor {
    /// What the file of this search contains.
    fn contents(&self, cx: &gpui::App) -> String {
        format::header(&self.search.settings(cx)) + &self.doc.text
    }
}

/// What a file on disk searches for and shows.
fn load(path: &Path) -> Result<(Query, String, document::FileContents)> {
    let disk = document::read(path)?;
    let (mut query, text) = format::parse(&disk.text)?;
    query.editor.as_mut().unwrap().path = Some(path.to_owned());
    Ok((query, text, disk))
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
    // question is open. Never act on another version or a recycled slot.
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
        let (query, text, disk) = load(path)?;
        let mut page = self.new_search_page(query, text, w, cx);
        page.saved = Some(disk);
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
        let contents = page.contents(cx);
        let previous = page.saved.as_ref().cloned().unwrap_or_default();
        // Use the same atomic no-clobber and byte-for-byte conflict checks
        // as text documents. No tab state changes until persistence succeeds.
        let saved = document::save(&path, &contents, &previous, renamed)?;
        let Tab::Search(page) = &mut self.tabs[ix] else {
            unreachable!()
        };
        page.saved = Some(saved);
        page.search.editor.as_mut().unwrap().path = Some(path.clone());
        page.title = title("", Some(&path));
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
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Tab::Search(page)) = self.tabs.get(ix) {
            let target = host::SaveTarget::Search { id: page.id() };
            self.prompt_workspace_save(target, saving::Reason::Manual, w, cx);
        }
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
            w.ask(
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
            let _ = this.update_here(cx, |app, w, cx| {
                let Some(ix) = app.pending_search(id, generation) else {
                    return;
                };
                match load(&path) {
                    Ok((query, text, disk)) => {
                        let Tab::Search(page) = &mut app.tabs[ix] else {
                            return;
                        };
                        page.search.cancel();
                        page.show(query, None, w, cx);
                        page.saved = Some(disk);
                        app.show_results(id, text, vec![], w, cx);
                        if let Some(page) = app.search_editor_mut(id) {
                            page.dirty = false;
                        }
                        app.title(w);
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
