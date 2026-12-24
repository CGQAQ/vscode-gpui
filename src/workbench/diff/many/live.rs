//! The file of a list that somebody edits. Only one has an editor at a time:
//! the one with the cursor in its modified side. It keeps the editor until the
//! cursor goes to another file.
use super::{super::right::Seat, *};
use crate::workbench::bound::UpdateHere as _;
use std::time::Duration;

/// When changes of a list get a tab of their own.
const SOON: Duration = Duration::from_millis(800);

impl List {
    fn live_file(&self) -> Option<&File> {
        self.files.get(self.position(self.live.get()?)?)
    }

    /// The comparison whose modified side is an editor, or will be one.
    pub(in crate::workbench::diff) fn live(&self) -> Option<&DiffEditor> {
        self.live_file()?.text()
    }

    pub(in crate::workbench::diff) fn live_mut(&mut self) -> Option<&mut DiffEditor> {
        let ix = self.position(self.live.get()?)?;
        self.files[ix].text_mut()
    }

    /// Whether the user works in the editor.
    pub(in crate::workbench::diff) fn types(&self) -> bool {
        self.in_text()
            && self.active.get() == self.live.get()
            && (self.live()).is_some_and(|diff| diff.state.side.get() == Side::New)
    }

    pub(in crate::workbench::diff) fn enter_live(&self) {
        if let Some(id) = self.live.get() {
            self.active.set(Some(id));
            self.in_text.set(true);
        }
    }

    /// The file with the cursor in its modified side. The mouse finishes what
    /// it does before an editor takes the place of the text.
    fn wanted(&self) -> Option<&File> {
        let file = self.active().filter(|_| self.in_text())?;
        let state = &file.text()?.state;
        let rests = !state.select.drags() && !state.viewer.is_open();
        (rests && state.side.get() == Side::New).then_some(file)
    }
}

impl Workbench {
    /// Whether the user can type in a file of a list.
    pub(super) fn takes_text(&self, page: &Page, diff: &DiffEditor) -> bool {
        !crate::workbench::refactor::is_preview(page) && self.edited_path(diff).is_some()
    }

    /// Choose the file with the editor. The last one gives it back.
    pub(in crate::workbench::diff) fn sync_live(
        &mut self,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.multi_diff(id) else {
            return;
        };
        let list = &page.list;
        let wanted = list.wanted().filter(|file| {
            list.live.get() != Some(file.id)
                && (file.text()).is_some_and(|diff| self.takes_text(page, diff))
        });
        let wanted = wanted.map(|file| file.id);
        let seat = Seat::List(id);
        let inner = self.seat_index(seat).and_then(|ix| self.groups.inner(ix));
        if wanted.is_some() {
            if let Some(inner) = inner {
                // A file that is about to be saved needs no tab.
                if self.unsaved_inside(inner) && self.save_comes(inner) {
                    return;
                }
                self.release_right(seat, w, cx);
            }
            if let Some(page) = self.multi_diff(id) {
                page.list.live.set(wanted);
            }
        } else if let Some(inner) = inner {
            self.keep_soon(id, inner, w, cx);
        }
    }

    /// Unsaved changes in a list get a tab beside it after a moment, as in
    /// VS Code. So the list can close without a question.
    fn keep_soon(&self, id: u64, inner: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.multi_diff(id) else {
            return;
        };
        if !self.unsaved_inside(inner) || self.save_comes(inner) || page.list.keeps.replace(true) {
            return;
        }
        cx.spawn_in(w, async move |this, cx| {
            cx.background_executor().timer(SOON).await;
            let _ = this.update_here(cx, |app, w, cx| {
                let Some(page) = app.multi_diff(id) else {
                    return;
                };
                page.list.keeps.set(false);
                let Some(ix) = app.seat_index(Seat::List(id)) else {
                    return;
                };
                let inner = app.groups.inner(ix);
                let inner = inner.filter(|&ix| app.unsaved_inside(ix) && !app.save_comes(ix));
                if let Some(inner) = inner {
                    let view = app.add_linked_view(inner, w, cx);
                    app.groups.put_inside(view, ix);
                    app.groups.take_outside(view);
                    app.sync_tabs();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Changes of a list that closes get their tab now.
    pub(in crate::workbench) fn leave_list(&mut self, ix: usize) {
        if let Some(inner) = self.groups.inner(ix)
            && matches!(self.tabs[ix], Tab::Changes(_))
            && self.unsaved_inside(inner)
        {
            self.groups.take_outside(inner);
        }
    }

    /// Whether a file of the list has changes that are not saved.
    pub(in crate::workbench) fn list_unsaved(&self, page: &Page) -> bool {
        let dirty = self.tabs.iter().filter(|tab| tab.dirty());
        let dirty: Vec<_> = dirty.filter_map(Tab::path).collect();
        let is_dirty = |file: &File| {
            let path = file.path.as_deref();
            path.is_some_and(|path| dirty.contains(&path))
        };
        !dirty.is_empty() && page.list.files.iter().any(is_dirty)
    }
}
