//! What is not a text goes along when its file gets another name: pictures,
//! sounds, PDF files and editors of extensions. An editor of an extension
//! begins anew, with its unsaved changes. Comparisons of the file close.
use super::*;
use crate::workbench::{media, unopened::Why};

enum Next {
    /// The same editor of an extension.
    Same(String),
    /// The one that opens files with the new name.
    Usual,
    /// Stay, unless an extension has the usual editor.
    Stay,
}

/// A tab that has to look for its editor when all files have their new names.
pub(super) struct Moved {
    tab: String,
    path: PathBuf,
    next: Next,
}

/// Whether another editor could be the usual one for the new name.
fn is_another_kind(old: &Path, new: &Path) -> bool {
    let kind = |path: &Path| {
        let ending = path.extension().unwrap_or_default();
        ending.to_string_lossy().to_lowercase()
    };
    kind(old) != kind(new)
}

impl Workbench {
    /// Whether the editor in a tab can go along with its file.
    pub(super) fn check_move(&self, ix: usize) -> Result<()> {
        let tab = &self.tabs[ix];
        match tab {
            Tab::Notebook(book) => book.check_move()?,
            Tab::Unopened(page) => {
                let waits = matches!(page.why, Why::Notebook(None) | Why::Opening)
                    && !self.awaited.rests(&tab.tab_id());
                ensure!(
                    !page.draft && !waits,
                    "Close {} before changing its path.",
                    page.title
                );
            }
            _ => {
                // The extension reads the copy of its changes again. Its page
                // in a comparison closes, so they have to be in the file.
                let is_safe = |page: &custom::CustomEditor| {
                    !page.dirty || page.backed_up && !self.groups.is_inner(ix)
                };
                ensure!(
                    tab.binary().is_none_or(is_safe),
                    "Save {} before changing its path.",
                    tab.title()
                );
            }
        }
        Ok(())
    }

    fn tab_index(&self, id: &str) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.tab_id() == id)
    }

    /// Close the comparisons with a file that has gone from here. Unsaved text
    /// gets a tab of its own.
    pub(super) fn close_compared(&mut self, old: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let is_about = |ix: usize| {
            let kept = self.compared_in(ix);
            kept.is_some_and(|(kept, _)| kept.files().any(|path| path.starts_with(old)))
        };
        let tabs = (0..self.tabs.len()).filter(|&ix| is_about(ix));
        for id in tabs.map(|ix| self.tabs[ix].tab_id()).collect::<Vec<_>>() {
            if let Some(ix) = self.tab_index(&id) {
                self.release_inside(ix, w, cx);
            }
            if let Some(ix) = self.tab_index(&id) {
                let next = self.discard_tab(ix, w, cx);
                if self.active == ix {
                    self.activate(next, w, cx);
                } else {
                    if self.active != NO_EDITOR {
                        self.active -= usize::from(ix < self.active);
                    }
                    self.sync_tabs();
                }
            }
        }
    }

    /// Give the pages their new names. The text of an extension's editor is a
    /// plain one until `reopen_moved`.
    pub(super) fn move_pages(
        &mut self,
        old: &Path,
        new: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Moved> {
        let mut moved = vec![];
        for ix in 0..self.tabs.len() {
            let from = match &self.tabs[ix] {
                Tab::Search(page) => page.path(),
                tab @ (Tab::Unopened(_) | Tab::Image(_) | Tab::Custom(_)) => tab.path(),
                _ => None,
            };
            let Some(from) = from.filter(|path| path.starts_with(old)) else {
                continue;
            };
            let path = remap(from, old, new);
            let changes = is_another_kind(from, &path);
            let mut next = Next::Usual;
            match &mut self.tabs[ix] {
                Tab::Image(page) if !changes || media::Kind::of(&path) == Some(page.kind) => {
                    page.moved(path.clone(), cx);
                    next = Next::Stay;
                }
                Tab::Search(_) => {
                    self.move_search(ix, path);
                    continue;
                }
                Tab::Unopened(page) if !changes || !page.why.asks_extensions() => {
                    self.unopened_moved(ix, path.clone(), w, cx);
                    continue;
                }
                Tab::Custom(page) => {
                    let id = page.pane.view_type.clone().unwrap_or_default();
                    let is_binary = page.document.is_none() && page.owner.is_none();
                    // Only the same editor can read its unsaved changes.
                    let has_draft = is_binary && page.dirty;
                    let mut types = self.editor_types.iter();
                    if has_draft || types.any(|kind| kind.id == id && kind.is_for(&path)) {
                        next = Next::Same(id);
                    }
                    if is_binary {
                        let pane = page.pane.id.clone();
                        self.send(json!({"type":"dispose","id":pane}));
                        self.wait_in_place(ix, path.clone());
                    } else {
                        self.page_to_text(ix, w, cx);
                    }
                }
                _ => self.wait_in_place(ix, path.clone()),
            }
            if changes || !matches!(next, Next::Stay) {
                let tab = self.tabs[ix].tab_id();
                moved.push(Moved { tab, path, next });
            }
        }
        // Unsaved changes of these editors, also of closed ones.
        let renamed = |path: &Path| path.starts_with(old).then(|| remap(path, old, new));
        if let Some(store) = &self.session
            && let Err(error) = (self.workspace.schemes).during(|| store.move_custom(renamed))
        {
            self.message("warn", format!("{error:#}"), cx);
        }
        self.send(json!({"type":"customMoved","path":old,"newPath":new}));
        moved
    }

    /// Open the editors that began to wait, and the usual one of a text whose
    /// name is of another kind now.
    pub(super) fn reopen_moved(
        &mut self,
        mut pages: Vec<Moved>,
        texts: &[(usize, PathBuf)],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (ix, old) in texts {
            let (Some(path), id) = (self.tabs[*ix].path(), self.tabs[*ix].tab_id()) else {
                continue;
            };
            if is_another_kind(old, path) && !pages.iter().any(|page| page.tab == id) {
                pages.push(Moved {
                    tab: id,
                    path: path.to_owned(),
                    next: Next::Usual,
                });
            }
        }
        let focus = w.focused(cx);
        for Moved { tab, path, next } in pages {
            let Some(ix) = self.tab_index(&tab) else {
                continue;
            };
            if let Next::Same(id) = next {
                self.send(
                    json!({"type":"openEditor","path":path,"viewType":id,"replaces":tab,
                    "options":{"preserveFocus":true}}),
                );
                continue;
            }
            let is_text = |app: &Self| matches!(app.tabs[ix], Tab::Doc(_) | Tab::Linked(_));
            if is_text(self) {
                if self.tabs[ix].dirty() || self.groups.is_inner(ix) {
                    continue;
                }
                if self.opens_as_media(&path).is_some() && self.sibling_view(ix).is_none() {
                    self.send(json!({"type":"close","path":path}));
                    self.wait_in_place(ix, path.clone());
                }
            }
            self.open_in_place(ix, w, cx);
            self.ask_for_editor(&path, !is_text(self), Some(ix));
        }
        // The keyboard stays where the file got its name.
        if let Some(focus) = focus
            && self.explorer.focus == focus
        {
            w.focus(&focus, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_of_another_kind_has_another_ending() {
        let differ = |old: &str, new: &str| is_another_kind(Path::new(old), Path::new(new));
        assert!(!differ("a/one.sheet", "b/two.sheet"));
        assert!(!differ("a.PNG", "a.png"));
        assert!(!differ("Makefile", "other"));
        assert!(differ("a.txt", "a.png"));
        assert!(differ("a.txt", "a"));
    }
}
