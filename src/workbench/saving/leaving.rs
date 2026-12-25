//! Auto Save does not wait for its delay when a window goes.
use super::super::windows::Next;
use super::*;

impl Workbench {
    /// Whether files are saved first. The window then goes on by itself.
    pub(in crate::workbench) fn saves_before_leaving(
        &mut self,
        next: &Next,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.save_searches(w, cx);
        let files: Vec<_> = (self.tabs.iter().enumerate())
            .filter_map(|(ix, tab)| {
                let doc = tab.doc()?;
                let path = doc.path.clone()?;
                let ready = doc.dirty()
                    && doc.readonly.is_none()
                    && self.auto_mode_of(doc) != "off"
                    && !self.conflicted(doc)
                    && !self.auto_save_waits(doc)
                    // A text that can't be saved is kept like any other.
                    && self.saves.tried.get(&path) != Some(&doc.version);
                ready.then_some((ix, path, doc.version))
            })
            .collect();
        let mut pages = self.leaving_pages();
        pages.retain(|(_, id, changes)| self.saves.tried.get(id) != Some(changes));
        if files.is_empty() && pages.is_empty() {
            return false;
        }
        for (_, id, changes) in &pages {
            self.saves.tried.insert(id.clone(), *changes);
        }
        let mut saves = vec![];
        for (ix, path, version) in files {
            self.saves.tried.insert(path, version);
            saves.push(self.save_and_tell(ix, Reason::Delay, w, cx));
        }
        let pages = self.save_leaving_pages(pages, cx);
        let next = next.clone();
        cx.spawn_in(w, async move |this, cx| {
            for save in saves {
                let _ = save.recv().await;
            }
            pages.await;
            let _ = this.update_here(cx, |app, w, cx| app.leave_now(next, w, cx));
        })
        .detach();
        true
    }
}
