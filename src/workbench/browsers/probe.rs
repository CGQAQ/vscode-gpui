//! What the desktop workflows ask browser tabs.
use super::*;

impl Page {
    pub fn loads(&self) -> u64 {
        self.loads
    }

    pub fn find_field(&self) -> Option<Entity<InputState>> {
        self.shown_finder().map(|finder| finder.query.clone())
    }

    /// The marked match and how many there are, if the find widget is open.
    pub fn found(&self) -> Option<(usize, usize)> {
        self.shown_finder().map(finder::Finder::found)
    }
}

#[cfg(not(target_os = "macos"))]
impl Page {
    /// Whether the history has the page that is shown. The browser has to say
    /// first which page of the tab it is.
    pub fn noted(&self) -> bool {
        let visit = self.visit.as_ref();
        visit.is_some_and(|(_, visit)| visit.url == self.url)
    }

    /// The titles in the list below the address.
    pub fn suggested(&self) -> Vec<String> {
        let rows = self.list.iter().flat_map(|list| &list.rows);
        rows.map(|row| row.title.clone()).collect()
    }

    pub fn failed(&self) -> Option<&str> {
        self.failure.as_ref().map(|failure| &*failure.code)
    }

    /// The size of the page.
    pub fn size(&self) -> String {
        zoom::percent(self.zoom)
    }
}

#[cfg(not(target_os = "macos"))]
impl Workbench {
    /// Press this button at the next questions of pages.
    pub(in crate::workbench) fn answer_pages(&mut self, button: usize) {
        self.browsers.answer = button;
    }

    pub(in crate::workbench) fn asked_pages(&self) -> usize {
        self.browsers.asked.len()
    }

    /// What pages asked since the last time.
    pub(in crate::workbench) fn page_questions(&mut self) -> Vec<String> {
        std::mem::take(&mut self.browsers.asked)
    }

    pub(in crate::workbench) fn clears_storage(&self) -> bool {
        self.browsers.clearing.is_some()
    }

    /// How many entries the last menu of a page has.
    pub(in crate::workbench) fn page_menu_size(&self) -> Option<usize> {
        self.browsers.menu.as_ref().map(|(_, acts)| acts.len())
    }

    pub(in crate::workbench) fn forget_page_menu(&mut self) {
        self.browsers.menu = None;
    }

    pub(in crate::workbench) fn choose_in_page_menu(
        &mut self,
        at: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_page_act(&menu::PageAct(at), w, cx);
    }

    /// Accept the bad certificate of the page, or take that back.
    pub(in crate::workbench) fn decide_certificate(
        &mut self,
        accept: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Browser(page)) = self.tabs.get(self.active) else {
            return;
        };
        let id = page.id.clone();
        match accept {
            true => self.accept_certificate(&id, w, cx),
            false => self.revoke_certificate(&id, w, cx),
        }
    }
}
