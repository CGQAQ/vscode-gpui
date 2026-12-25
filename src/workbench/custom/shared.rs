//! Several tabs of one document, some of them pages of extensions. A text
//! belongs to the tab in front, and the others follow it. A document of an
//! extension stays with the extension, which tells every page about it.
use super::*;
use crate::workbench::unopened::Why;

impl CustomEditor {
    /// Take over what the text knows.
    pub(in crate::workbench) fn follow(&mut self, doc: &Document) {
        self.dirty = doc.dirty();
        if let Some(path) = &doc.path {
            self.path.clone_from(path);
        }
    }
}

impl Tab {
    /// The editor of the text that another tab has.
    pub(in crate::workbench) fn followed(&self) -> Option<&Entity<EditorState>> {
        match self {
            Self::Linked(view) => Some(&view.owner),
            Self::Custom(page) if page.document.is_none() => page.owner.as_ref(),
            _ => None,
        }
    }

    /// The extension's editor in this tab. Everything else shows text.
    fn page_type(&self) -> Option<&str> {
        match self {
            Self::Custom(page) => page.pane.view_type.as_deref(),
            _ => None,
        }
    }

    fn same_binary(&self, other: &Self) -> bool {
        match (self.binary(), other.binary()) {
            (Some(one), Some(two)) => {
                one.path == two.path && one.pane.view_type == two.pane.view_type
            }
            _ => false,
        }
    }
}

impl Workbench {
    /// The tab that stands for a document, however many show it.
    pub(in crate::workbench) fn own_index(&self, ix: usize) -> Option<usize> {
        self.model_index(ix).or_else(|| {
            let tab = self.tabs.get(ix)?;
            if let Some(book) = tab.book() {
                return self.notebook_by_id(&book.id);
            }
            self.tabs.iter().position(|other| other.same_binary(tab))
        })
    }

    /// Whether both tabs show the same document in the same kind of editor.
    pub(in crate::workbench) fn looks_same(&self, ix: usize, other: usize) -> bool {
        let own = self.own_index(ix);
        own.is_some()
            && own == self.own_index(other)
            && self.tabs[ix].page_type() == self.tabs[other].page_type()
    }

    /// Give the text of a tab to another one. One of them is a page.
    pub(in crate::workbench) fn pass_text(
        &mut self,
        from: usize,
        to: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stays = matches!(self.tabs[from], Tab::Doc(_)).then(|| self.linked_view(from, w, cx));
        let mut doc = if let Tab::Custom(page) = &mut self.tabs[from] {
            let doc = page.document.take().expect("the page has the text");
            page.owner = Some(doc.editor.clone());
            page.follow(&doc);
            doc
        } else {
            let mut view = stays.unwrap();
            let Tab::Doc(doc) = &mut self.tabs[from] else {
                unreachable!()
            };
            std::mem::swap(&mut doc.view_id, &mut view.view_id);
            self.decorations
                .exchange_views(&doc.editor, &view.editor, cx);
            let old = std::mem::replace(&mut self.tabs[from], Tab::Linked(Box::new(view)));
            let Tab::Doc(doc) = old else { unreachable!() };
            doc
        };
        doc.snippet = None;
        if let Tab::Custom(page) = &mut self.tabs[to] {
            page.owner = None;
            page.document = Some(doc);
        } else if let Tab::Linked(view) = &mut self.tabs[to] {
            let place = view.position(cx);
            doc.editor.update(cx, |state, cx| place.restore(state, cx));
            self.decorations
                .exchange_views(&doc.editor, &view.editor, cx);
            std::mem::swap(&mut doc.view_id, &mut view.view_id);
            doc.capture_selections(cx);
            self.tabs[to] = Tab::Doc(doc);
        }
        self.sync_diagnostics(cx);
    }

    /// Show the text in the tab of a page.
    pub(in crate::workbench) fn page_to_text(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model_index(ix).is_none() || self.tabs[ix].page_type().is_none() {
            return;
        }
        let view = (self.tabs[ix].followed().is_some()).then(|| self.linked_view(ix, w, cx));
        let Tab::Custom(page) = &mut self.tabs[ix] else {
            return;
        };
        let id = page.pane.id.clone();
        let text = match (page.document.take(), view) {
            (Some(doc), _) => Tab::Doc(doc),
            (None, Some(view)) => Tab::Linked(Box::new(view)),
            (None, None) => return,
        };
        self.tabs[ix] = text;
        self.send(json!({"type":"dispose","id":id}));
    }

    /// What an editor of an extension can open: a file, or a text that has no
    /// name yet.
    pub(in crate::workbench) fn text_key(&self, ix: usize) -> Option<&Path> {
        let text = || self.tabs[self.model_index(ix)?].doc()?.key();
        self.tabs.get(ix)?.path().or_else(text)
    }

    /// The group in which something would open. None is one that is still to come.
    pub(in crate::workbench) fn group_for(&mut self, placement: &host::Placement) -> Option<usize> {
        let Some(column) = placement.column.filter(|&col| col >= 0 || col == -2) else {
            return Some(self.open_group());
        };
        let side = self
            .settings
            .get("workbench.editor.openSideBySideDirection", "");
        self.groups.existing_column(column, side == "down")
    }

    /// The first of these pages in the group where another one would open.
    pub(in crate::workbench) fn page_in_place(
        &mut self,
        ids: &[String],
        placement: &host::Placement,
    ) -> Option<String> {
        let group = self.group_for(placement)?;
        let there = |id: &&String| {
            let ix = self.panel_index(id);
            ix.and_then(|ix| self.groups.group_of(ix)) == Some(group)
        };
        ids.iter().find(there).cloned()
    }

    /// The tab that a new page takes over: one that shows the file in the
    /// same group.
    pub(super) fn replaced_by(
        &mut self,
        path: &Path,
        auto: bool,
        placement: &host::Placement,
    ) -> Option<usize> {
        let text = (self.key_index(path)).filter(|&ix| self.tabs[ix].doc().is_some());
        let shows = |app: &Self, ix: usize| match &app.tabs[ix] {
            Tab::Unopened(page) => page.path == path,
            _ => text.is_some() && app.model_index(ix) == text,
        };
        let page = || self.unopened_index(path).filter(|_| text.is_none());
        if auto && placement.column.is_none() {
            let front = Some(self.active).filter(|&ix| ix < self.tabs.len() && shows(self, ix));
            return front.or(text).or_else(page);
        }
        // The text can be there only because the page needs it.
        let hidden = |ix: &usize| matches!(&self.tabs[*ix], Tab::Doc(doc) if doc.preloaded);
        let other = text.filter(hidden).or_else(page);
        let there = self.group_for(placement).and_then(|group| {
            let front = self.groups.selected(group);
            let mut tabs = front.into_iter().chain(self.groups.indices(group).to_vec());
            tabs.find(|&ix| shows(self, ix))
        });
        there.or(other)
    }

    /// Another tab with the same editor. The extension makes its page, which
    /// then takes the place of what this adds.
    pub(in crate::workbench) fn copy_page(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let Tab::Custom(page) = &self.tabs[ix] else {
            return ix;
        };
        let (path, kind) = (page.path.clone(), page.pane.view_type.clone());
        let copy = if self.model_index(ix).is_some() {
            self.add_linked_view(ix, w, cx)
        } else {
            self.add_unopened(path.clone(), Why::Opening, w, cx)
        };
        let place = self.tabs[copy].tab_id();
        self.send(json!({"type":"openEditor","path":path,"viewType":kind,"replaces":place}));
        copy
    }
}
