//! What the tab shows and where, for the desktop workflows.
use super::*;

/// A file in sight.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Sight {
    pub name: String,
    pub kind: String,
    /// `None` while it is read, and for files that are no text.
    pub changes: Option<usize>,
    pub trouble: Option<String>,
    pub binary: bool,
    pub collapsed: bool,
    pub top: f32,
    pub height: f32,
}

#[derive(Clone, Copy)]
pub(in crate::workbench) enum Spot {
    /// The button at the left of the header.
    Fold,
    Name,
    /// The button at the right end.
    Open,
    /// One of the buttons before it, counted from the right.
    Act(usize),
    /// The empty part of the header.
    Header,
    /// A row of the comparison, on the modified side.
    Row(usize),
    /// The button that takes a change back.
    Revert(usize),
    /// The button that compares a moved block alone, on the original or the
    /// modified side.
    CompareMove(usize, bool),
    /// A line of the Accessible Diff Viewer.
    Viewer(usize),
}

impl Workbench {
    /// The rows of the list: `>` for the cursor, `*` for the file in sight,
    /// `+` for a closed and `-` for an open folder.
    pub fn listed_files(&self) -> Vec<String> {
        let Some(page) = self.active_multi_diff() else {
            return vec![];
        };
        let rows = self.contents_rows(page);
        let rows = rows.iter().filter_map(|row| {
            let place = page.place_of(row)?;
            let cursor = if page.has_cursor(&place) { '>' } else { ' ' };
            let current = if page.is_current(&place) { '*' } else { ' ' };
            let name = match row.open {
                Some(true) => format!("-{}", row.names),
                Some(false) => format!("+{}", row.names),
                None => {
                    let kind = page.list.files[row.item].entry.kind();
                    format!("{} {}", page.name(row.item), kind.letter().0)
                }
            };
            Some(format!("{cursor}{current}{}{name}", "  ".repeat(row.depth)))
        });
        rows.collect()
    }
}

impl Page {
    fn name(&self, ix: usize) -> String {
        document::name(Path::new(path_of(self.list.files[ix].entry.uri())))
    }

    pub fn sight(&self) -> Vec<Sight> {
        let shown = self.list.track.shown();
        let sight = shown.into_iter().map(|(ix, top)| {
            let file = &self.list.files[ix];
            let trouble = match &file.body {
                Body::Failed(why) => Some(why.clone()),
                _ => None,
            };
            Sight {
                name: self.name(ix),
                kind: format!("{:?}", file.entry.kind()),
                changes: file.text().map(|diff| diff.state.model().changes.len()),
                trouble,
                binary: matches!(file.body, Body::Binary),
                collapsed: file.collapsed.get(),
                top: top as f32,
                height: self.list.track.height(ix),
            }
        });
        sight.collect()
    }

    /// Every file with what happened to it, also those that are not in sight.
    pub fn all(&self) -> Vec<String> {
        let files = self.list.files.iter().enumerate();
        let files = files.map(|(ix, file)| format!("{:?} {}", file.entry.kind(), self.name(ix)));
        files.collect()
    }

    /// The comparison of a file that was read.
    pub fn text_of(&self, name: &str) -> Option<&DiffEditor> {
        let ix = (0..self.list.files.len()).find(|ix| self.name(*ix) == name)?;
        self.list.files[ix].text()
    }

    /// The file whose modified side is an editor.
    pub fn typed(&self) -> Option<&DiffEditor> {
        self.list.live().filter(|diff| diff.is_live())
    }

    /// What a file that was read becomes.
    pub fn after(&self, name: &str) -> Option<&str> {
        Some(self.text_of(name)?.new_text())
    }

    /// Whether something in sight is still read.
    pub fn busy(&self) -> bool {
        let shown = self.list.track.shown();
        self.list.goal.get().is_some()
            || shown.iter().any(|(ix, _)| {
                let file = &self.list.files[*ix];
                let unread = matches!(file.body, Body::Unknown) && !file.collapsed.get();
                unread || file.loading.get().is_some()
            })
    }

    /// The number of files that were read.
    pub fn read(&self) -> usize {
        let read = |file: &&File| !matches!(file.body, Body::Unknown);
        self.list.files.iter().filter(read).count()
    }

    /// The chosen file and the change at its cursor.
    pub fn cursor(&self) -> Option<(String, usize)> {
        let ix = self.list.position(self.list.active.get()?)?;
        let state = &self.list.files[ix].text()?.state;
        Some((self.name(ix), state.current.get()))
    }

    pub fn split(&self) -> Option<bool> {
        Some(self.list.chosen()?.state.layout() == Layout::Split)
    }

    pub fn spot(&self, name: &str, spot: Spot, look: view::Look) -> Option<(f32, f32)> {
        let shown = self.list.track.shown();
        let (ix, y) = shown.into_iter().find(|(ix, _)| self.name(*ix) == name)?;
        let y = y as f32;
        let view = self.list.track.view.get();
        let (left, right) = look.sides(f32::from(view.size.width));
        let header = look.header(y, self.list.track.height(ix)) + look.head / 2. + 2.;
        let row = |row: usize| {
            let state = &self.list.files[ix].text()?.state;
            let rows = state.rows.borrow();
            Some(y + look.head + (rows.display(row) as f32 + 0.5) * state.tall())
        };
        let middle = (left + right) / 2.;
        let half = || {
            let state = &self.list.files[ix].text()?.state;
            Some(f32::from(
                state.origin.get().x + state.middle() - view.origin.x,
            ))
        };
        let (x, y) = match spot {
            Spot::Fold => (left + 17., header),
            Spot::Name => (left + 66., header),
            Spot::Open => (right - 20., header),
            Spot::Act(at) => (right - 20. - 28. * (at + 1) as f32, header),
            Spot::Header => (right - 90., header),
            Spot::Row(at) => (half()? + 90., row(at)?),
            Spot::Viewer(at) => (
                middle,
                y + look.head + (at as f32 + 0.5) * self.list.files[ix].text()?.state.tall(),
            ),
            Spot::CompareMove(block, old) => {
                let diff = self.list.files[ix].text()?;
                let row = diff.label_row(block, old)? as f32 + 0.5;
                let left = f32::from(diff.state.origin.get().x - view.origin.x);
                (
                    left + diff.compare_button(old),
                    y + look.head + row * diff.state.tall(),
                )
            }
            Spot::Revert(change) => {
                let model = self.list.files[ix].text()?.state.model();
                let start = model.changes.get(change)?.start(Layout::Split);
                (half()? - 12.5, row(start)?)
            }
        };
        let origin = view.origin;
        (y > 0. && y < f32::from(view.size.height))
            .then(|| (f32::from(origin.x) + x, f32::from(origin.y) + y))
    }

    /// Where the rows of the list of files are, if it is shown.
    pub fn listed(&self) -> Option<gpui::Bounds<Pixels>> {
        let shown = self.contents.shown.get();
        shown.then(|| self.contents.scroll.0.borrow().base_handle.bounds())
    }

    pub fn middle(&self) -> gpui::Point<Pixels> {
        self.list.track.view.get().center()
    }
}
