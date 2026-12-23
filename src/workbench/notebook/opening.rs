//! Files that open as notebooks. A page keeps their place until an extension
//! has read them.
use super::*;
use unopened::Why;

impl Notebook {
    /// Whether another preview may take the place of this one.
    pub fn can_give_way(&self) -> bool {
        !self.dirty && self.saving.is_none() && !self.cells.iter().any(|cell| cell.running)
    }
}

impl Workbench {
    /// Whether the file opens as a notebook without being asked to.
    pub(in crate::workbench) fn is_notebook_file(&self, path: &Path) -> bool {
        let ends = |end| {
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case(end))
        };
        ends("ipynb") && path.is_file() && self.builtin_languages().notebooks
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
            self.ask_for_notebook(&path);
        } else if !self.start_host(w, cx) {
            let error = "The extension host did not start.".into();
            self.notebook_failed(&path, error, cx);
        }
        ix
    }

    fn ask_for_notebook(&self, path: &Path) {
        self.send(json!({"type":"notebook", "op":"open", "path":path, "page":true}));
    }

    /// A new extension host reads the notebooks that are still missing.
    pub(in crate::workbench) fn ask_for_notebooks(&mut self) {
        let mut paths = vec![];
        for tab in &mut self.tabs {
            if let Tab::Unopened(page) = tab
                && let Why::Notebook(error) = &mut page.why
            {
                *error = None;
                paths.push(page.path.clone());
            }
        }
        for path in paths {
            self.ask_for_notebook(&path);
        }
    }

    pub(in crate::workbench) fn notebook_failed(
        &mut self,
        path: &Path,
        error: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.unopened_index(path)
            && let Tab::Unopened(page) = &mut self.tabs[ix]
            && let Why::Notebook(old) = &mut page.why
        {
            *old = Some(error);
            cx.notify();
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
        match self.read_file(path) {
            Ok(contents) => {
                let ix = self.add_doc(Some(path.to_owned()), contents, w, cx);
                let ix = self.replace_unopened(path, ix);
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
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let path = book.path.clone();
        self.tabs.push(Tab::Notebook(Box::new(book)));
        let mut ix = self.tabs.len() - 1;
        if let Some(path) = path.filter(|path| self.unopened_index(path).is_some()) {
            ix = self.replace_unopened(&path, ix);
            // The user may be somewhere else by now.
            let is_new = placement.column.is_none();
            placement.background |= is_new && self.active != ix;
            placement.preserve_focus |= is_new && !self.focus.is_focused(w);
        }
        self.place_tab(ix, placement, w, cx)
    }
}
