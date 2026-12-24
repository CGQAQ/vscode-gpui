//! What the desktop workflows ask browser tabs.
use super::*;

impl Page {
    pub fn loads(&self) -> u64 {
        self.loads
    }

    /// The titles in the list below the address.
    pub fn suggested(&self) -> Vec<String> {
        let rows = self.list.iter().flat_map(|list| &list.rows);
        rows.map(|row| row.title.clone()).collect()
    }

    pub fn failed(&self) -> Option<&str> {
        self.failure.as_ref().map(|failure| &*failure.code)
    }
}

impl Workbench {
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
