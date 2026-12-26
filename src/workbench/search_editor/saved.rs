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

/// What a save writes, and where.
pub(super) struct Plan {
    pub path: PathBuf,
    pub renamed: bool,
    pub contents: String,
    pub previous: document::FileContents,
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

    /// Nothing if the file is as it should be.
    pub(super) fn plan_search(
        &self,
        ix: usize,
        destination: Option<PathBuf>,
        cx: &gpui::App,
    ) -> Result<Option<Plan>> {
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
        Ok((renamed || page.dirty).then(|| Plan {
            path,
            renamed,
            contents: page.contents(cx),
            previous: page.saved(),
        }))
    }

    pub(in crate::workbench) fn save_search_file(
        &mut self,
        ix: usize,
        destination: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let Some(plan) = self.plan_search(ix, destination, cx)? else {
            return Ok(());
        };
        // Use the same atomic no-clobber and byte-for-byte conflict checks
        // as text documents. No tab state changes until persistence succeeds.
        let saved = document::save(&plan.path, &plan.contents, &plan.previous, plan.renamed);
        self.search_saved(ix, plan, saved, w, cx)
    }

    pub(super) fn search_saved(
        &mut self,
        ix: usize,
        plan: Plan,
        saved: Result<document::FileContents>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let Some(Tab::Search(page)) = self.tabs.get_mut(ix) else {
            anyhow::bail!("No Search Editor selected")
        };
        page.stuck = saved.is_err();
        page.saved = Some(saved?);
        let path = plan.path;
        if plan.renamed || page.path() == Some(&*path) {
            page.search.editor.as_mut().unwrap().path = Some(path.clone());
            page.title = title("", Some(&path));
        }
        // The user can go on while another computer writes.
        page.dirty = page.contents(cx) != plan.contents;
        if plan.renamed {
            self.record_recent(recent::Entry::File(path), cx);
        }
        self.keep_preview(ix, cx);
        self.title(w);
        cx.notify();
        Ok(())
    }

    /// The file has another name now.
    pub(in crate::workbench) fn move_search(&mut self, ix: usize, path: PathBuf) {
        if let Some(Tab::Search(page)) = self.tabs.get_mut(ix) {
            page.title = title("", Some(&path));
            page.search.editor.as_mut().unwrap().path = Some(path);
        }
    }

    /// The Auto Save mode of a search. Only the user makes new files.
    fn auto_mode_of_search(&self, page: &Editor) -> &str {
        match page.path() {
            Some(path) if !page.stuck => self.auto_mode_at(Some(path), LANGUAGE),
            _ => "off",
        }
    }

    /// A window that goes does not wait for the delay.
    pub(in crate::workbench) fn save_searches(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for ix in 0..self.tabs.len() {
            if let Tab::Search(page) = &self.tabs[ix]
                && page.dirty
                && self.auto_mode_of_search(page) != "off"
            {
                self.request_save(ix, saving::Reason::Delay, w, cx);
            }
        }
    }

    /// Auto Save writes a search that has a file.
    pub(in crate::workbench) fn auto_save_search(
        &mut self,
        ix: usize,
        reason: saving::Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use saving::Reason::{Blur, Delay, Window};
        let Some(Tab::Search(page)) = self.tabs.get(ix) else {
            return;
        };
        if !page.dirty {
            return;
        }
        let (id, version) = (page.id(), page.doc.version);
        match (reason, self.auto_mode_of_search(page)) {
            // A field of this search is no other editor.
            (Blur, "onFocusChange") if page.focused(w, cx) => {}
            (Blur, "onFocusChange") | (Window, "onWindowChange" | "onFocusChange") => {
                self.request_save(ix, reason, w, cx);
            }
            (Delay, "afterDelay") => {
                let delay = self.auto_save_delay_at(page.path(), LANGUAGE);
                cx.spawn_in(w, async move |this, cx| {
                    let delay = std::time::Duration::from_millis(delay);
                    cx.background_executor().timer(delay).await;
                    let _ = this.update_here(cx, |app, w, cx| {
                        let ix = app.tabs.iter().position(|tab| {
                            matches!(tab, Tab::Search(page)
                                if page.id() == id && page.dirty && page.doc.version == version)
                        });
                        if let Some(ix) = ix {
                            app.request_save(ix, reason, w, cx);
                        }
                    });
                })
                .detach();
            }
            _ => {}
        }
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
                app.read_search_again((id, generation), &path, w, cx);
            });
        })
        .detach();
    }

    fn read_search_again(
        &mut self,
        (id, generation): (u64, u64),
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (later, limit) = (path.to_owned(), self.most_bytes(path));
        if self.loads_then(path, limit, w, cx, move |app, w, cx| {
            app.read_search_again((id, generation), &later, w, cx);
        }) {
            return;
        }
        let Some(ix) = self.pending_search(id, generation) else {
            return;
        };
        match load(path) {
            Ok((query, text, disk)) => {
                let Tab::Search(page) = &mut self.tabs[ix] else {
                    return;
                };
                page.search.cancel();
                page.show(query, None, w, cx);
                page.saved = Some(disk);
                page.stuck = false;
                self.show_results(id, text, vec![], w, cx);
                if let Some(page) = self.search_editor_mut(id) {
                    page.dirty = false;
                }
                self.title(w);
                self.sync_tabs();
                cx.notify();
            }
            Err(e) => self.message("error", format!("Could not revert the search. {e}"), cx),
        }
    }
}
