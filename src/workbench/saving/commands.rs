//! Commands that save more than one file or skip the usual save steps.
use super::*;
use host::SaveTarget;
use std::collections::BTreeSet;

pub(in crate::workbench) const RAW: &str = "workbench.action.files.saveWithoutFormatting";
pub(in crate::workbench) const FILES: &str = "workbench.action.files.saveFiles";
pub(in crate::workbench) const GROUP: &str = "workbench.files.action.saveAllInGroup";

impl Tab {
    /// Names a document that has no file yet, so saving it asks for one.
    pub(in crate::workbench) fn save_target(&self) -> Option<SaveTarget> {
        match self {
            Self::Doc(doc) if doc.path.is_none() => Some(SaveTarget::Untitled),
            Self::Custom(page) if page.document.is_some() && page.is_untitled() => {
                Some(SaveTarget::Untitled)
            }
            Self::Search(page) if page.path().is_none() => {
                Some(SaveTarget::Search { id: page.id() })
            }
            Self::Virtual(doc) if doc.draft.is_some() => Some(SaveTarget::Virtual {
                uri: doc.uri.clone(),
                model: doc.model,
                version: doc.version,
                path: None,
            }),
            Self::Custom(page) if self.binary().is_some() && page.is_untitled() => {
                Some(SaveTarget::Binary {
                    path: page.path.clone(),
                    id: page.pane.id.clone(),
                    revision: page.revision,
                })
            }
            Self::Notebook(book) if book.is_draft() => Some(SaveTarget::Notebook {
                path: None,
                id: book.id.clone(),
                revision: book.revision,
            }),
            _ => None,
        }
    }
}

impl Workbench {
    /// Save every changed editor. `FILES` leaves out untitled documents, and
    /// `GROUP` looks only at the focused editor group.
    pub(in crate::workbench) fn save_all(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs = if id == GROUP {
            self.groups.indices(self.groups.focused()).to_vec()
        } else {
            (0..self.tabs.len()).collect()
        };
        self.save_tabs(tabs, id != FILES, w, cx);
    }

    /// Save these editors. `untitled` also asks for the names of new ones.
    pub(in crate::workbench) fn save_tabs(
        &mut self,
        tabs: Vec<usize>,
        untitled: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Two views of one file share its unsaved changes.
        let models: BTreeSet<_> = tabs
            .into_iter()
            .map(|ix| self.groups.text_tab(ix))
            .map(|ix| self.own_index(ix).unwrap_or(ix))
            .filter(|&ix| self.tabs[ix].dirty())
            .collect();
        let (unnamed, named): (Vec<_>, Vec<_>) = models
            .into_iter()
            .partition(|&ix| self.tabs[ix].save_target().is_some());
        for ix in named {
            self.request_save(ix, Reason::Manual, w, cx);
        }
        if untitled {
            self.save_unnamed(unnamed, Reason::Manual, w, cx);
        }
    }

    /// Ask where to save one untitled document at a time.
    pub(in crate::workbench) fn save_unnamed(
        &mut self,
        tabs: Vec<usize>,
        reason: Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sources = tabs
            .into_iter()
            .filter_map(|ix| Some((self.tabs[ix].save_target()?, self.save_source(ix))))
            .collect::<Vec<_>>();
        if !sources.is_empty() {
            self.prompt_destinations(sources, reason, w, cx);
        }
    }

    pub(in crate::workbench) fn save_raw(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.get(self.active) {
            Some(Tab::Doc(doc)) if doc.path.is_none() => {
                self.prompt_save(self.active, Reason::Raw, w, cx)
            }
            Some(Tab::Custom(page))
                if (page.document.is_some() || page.owner.is_some()) && page.is_untitled() =>
            {
                self.prompt_save(self.active, Reason::Raw, w, cx)
            }
            Some(Tab::Doc(doc)) if self.merge_for(doc).is_none() => {
                self.request_save(self.active, Reason::Raw, w, cx)
            }
            Some(Tab::Custom(page)) if page.document.is_some() || page.owner.is_some() => {
                self.request_save(self.active, Reason::Raw, w, cx)
            }
            Some(Tab::Notebook(book)) if !book.is_draft() => {
                if let Err(error) = self.write_notebook(self.active, Reason::Raw, false) {
                    self.message("error", format!("{error:#}"), cx);
                }
            }
            Some(Tab::Linked(_)) => self.request_save(self.active, Reason::Raw, w, cx),
            Some(Tab::Virtual(doc)) if doc.writable && doc.draft.is_none() => {
                self.request_save(self.active, Reason::Raw, w, cx)
            }
            _ => self.save_active(false, w, cx),
        }
    }
}
