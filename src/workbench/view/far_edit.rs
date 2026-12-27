//! A box beside the cursor for a suggested change outside of the screen or in
//! another file: its line, the symbol around it or the name of the file, and
//! which way it is.
use super::inline_edit::expand;
use super::*;
use crate::workbench::{diff::colors::Colored, inline::edits};
use edits::{Change, Step};
use gpui::{
    AnyElement, App, Bounds, HighlightStyle, Hsla, Pixels, Point, Styled as _, StyledText,
    combine_highlights, point, rgba,
};
use gpui_kit::component::input::RopeExt as _;
use host::InlineChange;
use std::ops::Range;

const DOWN: char = '\u{ea9a}';
const UP: char = '\u{eaa1}';
const AWAY: char = '\u{ea9c}';
/// How wide the box can be: in free space, over text, and at least.
const FREE: f32 = 425.;
const OVER: f32 = 375.;
const LEAST: f32 = 250.;
/// How many lines away from the cursor it can be.
const NEAR: usize = 5;
/// Its border, and the space around its text.
const EDGE: f32 = 5.;
const BAR: f32 = 20.;

/// A part of a text with the colors of its letters.
type Styled = (String, Vec<(usize, HighlightStyle)>);

pub(super) struct Far {
    /// The line that had the cursor when the change came.
    pub from: usize,
    arrow: char,
    rows: Vec<(usize, Styled)>,
    /// The columns that change, in one of the rows.
    changed: Range<usize>,
    /// The symbol around it or its file, with an icon.
    around: Option<(AnyElement, String)>,
    label: &'static str,
    name: String,
}

/// Which lines of a text the box shows, where it changes first, and whether
/// this is the old text.
fn lines(what: &InlineChange, count: usize, around: usize) -> (Range<usize>, usize, bool) {
    let is_old = what.only_removes();
    let line = match what.changes.first() {
        None => what.target[0].line,
        Some(change) if is_old => change.old[0].line,
        Some(change) => what.start + change.new[0].line,
    };
    let line = line.min(count.saturating_sub(1));
    let rows = line.saturating_sub(around)..(line + around + 1).min(count);
    (rows, line, is_old)
}

/// The columns of a line without its first ones.
fn without(skip: usize, (text, runs): &Styled) -> Styled {
    let from = text.char_indices().nth(skip).map_or(text.len(), |at| at.0);
    let mut left = from;
    let mut rest = vec![];
    for (len, style) in runs {
        let cut = left.min(*len);
        left -= cut;
        if *len > cut {
            rest.push((len - cut, *style));
        }
    }
    (text[from..].to_owned(), rest)
}

/// The first column to show, so that the change is in the box: that of the
/// text, or a later one for a long line.
fn first(indent: usize, changed: &Range<usize>, columns: usize) -> usize {
    let end = changed.end.min(changed.start + columns * 4 / 5);
    match end > indent + columns {
        true => (end - columns).min(changed.start),
        false => indent.min(changed.start),
    }
}

/// Where a box fits beside the text, as near to a row as possible. Each row
/// has its top and the right end of its text.
fn free(
    rows: &[(Pixels, Pixels)],
    at: usize,
    (row, height): (Pixels, Pixels),
    area: Bounds<Pixels>,
) -> Option<Point<Pixels>> {
    let place = |ix: usize| {
        let top = rows.get(ix)?.0;
        let bottom = top + height;
        let last = rows.last()?.0 + row;
        if top < area.top() || bottom > area.bottom().min(last) {
            return None;
        }
        let beside = rows.iter().enumerate();
        let beside = beside.filter(|(_, (y, _))| *y < bottom && *y + row > top);
        let ends = beside.map(|(ix, (_, end))| *end + px(if ix == at { 40. } else { 20. }));
        let left = ends.fold(area.left(), Pixels::max);
        (area.right() - left >= px(LEAST)).then(|| point(left, top))
    };
    (0..rows.len()).find_map(|away| place(at + away).or_else(|| place(at.checked_sub(away)?)))
}

impl Workbench {
    /// What the box says, if the settings want one.
    pub(super) fn far_edit(
        &self,
        change: &Change,
        step: Option<Step>,
        tab: usize,
        cx: &App,
    ) -> Option<Far> {
        if change.jumped() || self.change_setting(change, edits::FAR) == false {
            return None;
        }
        let what = &change.what;
        let around = self.change_setting(change, edits::AROUND).as_u64();
        let around = around.unwrap_or(0).min(10) as usize;
        let text = change.text(cx);
        let is_old = what.only_removes();
        let count = match is_old {
            true => text.lines_len(),
            false => text.lines_len() + what.lines.len() - what.count.min(what.lines.len()),
        };
        let (rows, line, _) = lines(what, count, around);
        let of = |row: usize| -> String {
            let new = row.checked_sub(what.start).filter(|_| !is_old);
            if let Some(line) = new.and_then(|row| what.lines.get(row)) {
                return line.clone();
            }
            let row = match new {
                Some(_) => row + what.count - what.lines.len(),
                None => row,
            };
            match row < text.lines_len() {
                true => (text.slice_line(row).to_string())
                    .trim_end_matches(['\r', '\n'])
                    .to_owned(),
                false => String::new(),
            }
        };
        let old = ("diffEditor.removedTextBackground", 0xff000033, 0xff000033);
        let new = ("diffEditor.insertedTextBackground", 0x9ccc2c33, 0x9ccc2c40);
        let mark = if is_old { old } else { new };
        let mark: Hsla = rgba(theme::ink(cx, mark.0, mark.1, mark.2)).into();
        let marked = HighlightStyle {
            background_color: Some(mark),
            ..Default::default()
        };
        let marks = |row: usize, line: &str| -> Vec<Colored> {
            let places = what.changes.iter().map(|change| match is_old {
                true => change.old,
                false => change.new.map(|at| Pos {
                    line: at.line + what.start,
                    ..at
                }),
            });
            let at = |pos: Pos, usual| match pos.line == row {
                true => inline_edit::byte_at(line, pos.character),
                false => usual,
            };
            let places = places.filter(|[from, to]| (from.line..=to.line).contains(&row));
            let places = places.map(|[from, to]| at(from, 0)..at(to, line.len()));
            let places = places.filter(|place| !place.is_empty());
            places.map(|place| (place, marked)).collect()
        };
        let mut changed = 0..0;
        let mut name = String::new();
        let rows = rows.map(|row| {
            let text = of(row);
            let marks = marks(row, &text);
            if row == line {
                let columns = |to: usize| expand(&text, 0..to, tab, &[]).0.chars().count();
                changed = match marks.first() {
                    Some((place, _)) => columns(place.start)..columns(place.end),
                    None => {
                        let at = inline_edit::byte_at(&text, what.target[0].character);
                        columns(at)..columns(at)
                    }
                };
                name = text.trim().to_owned();
            }
            let colors = self.inline.tint.row(row, cx);
            let styles: Vec<_> = combine_highlights(colors.iter().cloned(), marks).collect();
            (row + 1, expand(&text, 0..text.len(), tab, &styles))
        });
        let rows: Vec<_> = rows.collect();
        let target = what.target[0];
        let has_tab = step == Some(Step::Jump) && !self.tab_focus.on;
        let label = match (has_tab, &what.file) {
            (true, None) => "Tab to jump",
            (true, Some(_)) => "Tab to open",
            (false, None) => "Go to suggestion",
            (false, Some(_)) => "Go to file",
        };
        let around = match &what.file {
            Some(file) => {
                let icon = self.file_icons.file(&file.path, &file.language, cx);
                let file = file.path.file_name().unwrap_or(file.path.as_os_str());
                Some((icon, file.to_string_lossy().into_owned()))
            }
            None => self.symbol_around(change, target, cx),
        };
        Some(Far {
            from: change.from,
            arrow: match &what.file {
                Some(_) => AWAY,
                None if target.line > change.from => DOWN,
                None => UP,
            },
            rows,
            changed,
            around,
            label,
            name,
        })
    }

    /// The outermost symbol at a place, as breadcrumbs know it.
    fn symbol_around(&self, change: &Change, at: Pos, cx: &App) -> Option<(AnyElement, String)> {
        let path = change.path()?;
        let pane = self.crumbs.of(path)?;
        let item = *pane.tree.path_at(at, &|_| false).first()?;
        let symbol = &pane.tree.item(item).symbol;
        let color = symbol.color(theme::palette(cx).dim, cx);
        let glyph = symbol.glyph().unwrap_or(icons::INFO);
        let icon = icon(glyph, 14., color).into_any_element();
        Some((icon, symbol.name.clone()))
    }
}

impl Far {
    pub fn height(&self, row: Pixels) -> Pixels {
        row * self.rows.len() as f32 + px(BAR + 2. * EDGE)
    }

    /// Where the box is, and how wide it can be.
    fn place(
        &self,
        rows: &[(usize, Pixels, Pixels)],
        row: Pixels,
        area: Bounds<Pixels>,
    ) -> Option<(Point<Pixels>, Pixels)> {
        let at = rows.iter().position(|(line, ..)| *line == self.from)?;
        let height = self.height(row);
        let places: Vec<_> = rows.iter().map(|(_, top, end)| (*top, *end)).collect();
        if let Some(place) = free(&places, at, (row, height), area) {
            let room = area.right() - place.x;
            let before = (room - px(LEAST) - px(10.)).clamp(px(0.), px(10.));
            let width = (room - before - px(10.)).min(px(FREE));
            return Some((point(place.x + before, place.y), width));
        }
        let width = (area.size.width - px(20.)).min(px(OVER));
        let below = places[at].0 + row * 2. + px(10.);
        let top = match below + height <= area.bottom() {
            true => below,
            false => places[at].0 - height - px(10.),
        };
        (width >= px(100.)).then(|| (point(area.right() - width - px(10.), top), width))
    }

    /// The box in an editor whose lines near the cursor are given: their tops
    /// and the right ends of their texts.
    pub fn draw(
        &mut self,
        rows: &[(usize, Pixels, Pixels)],
        (cell, row_height): (Pixels, Pixels),
        area: Bounds<Pixels>,
        (letters, line): (&fonts::Letters, Hsla),
        cx: &App,
    ) -> Option<(Point<Pixels>, Pixels, Stateful<Div>)> {
        let (place, widest) = self.place(rows, row_height, area)?;
        let colors = theme::palette(cx);
        let gray = theme::color(cx, "editorLineNumber.foreground", 0x6e7681, 0x6e7681);
        let digits = self
            .rows
            .last()
            .map_or(1, |(number, _)| number.ilog10() + 1);
        let numbers = cell * (digits as f32 + 2.);
        let room = widest - numbers - px(2. * EDGE);
        let indents = self.rows.iter().filter_map(|(_, (text, _))| {
            let indent = text.chars().take_while(|ch| *ch == ' ').count();
            (indent < text.chars().count()).then_some(indent)
        });
        let columns = ((room / cell) as usize).max(1);
        let skip = first(indents.min().unwrap_or(0), &self.changed, columns);
        let rows: Vec<_> = (self.rows.iter())
            .map(|(number, line)| (*number, without(skip, line)))
            .collect();
        let longest = rows.iter().map(|(_, (text, _))| text.chars().count());
        let wanted = cell * longest.max().unwrap_or(0) as f32 + numbers + px(2. * EDGE);
        let width = wanted.max(px(LEAST)).min(widest);
        let numbered = rows.into_iter().map(|(number, (text, runs))| {
            let mut at = 0;
            let styles = runs.into_iter().map(|(len, style)| {
                at += len;
                (at - len..at, style)
            });
            let styles: Vec<_> = styles.collect();
            row()
                .h(row_height)
                .child(
                    div()
                        .w(numbers)
                        .flex_shrink_0()
                        .pr(cell)
                        .text_right()
                        .text_color(rgb(gray))
                        .child(number.to_string()),
                )
                .child(
                    (div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap())
                    .child(StyledText::new(text).with_highlights(styles)),
                )
        });
        let code = col()
            .p(px(2.))
            .overflow_hidden()
            .bg(rgb(colors.editor))
            .text_color(rgb(colors.editor_text))
            .font(letters.font.clone())
            .text_size(letters.size)
            .line_height(row_height)
            .children(numbered);
        let arrow = icons::drawn(self.arrow);
        let around = self.around.take().map(|(icon, name)| {
            row()
                .gap_1()
                .min_w_0()
                .child(icon)
                .child(div().truncate().child(name))
        });
        let bar = row()
            .h(px(BAR))
            .px(px(4.))
            .justify_between()
            .text_size(px(12.))
            .text_color(rgb(colors.dim))
            .child(row().min_w_0().flex_1().children(around))
            .child(
                row()
                    .flex_shrink_0()
                    .pl(px(6.))
                    .gap_1()
                    .child(self.label)
                    .child(icon(arrow, 14., colors.dim)),
            );
        let back = theme::color(cx, "editorWidget.background", colors.editor, colors.sidebar);
        let element = col()
            .id("far-edit")
            .named(
                Role::Button,
                roles::words(["Go to Suggested Edit", &self.name]),
            )
            .w(width)
            .p(px(2.))
            .bg(rgb(back))
            .border_1()
            .border_color(line)
            .rounded(px(6.))
            .cursor_pointer()
            .occlude()
            .child(code)
            .child(bar);
        Some((place, width, element))
    }

    /// The lines near the cursor that can have the box beside them.
    pub fn near(&self) -> Range<usize> {
        self.from.saturating_sub(NEAR)..self.from + NEAR + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;
    use host::{InlineLook as Look, InlinePart};

    fn at(line: usize, character: usize) -> Pos {
        Pos { line, character }
    }

    #[test]
    fn the_box_shows_the_new_text_unless_something_only_goes() {
        let change = |old: [Pos; 2], new: [Pos; 2]| InlineChange {
            target: old,
            start: 8,
            count: 2,
            lines: vec!["a".into(), "b".into(), "c".into()],
            changes: vec![InlinePart { old, new }],
            ..Default::default()
        };
        let new = change([at(9, 0), at(9, 1)], [at(1, 0), at(1, 1)]);
        assert_eq!(lines(&new, 20, 0), (9..10, 9, false));
        assert_eq!(lines(&new, 20, 2), (7..12, 9, false));
        let gone = change([at(9, 0), at(9, 1)], [at(1, 0), at(1, 0)]);
        assert_eq!(lines(&gone, 10, 3), (6..10, 9, true));
        let place = InlineChange {
            look: Look::Jump,
            target: [at(3, 4), at(3, 4)],
            ..Default::default()
        };
        assert_eq!(lines(&place, 20, 1), (2..5, 3, true));
    }

    #[test]
    fn long_lines_start_where_the_change_can_be_seen() {
        assert_eq!(first(4, &(10..14), 30), 4);
        assert_eq!(first(4, &(50..54), 30), 24);
        // A change that is longer than the box starts at its start.
        assert_eq!(first(4, &(50..200), 30), 44);
        assert_eq!(first(8, &(2..2), 30), 2);
        let style = HighlightStyle::default();
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..style
        };
        let line = (
            "    é = 1".to_owned(),
            vec![(4, style), (2, bold), (4, style)],
        );
        assert_eq!(
            without(4, &line),
            ("é = 1".into(), vec![(2, bold), (4, style)])
        );
        assert_eq!(without(5, &line), (" = 1".into(), vec![(4, style)]));
        assert_eq!(without(50, &line), (String::new(), vec![]));
    }

    #[test]
    fn the_box_takes_free_space_near_the_cursor() {
        let area = Bounds::new(point(px(0.), px(0.)), size(px(600.), px(200.)));
        let rows = |ends: &[f32]| -> Vec<(Pixels, Pixels)> {
            let ends = ends.iter().enumerate();
            ends.map(|(ix, end)| (px(ix as f32 * 20.), px(*end)))
                .collect()
        };
        let free = |ends: &[f32], at, height| {
            let place = free(&rows(ends), at, (px(20.), px(height)), area);
            place.map(|place| (f32::from(place.x), f32::from(place.y)))
        };
        // Beside the line itself, with room for its cursor.
        assert_eq!(free(&[100.; 6], 1, 50.), Some((140., 20.)));
        // A long line below moves it up, and long ones everywhere away.
        assert_eq!(
            free(&[100., 100., 100., 500., 500., 500.], 2, 50.),
            Some((140., 0.))
        );
        assert_eq!(free(&[500.; 6], 2, 50.), None);
        // It doesn't reach beyond the last line.
        assert_eq!(free(&[100.; 4], 3, 50.), Some((140., 20.)));
    }
}
