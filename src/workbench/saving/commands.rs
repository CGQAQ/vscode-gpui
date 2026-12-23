//! Commands that save more than one file or skip the usual save steps.
use super::*;
use host::SaveTarget;
use std::collections::BTreeSet;

pub(in crate::workbench) const RAW: &str = "workbench.action.files.saveWithoutFormatting";
pub(in crate::workbench) const FILES: &str = "workbench.action.files.saveFiles";
pub(in crate::workbench) const GROUP: &str = "workbench.files.action.saveAllInGroup";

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
        // Two views of one file share its unsaved changes.
        let models: BTreeSet<_> = tabs
            .into_iter()
            .map(|ix| self.model_index(ix).unwrap_or(ix))
            .filter(|&ix| self.tabs[ix].dirty())
            .collect();
        let mut unnamed = Vec::new();
        for ix in models {
            let target = match &self.tabs[ix] {
                Tab::Doc(doc) if doc.path.is_none() => Some(SaveTarget::Untitled),
                Tab::Virtual(doc) if doc.draft.is_some() => Some(SaveTarget::Virtual {
                    uri: doc.uri.clone(),
                    model: doc.model,
                    version: doc.version,
                }),
                _ => None,
            };
            match target {
                Some(target) => unnamed.push((ix, target)),
                None => self.request_save(ix, Reason::Manual, w, cx),
            }
        }
        // Ask where to save one untitled document at a time.
        if id != FILES && !unnamed.is_empty() {
            let sources = unnamed
                .into_iter()
                .map(|(ix, target)| (target, self.save_source(ix)))
                .collect();
            self.prompt_destinations(sources, Reason::Manual, w, cx);
        }
    }

    pub(in crate::workbench) fn save_raw(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.get(self.active) {
            Some(Tab::Doc(doc)) if doc.path.is_none() => {
                self.prompt_save(self.active, Reason::Raw, w, cx)
            }
            Some(Tab::Doc(doc)) if self.merge_for(doc).is_none() => {
                self.request_save(self.active, Reason::Raw, w, cx)
            }
            Some(Tab::Linked(_)) => self.request_save(self.active, Reason::Raw, w, cx),
            Some(Tab::Virtual(doc)) if doc.writable && doc.draft.is_none() => {
                self.request_save(self.active, Reason::Raw, w, cx)
            }
            _ => self.save_active(false, w, cx),
        }
    }
}
