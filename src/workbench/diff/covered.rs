//! What tests have run in the files of a comparison. The colors are behind the
//! numbers of the lines and, if the user wants that, behind the text.
use super::*;
use crate::{
    theme,
    workbench::{
        Tab,
        coverage::{Hits, Part, Place, Seat, tint},
    },
};
use gpui::{App, pattern_slash, rgba};
use std::path::PathBuf;

/// The files of both sides.
#[derive(Default)]
pub(super) struct Covered {
    pub hits: [Option<Rc<Hits>>; 2],
    /// Whether the text has colors too.
    pub inline: bool,
}

impl DiffEditor {
    /// A file that a side shows without an editor for changes.
    fn file_of(&self, side: Side) -> Option<PathBuf> {
        match side {
            Side::New if self.is_live() => None,
            Side::New => commands::file_uri(&self.modified),
            Side::Old => commands::file_uri(&self.original),
        }
    }

    pub(super) fn coverage(&self, app: &Workbench) -> Covered {
        let hits = Side::BOTH.map(|side| match (side, &self.right) {
            (Side::New, Some(right)) => app.coverage.hits(&right.editor).cloned(),
            _ => app.covered_side((self.version, side.index())).cloned(),
        });
        Covered {
            hits,
            inline: app.coverage.inline,
        }
    }
}

impl Workbench {
    /// The files whose text is in a comparison on the screen and can't change
    /// there. The last number tells their texts apart.
    pub(in crate::workbench) fn compared_files(&self) -> Vec<(Seat, PathBuf, usize)> {
        let groups = (0..self.groups.len()).filter(|&group| !self.groups.hides(group));
        let tabs = groups.filter_map(|group| self.tabs.get(self.groups.selected(group)?));
        let mut shown = Vec::new();
        for tab in tabs {
            match tab {
                Tab::Diff(diff, _) if diff.cells.is_none() => shown.push(&**diff),
                Tab::Changes(page) => shown.extend(page.list.on_screen()),
                _ => {}
            }
        }
        let sides = shown.into_iter().flat_map(|diff| {
            Side::BOTH.into_iter().filter_map(move |side| {
                let text = std::ptr::from_ref(diff.state.source(side)).addr();
                Some(((diff.version, side.index()), diff.file_of(side)?, text))
            })
        });
        sides.collect()
    }

    /// Whether a side has the text of its file.
    pub(in crate::workbench) fn is_compared_text(&self, (version, side): Seat, text: &str) -> bool {
        self.comparison(version).is_some_and(|diff| {
            let source = diff.state.source(Side::BOTH[side]);
            sides::plain(&source.text) == *text
        })
    }
}

/// The color behind the number of a line.
pub(super) fn number(hits: &Hits, line: usize, cx: &App) -> Option<Div> {
    let line = hits.lines.get(&line)?;
    let [covered, missing] =
        [Part::Covered, Part::Missing].map(|part| rgba(tint(cx, part, Place::Gutter)));
    // A solid color would hide the number.
    let contrast = cx.global::<theme::Active>().kind.starts_with("hc");
    let place = div().absolute().left_0().top_0().bottom_0();
    let place = if contrast {
        place.w(px(5.))
    } else {
        place.w_full()
    };
    Some(match (line.covered, line.missing) {
        (false, false) => return None,
        (true, false) => place.bg(covered),
        (false, true) => place.bg(missing),
        (true, true) => {
            let stripes = div().size_full().bg(pattern_slash(missing, 3., 3.));
            place.bg(covered).child(stripes)
        }
    })
}
