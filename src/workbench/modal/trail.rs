//! Go through the list that an extension was opened from, without the list.
use super::*;
use crate::registry::Listing;

#[derive(Clone, Debug)]
enum Row {
    Found(Box<Listing>),
    Local(String),
}

impl Row {
    fn is(&self, id: &str, local: bool) -> bool {
        match self {
            Self::Found(item) => !local && item.id == id,
            Self::Local(own) => local && own == id,
        }
    }
}

#[derive(Debug)]
pub(super) struct Trail {
    rows: Vec<Row>,
    at: usize,
}

impl Trail {
    fn new(rows: Vec<Row>, id: &str, local: bool) -> Option<Self> {
        let at = rows.iter().position(|row| row.is(id, local))?;
        (rows.len() > 1).then_some(Self { rows, at })
    }

    fn step(&self, forward: bool) -> Option<&Row> {
        let to = if forward {
            self.at + 1
        } else {
            self.at.checked_sub(1)?
        };
        self.rows.get(to)
    }
}

impl Workbench {
    /// Remember the list that this extension is in.
    pub(in crate::workbench) fn keep_trail(&mut self, id: &str, local: bool) {
        self.modal.trail = self
            .side_visible(Sidebar::Extensions)
            .then(|| self.extension_rows(id, local))
            .and_then(|rows| Trail::new(rows, id, local));
    }

    /// The shelf with this extension, first of all the one that opened it.
    fn extension_rows(&self, id: &str, local: bool) -> Vec<Row> {
        let selected = self.gallery.shelves.selected.as_ref();
        let picked = selected.filter(|(_, own)| own == id);
        (picked.map(|(shelf, _)| *shelf).into_iter())
            .chain(self.extension_shelves())
            .filter(|shelf| !shelf.recommends() && shelf.remote() != local)
            .map(|shelf| -> Vec<Row> {
                if local {
                    let ids = self.shelf_ids(shelf).into_iter();
                    return ids.map(|id| Row::Local(id.to_owned())).collect();
                }
                let items = self.shelf_listings(shelf).iter();
                items
                    .map(|item| Row::Found(Box::new(item.clone())))
                    .collect()
            })
            .find(|rows| rows.iter().any(|row| row.is(id, local)))
            .unwrap_or_default()
    }

    /// The place in the list, counted from one, and its length.
    pub(in crate::workbench) fn modal_trail(&self) -> Option<(usize, usize)> {
        let trail = self.modal.trail.as_ref()?;
        let ix = self.modal_tab()?;
        matches!(self.tabs[ix], Tab::Extension(_)).then_some((trail.at + 1, trail.rows.len()))
    }

    pub(super) fn follow_trail(&mut self, forward: bool, w: &mut Window, cx: &mut Context<Self>) {
        let trail = self.modal.trail.as_ref();
        match trail.and_then(|trail| trail.step(forward)).cloned() {
            Some(Row::Found(item)) => self.preview_listing(*item, w, cx),
            Some(Row::Local(id)) => self.preview_local(&id, w, cx),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_stay_in_the_list() {
        let rows = |ids: &[&str]| -> Vec<_> {
            ids.iter().map(|id| Row::Local((*id).to_owned())).collect()
        };
        assert!(Trail::new(rows(&["a.one"]), "a.one", true).is_none());
        assert!(Trail::new(rows(&["a.one", "a.two"]), "a.three", true).is_none());
        assert!(Trail::new(rows(&["a.one", "a.two"]), "a.one", false).is_none());
        let trail = Trail::new(rows(&["a.one", "a.two"]), "a.one", true).unwrap();
        assert!(trail.step(false).is_none());
        assert!(trail.step(true).unwrap().is("a.two", true));
    }
}
