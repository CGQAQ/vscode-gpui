//! Auto Save for what has no document of its own here: notebooks and the
//! documents of extensions.
use super::*;

/// How long something may take that keeps a window from closing.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct Pages {
    timers: BTreeMap<String, Task<()>>,
    /// The changes that each of them had at the last look.
    seen: BTreeMap<String, u64>,
    /// The tab with the keyboard.
    front: Option<String>,
    /// Notebooks that nobody asked to save.
    quiet: BTreeSet<String>,
    /// Notebooks that could not be saved. The user has to do that first.
    stuck: BTreeSet<String>,
}

impl Pages {
    /// Look at everything again, because the settings are new.
    pub(super) fn forget(&mut self) {
        self.timers.clear();
        self.seen.clear();
    }

    fn keep_only(&mut self, ids: &BTreeSet<&str>) {
        let known = |id: &String| ids.contains(id.as_str());
        self.timers.retain(|id, _| known(id));
        self.seen.retain(|id, _| known(id));
        self.stuck.retain(known);
    }
}

/// Something with changes that can go into its file.
struct Page {
    id: String,
    changes: u64,
    path: Option<PathBuf>,
}

impl Workbench {
    fn unsaved_page(&self, ix: usize) -> Option<Page> {
        let tab = self.tabs.get(ix)?;
        if let Tab::Notebook(book) = tab {
            return Some(Page {
                id: book.id.clone(),
                changes: book.changes()?,
                path: book.path.clone(),
            });
        }
        let editor = tab.binary().filter(|editor| editor.dirty)?;
        // Several pages can show one document.
        let first = !editor.is_untitled() && self.own_index(ix) == Some(ix);
        first.then(|| Page {
            id: editor.pane.id.clone(),
            changes: editor.revision,
            path: editor.file().map(Path::to_owned),
        })
    }

    fn unsaved_pages(&self) -> Vec<(usize, Page)> {
        let pages = (0..self.tabs.len()).filter_map(|ix| Some((ix, self.unsaved_page(ix)?)));
        pages.collect()
    }

    pub(super) fn is_page(&self, ix: usize) -> bool {
        self.unsaved_page(ix).is_some()
    }

    /// The tab that is left when the keyboard goes elsewhere. Editors of text
    /// tell that themselves.
    fn front_page(&self, w: &Window, cx: &gpui::App) -> Option<String> {
        let tab = self.tabs.get(self.active)?;
        let group = self.groups.group_of(self.active)?;
        let held = match tab {
            Tab::Custom(_) => true,
            Tab::Notebook(_) if self.groups.window_of(group) == groups::MAIN => {
                let state = self.notebook_state(w, cx);
                state.is_some_and(|s| s.list || s.text || s.in_box || s.in_output)
            }
            Tab::Notebook(_) => true,
            _ => false,
        };
        held.then(|| tab.tab_id())
    }

    /// Notice new changes, and whether the user has left an editor.
    pub(in crate::workbench) fn sync_page_saves(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let front = self.front_page(w, cx);
        if front != self.saves.pages.front && !view::popup_menu::is_open(w, cx) {
            let left = std::mem::replace(&mut self.saves.pages.front, front);
            if let Some(id) = left {
                cx.defer_here(w, move |app, w, cx| app.left_page(&id, w, cx));
            }
        }
        let pages = self.unsaved_pages();
        let ids = pages.iter().map(|(_, page)| page.id.as_str()).collect();
        self.saves.pages.keep_only(&ids);
        for (ix, page) in pages {
            let before = self.saves.pages.seen.insert(page.id, page.changes);
            if before != Some(page.changes) {
                self.auto_save_page(ix, Reason::Delay, cx);
            }
        }
    }

    /// What was unsaved before counts for new settings too.
    pub(super) fn save_with_new_settings(
        &mut self,
        ix: usize,
        reason: Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.tabs[ix].doc().and_then(|doc| doc.path.as_ref());
        if path.is_some_and(|path| self.saves.pending.contains_key(path)) {
            return;
        }
        if self.is_page(ix) {
            self.auto_save_page(ix, reason, cx);
        } else {
            self.auto_save(ix, reason, w, cx);
        }
    }

    fn left_page(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self.tabs.iter().position(|tab| tab.tab_id() == id);
        match ix.and_then(|ix| self.own_index(ix)) {
            Some(ix) if self.is_page(ix) => self.auto_save_page(ix, Reason::Blur, cx),
            Some(ix) => self.auto_save(ix, Reason::Blur, w, cx),
            None => {}
        }
    }

    pub(super) fn auto_save_page(&mut self, ix: usize, reason: Reason, cx: &mut Context<Self>) {
        let Some(page) = self.unsaved_page(ix) else {
            return;
        };
        let path = page.path.as_deref();
        match (reason, self.auto_mode_at(path, "")) {
            (Reason::Blur, "onFocusChange")
            | (Reason::Window, "onWindowChange" | "onFocusChange") => {
                self.save_page(ix, page, reason, cx);
            }
            (Reason::Delay, "afterDelay") => {
                let delay = self.auto_save_delay_at(path, "");
                self.save_page_later(page.id, reason, delay, cx);
            }
            _ => {}
        }
    }

    /// Changes start the time again.
    fn save_page_later(&mut self, id: String, reason: Reason, delay: u64, cx: &mut Context<Self>) {
        let key = id.clone();
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(delay))
                .await;
            let _ = this.update(cx, |app, cx| {
                let found = app.unsaved_pages().into_iter();
                if let Some((ix, page)) = found.into_iter().find(|(_, page)| page.id == id) {
                    app.save_page(ix, page, reason, cx);
                }
            });
        });
        self.saves.pages.timers.insert(key, timer);
    }

    fn save_page(&mut self, ix: usize, page: Page, reason: Reason, cx: &mut Context<Self>) {
        self.saves.pages.timers.remove(&page.id);
        if self.saves.pages.stuck.contains(&page.id) {
            return;
        }
        let path = page.path.as_deref();
        let busy = matches!(&self.tabs[ix], Tab::Notebook(book) if book.is_busy(cx));
        if busy || self.waits_for_errors(path, "") {
            let delay = self.auto_save_delay_at(path, "").max(100);
            return self.save_page_later(page.id, reason, delay, cx);
        }
        if let Tab::Notebook(_) = &self.tabs[ix] {
            self.saves.pages.quiet.insert(page.id);
            if let Err(error) = self.write_notebook(ix, reason, false) {
                self.message("error", format!("{error:#}"), cx);
            }
        } else {
            self.binary_action(ix, "save", false);
        }
    }

    /// The host has saved a notebook, or could not. Returns whether the user
    /// has asked for that.
    pub(in crate::workbench) fn page_saved(&mut self, id: &str, ok: bool) -> bool {
        let pages = &mut self.saves.pages;
        if ok {
            pages.stuck.remove(id);
        } else {
            pages.stuck.insert(id.to_owned());
        }
        !pages.quiet.remove(id)
    }

    /// Those that Auto Save writes before a window goes, with a name for each.
    pub(super) fn leaving_pages(&self) -> Vec<(usize, PathBuf, u64)> {
        let pages = self.unsaved_pages().into_iter();
        let wanted = pages.filter(|(_, page)| {
            let path = page.path.as_deref();
            self.auto_mode_at(path, "") != "off"
                && !self.waits_for_errors(path, "")
                && !self.saves.pages.stuck.contains(&page.id)
        });
        wanted
            .map(|(ix, page)| (ix, PathBuf::from(page.id), page.changes))
            .collect()
    }

    /// Save these now. The task ends when all of them are done.
    pub(super) fn save_leaving_pages(
        &mut self,
        pages: Vec<(usize, PathBuf, u64)>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let mut ids = BTreeSet::new();
        for (ix, _, _) in pages {
            if let Some(page) = self.unsaved_page(ix) {
                ids.insert(page.id.clone());
                self.save_page(ix, page, Reason::Delay, cx);
            }
        }
        cx.spawn(async move |this, cx| {
            let start = std::time::Instant::now();
            while !ids.is_empty() && start.elapsed() < PATIENCE {
                cx.background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
                let left = this.update(cx, |app, _| {
                    let pages = app.unsaved_pages();
                    let waits = |page: &Page| !app.saves.pages.stuck.contains(&page.id);
                    let pages = pages.into_iter().map(|(_, page)| page).filter(waits);
                    pages.map(|page| page.id).collect::<BTreeSet<_>>()
                });
                let Ok(left) = left else { return };
                ids.retain(|id| left.contains(id));
            }
        })
    }

    /// The mode of Auto Save for an unsaved page, and whether its delay is short.
    pub(super) fn page_mode(&self, ix: usize) -> Option<(&str, bool)> {
        let page = self.unsaved_page(ix)?;
        let path = page.path.as_deref();
        if self.waits_for_errors(path, "") || self.saves.pages.stuck.contains(&page.id) {
            return None;
        }
        Some((
            self.auto_mode_at(path, ""),
            self.auto_save_delay_at(path, "") <= 1000,
        ))
    }
}
