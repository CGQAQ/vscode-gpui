//! What a comparison shows, for the desktop workflows.
use super::{rows::Item, *};
use crate::{host::review_comments::Key, workbench::EditorState};
use gpui::{Bounds, Point, point};
use gpui_kit::component::input::RopeExt as _;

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
    pub limited: bool,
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
    /// The button in this label that compares the block alone.
    CompareMove(usize, bool),
    /// The first code lens above a line of the original or the modified text.
    Lens(usize, bool),
    /// The first line of a change on one of the sides.
    Line(usize, bool),
    /// A button in the header, counted from the right.
    Tool(usize),
    /// The link in the header when only whitespace differs.
    Link,
}

impl Workbench {
    /// Show both sides of a comparison as texts to read, as those of a commit.
    pub(in crate::workbench) fn read_comparisons_only(&mut self, on: bool) {
        self.rights.1 = on;
    }
}

impl DiffEditor {
    /// The texts of extensions between the letters of the modified side, with
    /// their lines.
    pub fn drawn_texts(&self) -> Vec<(usize, gpui::Bounds<gpui::Pixels>)> {
        let strips = self.state.strips.borrow();
        let mine = strips.iter().filter(|strip| strip.side == Side::New);
        let notes =
            mine.flat_map(|strip| strip.notes.iter().map(|(_, area, _)| (strip.line, *area)));
        notes.collect()
    }

    /// The rows above the place of the comparison. A file in a list has none.
    fn above(&self) -> f32 {
        let is_listed = self.state.outer.borrow().is_some();
        if is_listed { 0. } else { self.state.top() }
    }

    /// The discussions between the rows, with their sides and places.
    pub fn review_areas(&self) -> Vec<(bool, Key, Bounds<Pixels>)> {
        let state = &self.state;
        let (top, tall) = (self.above(), px(state.tall()));
        let all = state.rows.borrow().reviews().into_iter();
        all.map(|(review, rows)| {
            let area = state.area(review.side);
            let at = |row: usize| area.top() + tall * (row as f32 - top);
            let start = point(area.left(), at(rows.start));
            let frame = Bounds::from_corners(start, point(area.right(), at(rows.end)));
            (review.side == Side::New, review.key, frame)
        })
        .collect()
    }

    /// The middle of the icon for discussions beside a line. The sides are
    /// beside each other.
    pub fn review_button(&self, is_new: bool, line: usize) -> Option<Point<Pixels>> {
        let state = &self.state;
        let (model, layout) = (state.model(), state.layout());
        let (side, row) = match is_new {
            true => (Side::New, model.modified_row(line, layout)?),
            false => (Side::Old, model.original_row(line, layout)?),
        };
        let row = state.rows.borrow().display(row) as f32 + 0.5 - self.above();
        let area = state.area(side);
        let (before, wide) = state.mark_lanes();
        let x = area.left() + before + wide / 2.;
        Some(point(x, area.top() + px(state.tall()) * row))
    }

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
            limited: model.limited,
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
            (Item::Moved(_), Spot::Moved(wanted, old) | Spot::CompareMove(wanted, old)) => {
                self.label_row(wanted, old) == Some(i)
            }
            (Item::Lenses(lines), Spot::Lens(line, old)) => lines[usize::from(!old)] == Some(line),
            _ => false,
        })?;
        let middle = f32::from(state.middle());
        let x = match spot {
            Spot::Fold(_) => middle + f32::from(model.gutter(options::USUAL)) + 10.,
            Spot::Revert(_) if layout == Layout::Split => middle - self.lanes() - 12.,
            Spot::CompareMove(_, old) => self.compare_button(old),
            Spot::Moved(_, old) => self.compare_button(old) + 40.,
            Spot::Revert(_) => width - 25.,
            Spot::Hidden(_, button) => 15. + 22. * button as f32,
            Spot::Line(_, old) | Spot::Lens(_, old) if old => 90.,
            Spot::Lens(..) if layout == Layout::Unified => 110.,
            _ => middle + 90.,
        };
        let scroll = state.scroll.0.borrow();
        let y = scroll.base_handle.offset().y + px(self.state.tall() * (index as f32 + 0.5));
        (y > px(0.) && y < scroll.base_handle.bounds().size.height)
            .then(|| (f32::from(origin.x) + x, f32::from(origin.y + y)))
    }
}

impl DiffEditor {
    /// Where the line between the sides is in the window.
    pub(in crate::workbench) fn split_line(&self) -> Point<Pixels> {
        let middle = self.state.middle() + px(0.5);
        self.state.origin.get() + gpui::point(middle, px(self.state.tall() * 1.5))
    }

    /// The widths of both sides.
    pub(in crate::workbench) fn halves(&self) -> [f32; 2] {
        [Side::Old, Side::New].map(|side| self.state.area(side).size.width.into())
    }

    /// The space for the arrows of moved code.
    pub(in crate::workbench) fn lanes(&self) -> f32 {
        let state = &self.state;
        state.lanes(&state.model(), state.layout()).into()
    }

    /// The row in the list with the label of a moved block.
    pub(in crate::workbench) fn label_row(&self, block: usize, old: bool) -> Option<usize> {
        let rows = self.state.rows.borrow();
        (0..rows.len()).find(|&row| match rows.item(row) {
            Item::Moved(blocks) => blocks[usize::from(!old)] == Some(block),
            _ => false,
        })
    }

    /// Where the button in such a label is, from the left of the comparison.
    pub(in crate::workbench) fn compare_button(&self, old: bool) -> f32 {
        let state = &self.state;
        let numbers = f32::from(state.model().gutter(options::USUAL)) + line::SIGN + 9.;
        let left = if old {
            0.
        } else {
            f32::from(state.middle()) + 1.
        };
        left + numbers
    }

    /// The moved block with the cursor, and the one that is compared alone.
    pub(in crate::workbench) fn moving(&self) -> (Option<usize>, Option<usize>) {
        (self.state.moving.active(), self.state.model().compared)
    }

    /// Whether the changes have a button that takes them back.
    pub(in crate::workbench) fn takes_back(&self) -> bool {
        self.reverts()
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

    /// The size of the letters, the height of a line and the width of a tab.
    pub(in crate::workbench) fn look(&self) -> (f32, f32, usize) {
        let options = self.state.options.get();
        (options.size, options.tall, options.tab)
    }

    /// How many brackets of a line have a color, and which ones have a frame.
    pub(in crate::workbench) fn brackets(
        &self,
        old: bool,
        line: usize,
        cx: &gpui::App,
    ) -> (usize, Vec<Range<usize>>) {
        let side = usize::from(!old);
        let doc = self.text(Side::BOTH[side]).unwrap();
        let editor = doc.editor.read(cx);
        let range = colors::line_range(editor.text(), line).unwrap();
        let known = self.state.brackets[side].borrow();
        let Some(brackets) = known.as_ref() else {
            return Default::default();
        };
        let colors = crate::workbench::brackets::Colors::read(cx);
        let pairs = brackets.at_cursors(&editor.selections()).into_iter();
        let inside = pairs
            .filter(|at| old == (self.state.side.get() == Side::Old) && range.contains(&at.start));
        (
            brackets.styles(&range, &colors).len(),
            inside
                .map(|at| at.start - range.start..at.end - range.start)
                .collect(),
        )
    }

    /// Whether the brackets of this side have been found.
    pub(in crate::workbench) fn knows_brackets(&self, old: bool) -> bool {
        let known = self.state.brackets[usize::from(!old)].borrow();
        known.as_ref().is_some_and(|brackets| !brackets.is_empty())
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
            start.y + px(self.state.tall() / 2.),
        ))
    }

    /// The same, also in a side that has an editor.
    pub(in crate::workbench) fn letter_in(
        &self,
        old: bool,
        line: usize,
        byte: usize,
        cx: &gpui::App,
    ) -> Option<Point<Pixels>> {
        let side = if old { Side::Old } else { Side::New };
        let Some(right) = self.right_on(side) else {
            return self.letter(old, line, byte);
        };
        let editor = right.editor.read(cx);
        let at = editor.text().line_start_offset(line) + byte;
        Some(editor.range_to_bounds(&(at..at + 1))?.center())
    }

    /// The editor of one of the texts.
    pub(in crate::workbench) fn right_editor(&self) -> Option<&gpui::Entity<EditorState>> {
        Some(&self.right.as_ref()?.editor)
    }

    /// The number of a line in that editor.
    pub(in crate::workbench) fn right_number(
        &self,
        line: usize,
        cx: &gpui::App,
    ) -> Option<Point<Pixels>> {
        let right = self.right.as_ref()?;
        let y = right.editor.read(cx).row_bounds(line)?.center().y;
        let left = self.state.area(right.side).left();
        Some(gpui::point(left + px(12.), y))
    }

    /// The side with the cursor and its place there.
    pub(in crate::workbench) fn cursor(&self, cx: &gpui::App) -> (bool, Pos) {
        let side = self.state.side.get();
        let old = side == Side::Old;
        if let Some(right) = self.right_on(side) {
            let editor = right.editor.read(cx);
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
        let text = self.text(Side::BOTH[side]).unwrap().editor.read(cx).text();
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

/// How a comparison is scrolled, in pixels.
#[derive(Debug)]
pub(in crate::workbench) struct Scrolled {
    /// The place of the lines, from the upper edge of the window.
    pub top: f32,
    pub height: f32,
    pub tall: f32,
    pub down: f32,
    pub most: f32,
    pub across: f32,
    /// The editor of a side, if there is one.
    pub live: Option<(f32, f32)>,
    /// Empty rows after the last line.
    pub after: usize,
    pub glides: bool,
}

impl DiffEditor {
    pub(in crate::workbench) fn scrolled(&self, cx: &gpui::App) -> Scrolled {
        let state = &self.state;
        let handle = state.scroll.0.borrow().base_handle.clone();
        let live = self.right.as_ref().map(|right| {
            let offset = right.editor.read(cx).scroll_offset();
            (-f32::from(offset.x), -f32::from(offset.y))
        });
        Scrolled {
            top: handle.bounds().top().into(),
            height: handle.bounds().size.height.into(),
            tall: state.tall(),
            down: -f32::from(handle.offset().y),
            most: handle.max_offset().y.into(),
            across: state.horizontal.get().into(),
            live,
            after: state.after.get(),
            glides: state.glides(),
        }
    }

    /// Other places of the selected text in a side, and whether tests have run
    /// in its file.
    pub(in crate::workbench) fn behind(&self, old: bool, app: &Workbench) -> (usize, bool) {
        let side = if old { Side::Old } else { Side::New };
        let live = self.right_on(side);
        let still = || self.text(side).map(|doc| &doc.editor);
        let editor = live.map(|right| &right.editor).or_else(still);
        let same = editor.map_or(0, |editor| app.echoes.shown(editor.entity_id()).len());
        (same, self.coverage(app).hits[side.index()].is_some())
    }
}
