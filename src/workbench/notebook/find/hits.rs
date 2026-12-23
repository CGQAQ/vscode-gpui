//! The matches in a notebook: in which parts of a cell they can be, and which
//! one is next to a place.
use super::*;

/// The parts of a cell with text, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::workbench::notebook) enum Area {
    Text,
    /// Markdown as it is shown.
    Formatted,
    Output(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Hit {
    pub cell: u64,
    pub area: Area,
    pub range: Range<usize>,
}

/// Where to look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench::notebook) struct Filters {
    pub source: bool,
    pub formatted: bool,
    pub code: bool,
    pub outputs: bool,
}

/// The names of the filters in the menu, with a line in the middle.
pub(super) const NAMES: [&str; 4] = [
    "Markdown Source",
    "Rendered Markdown",
    "Code Cell Source",
    "Code Cell Output",
];

impl Filters {
    pub(super) fn read(setting: &serde_json::Map<String, Value>) -> Self {
        let is_on = |name| setting.get(name) != Some(&Value::Bool(false));
        Self {
            source: is_on("markupSource"),
            formatted: is_on("markupPreview"),
            code: is_on("codeSource"),
            outputs: is_on("codeOutput"),
        }
    }

    pub(super) fn all(self) -> [bool; 4] {
        [self.source, self.formatted, self.code, self.outputs]
    }

    pub(super) fn toggle(&mut self, index: usize) {
        let filter = match index {
            0 => &mut self.source,
            1 => &mut self.formatted,
            2 => &mut self.code,
            _ => &mut self.outputs,
        };
        *filter = !*filter;
    }

    /// Whether the text of a cell counts. Markdown has one text at a time:
    /// what is on the page, if both kinds are searched.
    pub(super) fn text(self, markup: bool, formatted: bool) -> bool {
        match markup {
            true => self.source && !(self.formatted && formatted),
            false => self.code,
        }
    }
}

/// The match to go on from after a search: the one at the same place, the next
/// one below it, or else the first one from the selected cell on.
pub(super) fn nearest(
    hits: &[Hit],
    order: &[u64],
    last: Option<&Hit>,
    focus: usize,
) -> Option<usize> {
    let place = |cell: u64| order.iter().position(|&handle| handle == cell);
    let from = last.and_then(|last| {
        let cell = place(last.cell)?;
        // The cell can show other text now, for example its source.
        let same = |hit: &Hit| (hit.cell, hit.area) == (last.cell, last.area);
        let stays = last.area == Area::Text || hits.iter().any(same);
        Some(match stays {
            true => (cell, last.area, last.range.start),
            false => (cell, Area::Text, 0),
        })
    });
    let from = from.unwrap_or((focus, Area::Text, 0));
    let after = hits.iter().position(|hit| {
        place(hit.cell).is_some_and(|cell| (cell, hit.area, hit.range.start) >= from)
    });
    after.or((!hits.is_empty()).then_some(0))
}

/// The match that a selection in the text of a cell is on.
pub(super) fn under(hits: &[Hit], cell: u64, range: &Range<usize>) -> Option<usize> {
    hits.iter().position(|hit| {
        let touches = hit.range.start <= range.end && hit.range.end >= range.start;
        hit.cell == cell && hit.area == Area::Text && touches
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(cell: u64, area: Area, start: usize) -> Hit {
        let range = start..start + 2;
        Hit { cell, area, range }
    }

    #[test]
    fn filters_follow_the_setting_and_the_menu() {
        let setting = json!({"markupSource": false, "codeOutput": false, "codeSource": 1});
        let mut filters = Filters::read(setting.as_object().unwrap());
        assert_eq!(filters.all(), [false, true, true, false]);
        filters.toggle(0);
        filters.toggle(1);
        assert_eq!(filters.all(), [true, false, true, false]);
        filters.toggle(2);
        filters.toggle(3);
        assert_eq!(filters.all(), [true, false, false, true]);
        assert_eq!(Filters::read(&Default::default()).all(), [true; 4]);
    }

    #[test]
    fn markdown_is_searched_as_it_is_shown() {
        let mut filters = Filters::read(&Default::default());
        assert!(!filters.text(true, true) && filters.text(true, false));
        assert!(filters.text(false, false));
        // Without the formatted text, the source of all cells counts.
        filters.formatted = false;
        assert!(filters.text(true, true));
        filters.source = false;
        filters.code = false;
        assert!(!filters.text(true, false) && !filters.text(false, false));
    }

    #[test]
    fn a_search_goes_on_from_the_last_match() {
        let order = [7, 3, 9];
        let hits = [
            hit(7, Area::Text, 4),
            hit(3, Area::Text, 0),
            hit(3, Area::Text, 10),
            hit(3, Area::Output(1), 2),
            hit(9, Area::Formatted, 0),
        ];
        let near = |last: Option<Hit>, focus| nearest(&hits, &order, last.as_ref(), focus);
        assert_eq!(near(None, 0), Some(0));
        assert_eq!(near(None, 1), Some(1));
        assert_eq!(near(Some(hit(3, Area::Text, 10)), 0), Some(2));
        assert_eq!(near(Some(hit(3, Area::Text, 11)), 0), Some(3));
        assert_eq!(near(Some(hit(3, Area::Output(1), 3)), 0), Some(4));
        // After the last one it starts at the top.
        assert_eq!(near(Some(hit(9, Area::Formatted, 1)), 0), Some(0));
        // The output or the formatted text of the last match is gone.
        assert_eq!(near(Some(hit(3, Area::Formatted, 9)), 0), Some(1));
        // The cell of the last match is gone.
        assert_eq!(near(Some(hit(1, Area::Text, 0)), 2), Some(4));
        assert_eq!(nearest(&[], &order, None, 0), None);
        assert_eq!(under(&hits, 3, &(11..11)), Some(2));
        assert_eq!(under(&hits, 9, &(0..0)), None);
    }
}
