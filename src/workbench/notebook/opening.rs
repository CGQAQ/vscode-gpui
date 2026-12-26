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

    /// The user chose the notebook of a file. It takes the place of the text,
    /// or of a notebook of another type.
    pub(in crate::workbench) fn show_as_notebook(
        &mut self,
        path: &Path,
        kind: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.notebook_index(path);
        let other = open.filter(|&ix| {
            let book = self.tabs[ix].book();
            book.is_some_and(|book| kind.as_ref().is_some_and(|kind| *kind != book.view_type))
        });
        if let Some(ix) = open.filter(|_| other.is_none()) {
            return self.activate(ix, w, cx);
        }
        let old = other.or_else(|| self.index(path));
        let old = old.filter(|&ix| self.sibling_view(ix).is_none());
        if other.is_some() && old.is_none() {
            let text = format!("Close the other editors of {} first.", name(path));
            return self.message("info", text, cx);
        }
        if let Some(ix) = old {
            if self.leaves_changes(ix, cx) {
                return;
            }
            self.activate(ix, w, cx);
        }
        // The extensions keep one notebook for a file.
        if let Some(ix) = other {
            self.turn_into_notebook(ix, kind, w, cx);
            return self.activate(ix, w, cx);
        }
        let kept = host::Placement {
            preview: Some(false),
            ..Default::default()
        };
        self.open_as_notebook(path.to_owned(), kind, kept, w, cx);
        if old.is_some()
            && let Some(ix) = self.index(path)
        {
            let next = self.discard_tab(ix, w, cx);
            self.activate(next, w, cx);
        }
    }

    /// The type of the notebook in a tab, also while it opens.
    pub(in crate::workbench) fn notebook_kind(&self, ix: usize) -> Option<String> {
        match &self.tabs[self.own_index(ix).unwrap_or(ix)] {
            Tab::Unopened(page) => page.kind.clone(),
            tab => tab.book().map(|book| book.view_type.clone()),
        }
    }

    /// A page takes the place of a tab until an extension has read the file.
    fn turn_into_notebook(
        &mut self,
        ix: usize,
        kind: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.tabs[ix].decoration_path().map(Path::to_owned) else {
            return;
        };
        let count = self.tabs.len();
        let page = self.add_unopened(path.clone(), Why::Notebook(None), w, cx);
        self.unopened_as(page, kind);
        if page == count {
            self.tabs.swap(ix, page);
            self.discard_tab(page, w, cx);
        }
        self.ask_for_notebook(&path, cx);
        self.sync_tabs();
    }

    /// Files that opened before the extensions were known get the editor that
    /// they have by default.
    pub(in crate::workbench) fn choose_early_editors(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.unopened.knows_types = true;
        for id in std::mem::take(&mut self.unopened.early) {
            let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == id) else {
                continue;
            };
            let tab = &self.tabs[ix];
            let Some(path) = tab.path().map(Path::to_owned) else {
                continue;
            };
            if tab.dirty() || self.sibling_view(ix).is_some() {
                continue;
            }
            if let Some(kind) = self.usual_notebook(&path) {
                let types_here = self.active == ix && self.types_in_editors(w, cx);
                self.turn_into_notebook(ix, Some(kind), w, cx);
                if types_here {
                    self.activate(ix, w, cx);
                }
            } else if self.has_own_editor(&path) {
                let is_text = self.tabs[ix].doc().is_some();
                self.ask_for_editor(&path, !is_text, Some(ix));
            }
        }
    }

    /// The user hears that changes would get lost.
    fn leaves_changes(&mut self, ix: usize, cx: &mut Context<Self>) -> bool {
        let dirty = self.tabs[ix].dirty();
        if dirty {
            let name = self.tabs[ix].decoration_path().map(name);
            let name = name.unwrap_or_default();
            let text = format!("Save {name} before you open it in another editor.");
            self.message("warn", text, cx);
        }
        dirty
    }

    /// The user chose the text of a file. It takes the place of the notebook.
    pub(in crate::workbench) fn leave_notebook(
        &mut self,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.index(path) {
            return self.activate(ix, w, cx);
        }
        let book = self.notebook_index(path);
        let old = book.filter(|&ix| self.sibling_view(ix).is_none());
        // Other editors of a notebook stay as they are.
        let one = book
            .filter(|&ix| old.is_none() && self.own_index(self.active) == Some(ix))
            .map(|_| self.tabs[self.active].tab_id());
        if let Some(ix) = old {
            if self.leaves_changes(ix, cx) {
                return;
            }
            self.activate(ix, w, cx);
        }
        self.open_notebook_text(path, w, cx);
        if old.is_some()
            && let Some(ix) = self.notebook_index(path)
        {
            let next = self.discard_tab(ix, w, cx);
            self.activate(next, w, cx);
        } else if let Some(ix) = one.and_then(|id| self.tabs.iter().position(|t| t.tab_id() == id))
        {
            let next = self.discard_tab(ix, w, cx);
            self.activate(next, w, cx);
        }
    }

    /// The type of the notebook if the file opens as one without being asked
    /// to.
    pub(in crate::workbench) fn is_notebook_file(&self, path: &Path) -> Option<String> {
        let kind = self.usual_notebook(path)?;
        let is_file = crate::disk::metadata(path).is_ok_and(|meta| meta.file);
        is_file.then_some(kind)
    }

    /// Whether a page waits for the extension that reads notebooks.
    pub(in crate::workbench) fn awaits_notebooks(&self) -> bool {
        let waits = |tab: &Tab| matches!(tab, Tab::Unopened(page) if matches!(page.why, Why::Notebook(None)));
        self.tabs.iter().any(waits)
    }

    pub(in crate::workbench) fn open_as_notebook(
        &mut self,
        path: PathBuf,
        kind: Option<String>,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let ix = self.add_unopened(path.clone(), Why::Notebook(None), w, cx);
        self.unopened_as(ix, kind);
        let ix = self.place_tab(ix, placement, w, cx);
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
        let mut event = json!({"type":"notebook", "op":"open", "path":path, "page":true});
        if let Some(kind) = self.unopened_kind(path) {
            event["viewType"] = kind.into();
        }
        self.send(event);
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
