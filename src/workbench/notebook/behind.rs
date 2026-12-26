//! A notebook follows its file when another program writes it.
use super::*;
use crate::document::Stamp;

#[derive(Default)]
pub(super) struct Behind {
    /// The file when somebody looked at it last.
    seen: Option<Stamp>,
    /// The file has something else, so the host has to read it again.
    pub(super) stale: bool,
}

/// A notebook on this computer, and what is known about its file.
pub(in crate::workbench) struct Watched {
    id: String,
    path: PathBuf,
    seen: Option<Stamp>,
}

impl Watched {
    /// Look at the file, away from the drawing thread.
    pub(in crate::workbench) fn look(mut self) -> Option<Self> {
        let seen = Stamp::read(&self.path)?;
        let is_new = self.seen.replace(seen) != Some(seen);
        is_new.then_some(self)
    }
}

impl Notebook {
    fn is_behind(&self, cx: &App) -> bool {
        self.behind.stale
            && !self.dirty
            && !self.disconnected
            && !self.is_busy(cx)
            && !self.cells.iter().any(|cell| cell.running)
    }
}

impl Workbench {
    fn books(&self) -> impl Iterator<Item = &Notebook> {
        self.tabs.iter().filter_map(|tab| match tab {
            Tab::Notebook(book) => Some(&**book),
            _ => None,
        })
    }

    pub(in crate::workbench) fn watched_notebooks(&self) -> Vec<Watched> {
        let books = self.books().filter_map(|book| {
            let path = book.path.as_ref().filter(|path| !crate::remote::is(path))?;
            Some(Watched {
                id: book.id.clone(),
                path: path.clone(),
                seen: book.behind.seen,
            })
        });
        books.collect()
    }

    pub(in crate::workbench) fn has_notebooks_behind(&self, cx: &App) -> bool {
        self.books().any(|book| book.is_behind(cx))
    }

    pub(in crate::workbench) fn notebooks_changed(&mut self, changed: Vec<Watched>) {
        for file in changed {
            if let Some(ix) = self.notebook_by_id(&file.id)
                && let Tab::Notebook(book) = &mut self.tabs[ix]
                && book.path.as_ref() == Some(&file.path)
            {
                book.behind.seen = file.seen;
                book.behind.stale = true;
            }
        }
    }

    /// Notebooks somewhere else may have another file now.
    pub(in crate::workbench) fn look_at_notebooks(&mut self, which: impl Fn(&Path) -> bool) {
        for tab in &mut self.tabs {
            if let Tab::Notebook(book) = tab
                && book
                    .path
                    .as_deref()
                    .is_some_and(|path| crate::remote::is(path) && which(path))
            {
                book.behind.stale = true;
            }
        }
    }

    /// Let notebooks follow their files. Those with changes or with cells that
    /// run have to wait.
    pub(in crate::workbench) fn follow_notebooks(&mut self, cx: &App) {
        let mut ids = vec![];
        for tab in &mut self.tabs {
            if let Tab::Notebook(book) = tab
                && book.is_behind(cx)
            {
                book.behind.stale = false;
                ids.push(book.id.clone());
            }
        }
        for id in ids {
            self.send(json!({"type":"notebook", "op":"follow", "id":id}));
        }
    }
}
