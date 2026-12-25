//! What lists have in common: rows that stay at the top, long rows that
//! scroll to the side, and the text of a row for the keyboard.
use super::*;
use crate::workbench::locale::Tooltip;
use gpui::{
    Div, ListHorizontalSizingBehavior::Unconstrained, SharedString, Stateful, UniformList,
    anchored, deferred, div, px,
};
use list_commands::{List, ROW};

pub(super) const HOVER: &str = "list.showHover";
/// The same, or the text about the code at the cursor.
pub(super) const HOVER_ANY: &str = "workbench.action.showHover";
pub(super) const LEFT: &str = "list.scrollLeft";
pub(super) const RIGHT: &str = "list.scrollRight";
const WIDE: &str = "workbench.list.horizontalScrolling";

#[derive(Default)]
pub(super) struct Lists {
    pub pins: tree_pins::Pins,
    pub searches: tree_find::Searches,
    /// The row that shows its text without the mouse.
    hover: Option<(List, usize)>,
}

#[cfg(feature = "smoke")]
impl Lists {
    pub fn hovers(&self) -> bool {
        self.hover.is_some()
    }
}

impl Workbench {
    pub(super) fn dress(
        &self,
        list: List,
        rows: UniformList,
        cx: &mut Context<Self>,
    ) -> UniformList {
        let rows = match self.settings.get(WIDE, "") == true {
            true => rows
                .with_horizontal_sizing_behavior(Unconstrained)
                .with_width_from_item(self.widest(list)),
            false => rows,
        };
        let rows = self.list_guides(list, rows);
        let rows = self.pinned(list, rows, cx);
        match self.scroll_of(list) {
            Some(scroll) => rows.with_decoration(self.bars(scroll)),
            None => rows,
        }
    }

    /// The list measures one row only, so this guesses which is the longest.
    fn widest(&self, list: List) -> Option<usize> {
        let long = |text: &str| text.chars().count();
        let path = |path: &Path| {
            path.file_name()
                .map_or(0, |name| long(&name.to_string_lossy()))
        };
        let rows: Vec<usize> = match list {
            List::Files => {
                let rows = self.workspace.rows().iter();
                rows.map(|row| row.parts().map(|part| path(part) + 1).sum())
                    .collect()
            }
            List::Outline => {
                let state = &self.outline;
                let symbols = state
                    .rows
                    .iter()
                    .map(|row| &state.tree.item(row.item).symbol);
                let detail = |text: &Option<String>| text.as_deref().map_or(0, long);
                symbols
                    .map(|one| long(&one.name) + detail(&one.detail))
                    .collect()
            }
            List::Search => {
                let matches = &self.search.matches;
                let rows = self.found.results.rows().iter();
                rows.map(|row| match (&row.item, matches.get(row.hits.start)) {
                    (search::results::Item::Hit, Some(hit)) => long(&hit.text),
                    (_, Some(hit)) => long(&hit.path.to_string_lossy()),
                    _ => 0,
                })
                .collect()
            }
            List::Problems => {
                let rows = self.problem_view.tree.rows.iter();
                rows.map(|row| match row {
                    problems::Row::Marker { index, .. } | problems::Row::Line { index, .. } => {
                        long(&self.problems[*index].message)
                    }
                    problems::Row::Related { index, place, .. } => {
                        long(&self.problems[*index].related[*place].message)
                    }
                    problems::Row::File { first, .. } => {
                        long(&self.problems[*first].path.to_string_lossy())
                    }
                })
                .collect()
            }
            List::Tree(ix) => {
                let rows = self.trees[ix].0.rows.iter();
                rows.map(|row| long(&row.label) + row.description.as_deref().map_or(0, long))
                    .collect()
            }
            List::Changes => (0..self.changes.rows.len())
                .map(|row| long(&self.change_name(row)))
                .collect(),
            List::Listed(page) => (self.multi_diff(page).into_iter())
                .flat_map(|page| self.contents_widths(page))
                .collect(),
            List::Tests => {
                let items = self.testing.items.iter();
                items
                    .map(|item| long(&item.label) + item.description.as_deref().map_or(0, long))
                    .collect()
            }
            _ => vec![],
        };
        // A letter is about this wide.
        let deep = |row: usize| (self.indent_of(self.depth(list, row)) / 6.) as usize;
        (0..rows.len()).max_by_key(|row| rows[*row] + deep(*row))
    }

    /// Text that the mouse and `list.showHover` bring up.
    pub(super) fn tip(
        &self,
        line: Stateful<Div>,
        at: (List, usize),
        text: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let text = text.into();
        if text.is_empty() {
            return line;
        }
        let line = self.hover_tip(line, at, text.clone(), cx);
        line.tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
            .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
    }

    /// Text that only `list.showHover` brings up.
    pub(super) fn hover_tip(
        &self,
        line: Stateful<Div>,
        at: (List, usize),
        text: SharedString,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let shown = (self.lists.hover == Some(at))
            .then(|| self.key_hover(cx.new(|_| Tooltip::new(text)), cx));
        line.children(shown)
    }

    /// The same for a text that the extension host has.
    pub(super) fn asked_tip(
        &self,
        line: Stateful<Div>,
        at: (List, usize),
        ask: Value,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let tip = (self.lists.hover == Some(at)).then(|| self.key_tip(at));
        let shown = tip.flatten().map(|tip| self.key_hover(tip, cx));
        view::rich_tip::rich_tip(line, ask, cx).children(shown)
    }

    /// Shows a tooltip below its row.
    fn key_hover(&self, tip: impl IntoElement, cx: &mut Context<Self>) -> Div {
        let close = cx.listener(|app, _, _, cx| {
            app.lists.hover = None;
            cx.notify();
        });
        div().absolute().left(px(16.)).top(px(ROW)).child(
            deferred(
                anchored().snap_to_window_with_margin(px(4.)).child(
                    div()
                        .id("list-hover")
                        .occlude()
                        .child(tip)
                        .on_mouse_down_out(close),
                ),
            )
            .with_priority(2),
        )
    }

    pub(super) fn show_list_hover(&mut self, list: List, cx: &mut Context<Self>) -> bool {
        if !list.has_tips() {
            return false;
        }
        let row = self.lines(list).1;
        self.lists.hover = row.map(|row| (list, row));
        if let Some(at) = self.lists.hover {
            self.open_key_tip(at, cx);
        }
        if let (Some(row), Some(scroll)) = (row, self.scroll_of(list)) {
            scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        cx.notify();
        row.is_some()
    }

    /// The next key takes the text away. Escape does nothing else.
    pub(super) fn hide_list_hover(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let shown = self.lists.hover.take().is_some() | self.terminals.hover.take().is_some();
        if shown {
            cx.notify();
        }
        shown && key == "escape"
    }
}
