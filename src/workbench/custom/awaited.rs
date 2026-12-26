//! Editors of extensions come back with their tabs, at the next start of the app
//! and after each start of the extensions. Until an extension has made its page,
//! the tab shows the text of the file or that it opens.
use super::*;
use crate::{webview::MAX_STATE_BYTES, workbench::unopened::Why};
use serde::{Deserialize, Serialize};

/// What a session keeps of a page. The extension reads the file again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) struct Kept {
    pub view_type: String,
    /// The extension keeps the document. The window has no text of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bytes: bool,
    /// What the page remembers about itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    state: Option<SharedString>,
}

struct Waiting {
    kept: Kept,
    /// The extensions that run now know about it.
    asked: bool,
}

/// The tabs that wait for a page, by their names.
#[derive(Default)]
pub(in crate::workbench) struct Awaited {
    tabs: BTreeMap<String, Waiting>,
    /// The extensions have heard about changes that were not saved. A page
    /// that comes earlier would begin without them.
    ready: bool,
}

impl Awaited {
    pub fn has(&self, tab: &str) -> bool {
        self.tabs.contains_key(tab)
    }

    /// What the page of this tab remembered.
    pub fn state(&self, tab: &str) -> Option<SharedString> {
        self.tabs.get(tab)?.kept.state.clone()
    }

    /// Nobody has seen this tab yet, so no extension knows about it.
    pub fn rests(&self, tab: &str) -> bool {
        self.tabs.get(tab).is_some_and(|waiting| !waiting.asked)
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn wait_for_drafts(&mut self) {
        self.ready = false;
    }
}

impl Workbench {
    /// The editor of a tab, also while the tab waits for it.
    pub(in crate::workbench) fn kept_editor(&self, ix: usize) -> Option<Kept> {
        let tab = self.tabs.get(ix)?;
        let Tab::Custom(page) = tab else {
            let waiting = self.awaited.tabs.get(&tab.tab_id())?;
            return Some(waiting.kept.clone());
        };
        let state = page.pane.panel.state();
        Some(Kept {
            view_type: page.pane.view_type.clone()?,
            bytes: tab.binary().is_some(),
            state: state.filter(|state| state.len() <= MAX_STATE_BYTES),
        })
    }

    /// The tab gets this editor as soon as somebody sees it.
    pub(in crate::workbench) fn await_editor(&mut self, ix: usize, kept: Kept) {
        let waiting = Waiting { kept, asked: false };
        self.awaited.tabs.insert(self.tabs[ix].tab_id(), waiting);
    }

    /// The extensions end. Their pages wait for the next ones.
    pub(in crate::workbench) fn editor_ends(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kept = self.kept_editor(ix);
        let types_here = self.types_in_editors(w, cx);
        let file = self.tabs[ix].path().map(Path::to_owned);
        match (self.tabs[ix].binary().is_some(), file) {
            (true, Some(file)) => self.wait_in_place(ix, file),
            // Nothing else has a new document without a text.
            (true, None) => return self.detach_custom(ix, w, cx),
            (false, _) => self.page_to_text(ix, w, cx),
        }
        if let Some(kept) = kept {
            self.await_editor(ix, kept);
        }
        if self.active == ix && types_here {
            self.activate(ix, w, cx);
        } else {
            self.sync_tabs();
        }
    }

    /// The keyboard is in the editors, so another editor in the same tab gets
    /// it too.
    pub(in crate::workbench) fn types_in_editors(&self, w: &Window, cx: &gpui::App) -> bool {
        self.picker.is_none() && self.focused_part(w, cx) == Some(parts::Part::Editor)
    }

    /// The tab that waits for the editor of a file where the file would open.
    pub(in crate::workbench) fn waiting_page(
        &mut self,
        path: &Path,
        placement: &host::Placement,
    ) -> Option<usize> {
        if self.awaited.is_empty() {
            return None;
        }
        let path = workspace::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let group = self.group_for(placement)?;
        let mut tabs = self.groups.indices(group).to_vec().into_iter();
        tabs.find(|&ix| self.tabs[ix].path() == Some(&path) && self.is_waiting_page(ix))
    }

    pub(in crate::workbench) fn is_waiting_page(&self, ix: usize) -> bool {
        let tab = &self.tabs[ix];
        matches!(tab, Tab::Unopened(page) if page.why == Why::Opening)
            && self.awaited.has(&tab.tab_id())
    }

    /// The next extensions hear about all of them.
    pub(in crate::workbench) fn forget_asked(&mut self) {
        self.awaited.ready = false;
        for waiting in self.awaited.tabs.values_mut() {
            waiting.asked = false;
        }
        for tab in &mut self.tabs {
            if self.awaited.has(&tab.tab_id())
                && let Tab::Unopened(page) = tab
                && !matches!(page.why, Why::Missing { .. } | Why::Folder { .. })
            {
                page.why = Why::Opening;
            }
        }
    }

    /// There are no extensions that could make the pages.
    pub(in crate::workbench) fn awaited_in_vain(&mut self, cx: &mut Context<Self>) {
        if self.host.is_some() {
            return;
        }
        for tab in &mut self.tabs {
            if self.awaited.has(&tab.tab_id())
                && let Tab::Unopened(page) = tab
                && page.why == Why::Opening
            {
                page.why = Why::Failed("The extension host isn't running.".into());
                cx.notify();
            }
        }
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn stop_like_a_crash(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_host(w, cx);
        self.awaited_in_vain(cx);
    }

    /// The user wants another try.
    pub(in crate::workbench) fn await_again(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.host.is_none() {
            // This asks for all of them.
            self.start_host(w, cx);
            return;
        }
        let id = self.tabs[ix].tab_id();
        if let (Tab::Unopened(page), Some(waiting)) =
            (&mut self.tabs[ix], self.awaited.tabs.get_mut(&id))
        {
            page.why = Why::Opening;
            waiting.asked = false;
        }
        self.ask_for_awaited();
        cx.notify();
    }

    /// The extensions know about all drafts.
    pub(super) fn ask_after_drafts(&mut self) {
        self.awaited.ready = true;
        self.ask_for_awaited();
    }

    /// Ask for the pages of the tabs that show.
    pub(in crate::workbench) fn ask_for_awaited(&mut self) {
        if self.awaited.is_empty() || self.host.is_none() || !self.awaited.ready {
            return;
        }
        let tabs = self.tabs.iter().map(Tab::tab_id);
        let tabs: std::collections::HashSet<_> = tabs.collect();
        self.awaited.tabs.retain(|id, _| tabs.contains(id));
        for group in 0..self.groups.len() {
            let Some(ix) = self.groups.showing(group) else {
                continue;
            };
            let waits = |page: &unopened::Page| page.why == Why::Opening;
            if matches!(&self.tabs[ix], Tab::Unopened(page) if !waits(page)) {
                continue;
            }
            let id = self.tabs[ix].tab_id();
            let waiting = self.awaited.tabs.get_mut(&id);
            let Some(waiting) = waiting.filter(|waiting| !waiting.asked) else {
                continue;
            };
            waiting.asked = true;
            let kind = waiting.kept.view_type.clone();
            self.send(json!({
                "type": "openEditor", "path": self.text_key(ix), "viewType": kind,
                "replaces": id, "quiet": true,
                "options": {"position": group, "preserveFocus": ix != self.active},
            }));
        }
    }

    /// The tab that waits for a document with changes that were not saved.
    pub(super) fn awaits_draft(&mut self, draft: &host::CustomDraft) -> Option<String> {
        let fits = |tab: &&Tab| matches!(tab, Tab::Unopened(page) if page.path == draft.path);
        let ids = self.tabs.iter().filter(fits).map(Tab::tab_id);
        let ids: Vec<_> = ids.collect();
        let id = ids.into_iter().find(|id| {
            let waiting = self.awaited.tabs.get(id);
            waiting.is_some_and(|it| !it.asked && it.kept.view_type == draft.view_type)
        })?;
        self.awaited.tabs.get_mut(&id)?.asked = true;
        Some(id)
    }

    /// No extension has the editor any more. False if the tab waits for none.
    pub(in crate::workbench) fn awaited_failed(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.awaited.has(id) {
            return false;
        }
        let page = self.tabs.iter().find(|tab| tab.tab_id() == id);
        let Some(Tab::Unopened(page)) =
            page.filter(|tab| matches!(tab, Tab::Unopened(page) if page.why == Why::Opening))
        else {
            return true;
        };
        let (path, id) = (page.path.clone(), id.to_owned());
        let limit = self.most_bytes(&path);
        let tab = id.clone();
        if !self.loads_then(&path, limit, w, cx, move |app, w, cx| {
            app.show_without_page(&tab, w, cx);
        }) {
            self.show_without_page(&id, w, cx);
        }
        true
    }

    /// Show the text of the file, or why there is none. The next extensions
    /// can still have the editor.
    fn show_without_page(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == id) else {
            return;
        };
        let waiting = self.awaited.tabs.remove(id);
        self.open_in_place(ix, w, cx);
        if let Some(waiting) = waiting {
            self.awaited.tabs.insert(self.tabs[ix].tab_id(), waiting);
        }
        cx.notify();
    }
}
