//! Files that open as notebooks. A page keeps their place until an extension
//! has read them.
use super::*;
use unopened::Why;

impl Notebook {
    /// Whether another preview may take the place of this one.
    pub fn can_give_way(&self) -> bool {
        !self.dirty
            && !self.is_interactive()
            && self.saving.is_none()
            && !self.cells.iter().any(|cell| cell.running)
    }
}

impl Tab {
    /// The file that brings a notebook back, also while an extension reads it.
    pub(in crate::workbench) fn notebook_path(&self) -> Option<&Path> {
        match self {
            Self::Notebook(book) => book.page(),
            Self::Unopened(page) if matches!(page.why, Why::Notebook(_)) => Some(&page.path),
            _ => None,
        }
    }
}

impl Workbench {
    /// Whether a notebook of the last session can open again. Otherwise its
    /// text does.
    pub(in crate::workbench) fn can_restore_notebook(&self, path: &Path) -> bool {
        let is_jupyter = path
            .extension()
            .is_some_and(|end| end.eq_ignore_ascii_case("ipynb"));
        let reads = self.is_trusted()
            && !self.disable_extensions
            && (!is_jupyter || self.builtin_languages().notebooks);
        reads
            && !session::is_kept_notebook(path)
            && self.unopened_index(path).is_none()
            && (crate::remote::is(path) || path.is_file())
            && workspace::canonicalize(path).is_ok_and(|real| real == path)
    }

    /// Start the extension host for something that a notebook extension does.
    pub(in crate::workbench) fn start_notebooks_with(
        &mut self,
        event: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.unopened.first = Some(event);
        if !self.start_host(w, cx) {
            self.unopened.first = None;
        }
    }

    /// The user chose the notebook or the text of a file. It takes the place
    /// of the other one.
    pub(in crate::workbench) fn switch_notebook(
        &mut self,
        path: &Path,
        notebook: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let find = |app: &Self, notebook: bool| {
            if notebook {
                app.notebook_index(path)
            } else {
                app.index(path)
            }
        };
        if let Some(ix) = find(self, notebook) {
            return self.activate(ix, w, cx);
        }
        let old = find(self, !notebook).filter(|&ix| self.sibling_view(ix).is_none());
        // Other editors of a notebook stay as they are.
        let one = find(self, !notebook)
            .filter(|&ix| old.is_none() && !notebook && self.own_index(self.active) == Some(ix))
            .map(|_| self.tabs[self.active].tab_id());
        if let Some(ix) = old {
            if self.tabs[ix].dirty() {
                let text = format!("Save {} before you open it in another editor.", name(path));
                return self.message("warn", text, cx);
            }
            self.activate(ix, w, cx);
        }
        if notebook {
            let kept = host::Placement {
                preview: Some(false),
                ..Default::default()
            };
            self.open_as_notebook(path.to_owned(), kept, w, cx);
        } else {
            self.open_notebook_text(path, w, cx);
        }
        if old.is_some()
            && let Some(ix) = find(self, !notebook)
        {
            let next = self.discard_tab(ix, w, cx);
            self.activate(next, w, cx);
        } else if let Some(ix) = one.and_then(|id| self.tabs.iter().position(|t| t.tab_id() == id))
        {
            let next = self.discard_tab(ix, w, cx);
            self.activate(next, w, cx);
        }
    }

    /// Whether the file opens as a notebook without being asked to.
    pub(in crate::workbench) fn is_notebook_file(&self, path: &Path) -> bool {
        let ends = |end| {
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case(end))
        };
        ends("ipynb")
            && self.builtin_languages().notebooks
            && crate::disk::metadata(path).is_ok_and(|meta| meta.file)
    }

    /// Whether a page waits for the extension that reads notebooks.
    pub(in crate::workbench) fn awaits_notebooks(&self) -> bool {
        let waits = |tab: &Tab| matches!(tab, Tab::Unopened(page) if matches!(page.why, Why::Notebook(None)));
        self.tabs.iter().any(waits)
    }

    pub(in crate::workbench) fn open_as_notebook(
        &mut self,
        path: PathBuf,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let ix = self.show_unopened(path.clone(), Why::Notebook(None), placement, w, cx);
        if self.host.is_some() {
            self.ask_for_notebook(&path, cx);
        } else if !self.start_host(w, cx) {
            let error = "The extension host did not start.".into();
            self.notebook_failed(&path, error, cx);
        }
        ix
    }

    pub(super) fn ask_for_notebook(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.is_trusted() {
            // No extension answers there.
            let why = "Notebooks stay text in Restricted Mode.".into();
            return self.notebook_failed(path, why, cx);
        }
        self.send(json!({"type":"notebook", "op":"open", "path":path, "page":true}));
    }

    /// A new extension host reads the notebooks that are still missing.
    pub(in crate::workbench) fn ask_for_notebooks(&mut self, cx: &mut Context<Self>) {
        let mut paths = vec![];
        for tab in &mut self.tabs {
            if let Tab::Unopened(page) = tab
                && let Why::Notebook(error) = &mut page.why
            {
                *error = None;
                if !paths.contains(&page.path) {
                    paths.push(page.path.clone());
                }
            }
        }
        for path in paths {
            self.ask_for_notebook(&path, cx);
        }
        if let Some(event) = self.unopened.first.take() {
            self.send(event);
        }
    }

    pub(in crate::workbench) fn notebook_failed(
        &mut self,
        path: &Path,
        error: String,
        cx: &mut Context<Self>,
    ) {
        for tab in &mut self.tabs {
            if let Tab::Unopened(page) = tab
                && page.path == path
                && let Why::Notebook(old) = &mut page.why
            {
                *old = Some(error.clone());
                cx.notify();
            }
        }
    }

    /// Show the text of a file whose page waits for a notebook, or tells why
    /// there is none.
    pub(in crate::workbench) fn open_notebook_text(
        &mut self,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (later, limit) = (path.to_owned(), self.most_bytes(path));
        if self.loads_then(path, limit, w, cx, move |app, w, cx| {
            app.open_notebook_text(&later, w, cx);
        }) {
            return;
        }
        match self.read_file(path) {
            Ok(contents) => {
                let here = self.active;
                let waits =
                    matches!(self.tabs.get(here), Some(Tab::Unopened(page)) if page.path == path);
                let ix = self.add_doc(Some(path.to_owned()), contents, w, cx);
                let ix = self.replace_unopened(path, ix);
                // Other groups wait for the same notebook.
                while let Some(page) = self.unopened_index(path) {
                    self.add_linked_view(ix, w, cx);
                    self.tabs.swap_remove(page);
                }
                let ix = if waits { here } else { ix };
                self.place_tab(ix, Default::default(), w, cx);
            }
            Err(why) => {
                self.show_unopened(path.to_owned(), why, Default::default(), w, cx);
            }
        }
    }

    /// Show a notebook that was read, in place of its page if there is one.
    pub(super) fn place_notebook(
        &mut self,
        book: Notebook,
        mut placement: host::Placement,
        stays: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let id = book.id.clone();
        let path = book.page().map(Path::to_owned);
        self.tabs.push(Tab::Notebook(Box::new(book)));
        let mut ix = self.tabs.len() - 1;
        let mut place = None;
        let page = path.as_deref().and_then(|path| self.unopened_index(path));
        if let Some(path) = path.as_deref().filter(|_| page.is_some()) {
            place = page.and_then(|page| self.tabs[page].last_place());
            ix = self.replace_unopened(path, ix);
            // The user may be somewhere else by now.
            let is_new = placement.column.is_none();
            placement.background |= is_new && self.active != ix;
            placement.preserve_focus |= is_new && !self.focus.is_focused(w);
        }
        let in_front = !placement.background;
        let ix = self.place_tab(ix, placement, w, cx);
        let group = self.groups.group_of(ix);
        let known = group.and_then(|group| self.known_place(ix, group));
        if let Some(place) = place.or(known) {
            self.recall_place(ix, place, stays, w, cx);
        }
        if let Some(path) = path {
            self.fill_pages(&id, &path, w, cx);
        }
        if in_front && self.guides.offers_layouts() {
            // The caller still counts on the places of the tabs.
            cx.defer_here(w, Self::show_layouts);
        }
        ix
    }
}
