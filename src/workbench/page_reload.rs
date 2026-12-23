//! Load the pages of extensions again, for those who write them.
use super::*;

pub(super) const RELOAD: &str = "workbench.action.webview.reloadWebviewAction";

impl Workbench {
    /// Notebooks keep theirs, which hold the outputs of cells.
    pub(super) fn reload_pages(&mut self, cx: &mut Context<Self>) {
        let panes = (self.views.iter_mut()).chain(self.tabs.iter_mut().filter_map(Tab::pane_mut));
        let pages = (panes.map(|pane| &mut pane.panel)).chain(self.insets.pages());
        let failed: Vec<_> = pages.filter_map(|page| page.reload().err()).collect();
        if let Some(error) = failed.first() {
            self.message("error", format!("Could not load a page again. {error}"), cx);
        }
    }
}
