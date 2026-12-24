//! What a comparison shows, for the desktop workflows.
use super::{rows::Item, *};
use crate::workbench::EditorState;

pub(in crate::workbench) struct Shown {
    pub split: bool,
    pub changes: usize,
    pub current: usize,
    pub rows: usize,
    pub hidden: Vec<usize>,
    pub moves: usize,
    pub original_side: bool,
    pub advanced: bool,
    pub too_large: bool,
    pub timed_out: bool,
    pub whitespace: bool,
    pub busy: bool,
}

/// Something in the list that the mouse can reach.
#[derive(Clone, Copy)]
pub(in crate::workbench) enum Spot {
    /// The button that takes a change back.
    Revert(usize),
    /// The three buttons in place of hidden lines.
    Hidden(usize, usize),
    /// The button that hides the lines of a region again.
    Fold(usize),
    /// The label of a moved block on the original or the modified side.
    Moved(usize, bool),
    /// The first code lens above a line of the original or the modified text.
    Lens(usize, bool),
    /// The first line of a change on one of the sides.
    Line(usize, bool),
    /// A button in the header, counted from the right.
    Tool(usize),
    /// The link in the header when only whitespace differs.
    Link,
}

impl DiffEditor {
    /// If the rows are the ones of this text in the modified side.
    pub(in crate::workbench) fn compared_with(&self, version: u64, saved: bool) -> bool {
        let right = self.right.as_ref();
        right.is_some_and(|right| right.compared.get() == Some((version, saved)))
    }

    pub(in crate::workbench) fn shown(&self) -> Shown {
        let state = &self.state;
        let model = state.model();
        let hidden = |region: &Region| region.hidden().len();
        Shown {
            split: state.layout() == Layout::Split,
            changes: model.changes.len(),
            current: state.current.get(),
            rows: state.rows.borrow().len(),
            hidden: state.regions.borrow().list.iter().map(hidden).collect(),
            moves: model.moves.len(),
            original_side: state.side.get() == Side::Old,
            advanced: model.rules.advanced,
            too_large: model.too_large,
            timed_out: model.timed_out,
            whitespace: model.whitespace,
            busy: state.wanted.get().is_some(),
        }
    }

    /// Where it is in the window, if the list is scrolled there.
    pub(in crate::workbench) fn spot(&self, spot: Spot) -> Option<(f32, f32)> {
        let state = &self.state;
        let (width, origin) = (f32::from(state.width.get()), state.origin.get());
        let header = |x: f32| Some((f32::from(origin.x) + x, f32::from(origin.y) - 15.));
        match spot {
            Spot::Tool(button) => return header(width - 17. - 28. * button as f32),
            Spot::Link => return header(150.),
            _ => {}
        }
        let model = state.model();
        let layout = state.layout();
        let rows = state.rows.borrow();
        let start = |change: usize| model.changes.get(change).map(|c| c.start(layout));
        let first = |region: usize| {
            let regions = state.regions.borrow();
            model.modified_row(regions.list.get(region)?.new, layout)
        };
        let index = (0..rows.len()).find(|&i| match (rows.item(i), spot) {
            (Item::Line { row, part: 0 }, Spot::Revert(change) | Spot::Line(change, _)) => {
                start(change) == Some(row)
            }
            (Item::Line { row, part: 0 }, Spot::Fold(region)) => first(region) == Some(row),
            (Item::Hidden(region), Spot::Hidden(wanted, _)) => region == wanted,
            (Item::Moved(block, side), Spot::Moved(wanted, old)) => {
                block == wanted && (side == Side::Old) == old
            }
            (Item::Lenses(lines), Spot::Lens(line, old)) => lines[usize::from(!old)] == Some(line),
            _ => false,
        })?;
        let middle = f32::from(state.middle());
        let x = match spot {
            Spot::Fold(_) => middle + f32::from(model.gutter()) + 10.,
            Spot::Revert(_) if layout == Layout::Split => middle - 12.,
            Spot::Revert(_) => width - 25.,
            Spot::Hidden(_, button) => 15. + 22. * button as f32,
            Spot::Moved(_, old) | Spot::Line(_, old) | Spot::Lens(_, old) if old => 90.,
            Spot::Lens(..) if layout == Layout::Unified => 110.,
            _ => middle + 90.,
        };
        let scroll = state.scroll.0.borrow();
        let y = scroll.base_handle.offset().y + px(LINE * (index as f32 + 0.5));
        (y > px(0.) && y < scroll.base_handle.bounds().size.height)
            .then(|| (f32::from(origin.x) + x, f32::from(origin.y + y)))
    }
}

impl DiffEditor {
    /// Where the line between the sides is in the window.
    pub(in crate::workbench) fn split_line(&self) -> Point<Pixels> {
        let middle = self.state.middle() + px(0.5);
        self.state.origin.get() + gpui::point(middle, px(LINE * 1.5))
    }

    /// The widths of both sides.
    pub(in crate::workbench) fn halves(&self) -> [f32; 2] {
        [Side::Old, Side::New].map(|side| self.state.area(side).size.width.into())
    }

    /// The lines below each row with code lenses.
    pub(in crate::workbench) fn lens_lines(&self) -> Vec<[Option<usize>; 2]> {
        let rows = self.state.rows.borrow();
        let lines = (0..rows.len()).filter_map(|index| match rows.item(index) {
            Item::Lenses(lines) => Some(lines),
            _ => None,
        });
        lines.collect()
    }

    /// Words of the original in a line of the modified text.
    pub(in crate::workbench) fn struck(&self, line: usize) -> Vec<String> {
        let model = self.state.model();
        if self.state.layout() == Layout::Split {
            return Vec::new();
        }
        let (text, places) = model.lost(line).join(&model.new.display(line, true));
        places.into_iter().map(|at| text[at].to_owned()).collect()
    }

    /// Whether languages answer about the texts.
    pub(in crate::workbench) fn known(&self) -> [bool; 2] {
        self.known.each_ref().map(Option::is_some)
    }

    /// The middle of a letter in one of the texts, if it is in view.
    pub(in crate::workbench) fn letter(
        &self,
        old: bool,
        line: usize,
        byte: usize,
    ) -> Option<Point<Pixels>> {
        let side = if old { Side::Old } else { Side::New };
        let start = self.state.place(side, line, byte)?;
        let end = self.state.place(side, line, byte + 1)?;
        Some(gpui::point(
            (start.x + end.x.max(start.x)) / 2.,
            start.y + px(LINE / 2.),
        ))
    }

    /// The editor of the modified text.
    pub(in crate::workbench) fn right_editor(&self) -> Option<&gpui::Entity<EditorState>> {
        Some(&self.right.as_ref()?.editor)
    }

    /// The number of a line in the editor of the modified text.
    pub(in crate::workbench) fn right_number(
        &self,
        line: usize,
        cx: &gpui::App,
    ) -> Option<Point<Pixels>> {
        let editor = self.right_editor()?.read(cx);
        let y = editor.row_bounds(line)?.center().y;
        Some(gpui::point(self.state.area(Side::New).left() + px(12.), y))
    }

    /// The side with the cursor and its place there.
    pub(in crate::workbench) fn cursor(&self, cx: &gpui::App) -> (bool, Pos) {
        let old = self.state.side.get() == Side::Old;
        if let Some(editor) = self.right_editor().filter(|_| !old) {
            let editor = editor.read(cx);
            return (old, Pos::at(editor.text(), editor.cursor()));
        }
        let doc = self.chosen_text().unwrap();
        (old, doc.current_selection(cx).1)
    }

    /// The colored parts of a line.
    pub(in crate::workbench) fn colors(
        &self,
        old: bool,
        line: usize,
        cx: &gpui::App,
    ) -> Vec<(Range<usize>, gpui::Hsla)> {
        let side = usize::from(!old);
        let text = self.texts().nth(side).unwrap().editor.read(cx).text();
        self.colors_in(side, text, line, cx)
    }

    pub(in crate::workbench) fn colors_in(
        &self,
        side: usize,
        text: &gpui_kit::component::input::Rope,
        line: usize,
        cx: &gpui::App,
    ) -> Vec<(Range<usize>, gpui::Hsla)> {
        let range = colors::line_range(text, line).unwrap();
        let theme = &cx.theme().highlight_theme;
        let styles = self.state.colors[side]
            .borrow_mut()
            .line(line, range, theme);
        let parts = styles.iter();
        parts
            .filter_map(|(at, style)| Some((at.clone(), style.color?)))
            .collect()
    }
}
