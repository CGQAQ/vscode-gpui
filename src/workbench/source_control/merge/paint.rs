//! What the merge editor draws among the lines of its editors: borders around
//! the places both sides or one of them have changed, the changes in them,
//! and the actions above them.
use super::{
    actions::Action,
    align::{BASE, RESULT},
    panes::Sight,
    *,
};
use crate::{
    theme,
    workbench::{
        diff::Spot,
        fonts::Letters,
        view::{roles::Spoken, selection_layer::Rows},
    },
};
use gpui::{
    AnyElement, App, AvailableSpace, BorderStyle, Bounds, ContentMask, MouseButton, Pixels, Rgba,
    Role, WeakEntity, canvas, div, fill, pattern_slash, point, prelude::*, px, quad, rgb, rgba,
    size,
};
use gpui_kit::component::input::RopeExt;
use std::{ops::Range, rc::Rc};

/// The part of an editor at its right that has no text.
const SCROLLBAR: f32 = 12.;

/// One of the editors, as it looks in the next frame.
#[derive(Clone)]
pub(super) struct Pane {
    /// The merge, by its result.
    pub key: u64,
    pub ix: usize,
    pub editor: Entity<EditorState>,
    pub sight: Rc<Sight>,
    pub active: Option<usize>,
    /// The side that the base shows its differences to.
    pub against: Option<usize>,
    pub titles: Rc<[String; 2]>,
    /// Whether to show where another editor has more text.
    pub deletions: bool,
    pub letters: Letters,
    pub font: (Option<gpui::Font>, f32),
}

/// Where lines are on the screen, also those that are not drawn.
struct Sheet<'a> {
    state: &'a EditorState,
    bounds: Bounds<Pixels>,
    left: Pixels,
    right: Pixels,
    height: Pixels,
    lines: Range<usize>,
}

impl<'a> Sheet<'a> {
    fn new(state: &'a EditorState) -> Option<Self> {
        let bounds = state.input_bounds();
        let height = state.line_height().filter(|height| *height > px(0.))?;
        let map = state.display_map();
        let count = map.display_row_count();
        if map.wrap_row_count() == 0 || map.buffer_line_count() != state.text().lines_len() {
            return None;
        }
        let row = |y: f64| ((y / f64::from(f32::from(height))) as usize).min(count - 1);
        let scroll = -state.scroll_y_f64();
        let bottom = scroll + f64::from(f32::from(bounds.size.height));
        let lines = map.display_row_to_buffer_line(row(scroll))
            ..map.display_row_to_buffer_line(row(bottom)) + 1;
        Some(Self {
            state,
            bounds,
            left: bounds.left() + state.line_number_width(),
            right: bounds.right() - px(SCROLLBAR),
            height,
            lines,
        })
    }

    fn row(&self, row: usize) -> Pixels {
        let top = row as f64 * f64::from(f32::from(self.height)) + self.state.scroll_y_f64();
        self.bounds.top() + px(top as f32)
    }

    /// The top of a line, or the end of the text and all rows after it.
    fn top(&self, line: usize) -> Pixels {
        let map = self.state.display_map();
        let rows = (line < self.state.text().lines_len())
            .then(|| map.buffer_line_to_display_row_range(line))
            .flatten();
        self.row(rows.map_or_else(|| map.display_row_count(), |rows| rows.start))
    }

    fn wide(&self, top: Pixels, bottom: Pixels) -> Bounds<Pixels> {
        Bounds::from_corners(point(self.left, top), point(self.right, bottom))
    }
}

#[cfg(feature = "smoke")]
pub(super) fn line_top(state: &EditorState, line: usize) -> Option<Pixels> {
    Sheet::new(state).map(|sheet| sheet.top(line))
}

struct Colors {
    line: Rgba,
    word: Rgba,
}

impl Pane {
    /// The visible places, each with the lines it has here.
    fn places(&self, lines: &Range<usize>) -> impl Iterator<Item = (usize, Range<usize>)> {
        let places = &self.sight.places[self.ix];
        let first = places.partition_point(|place| place.end < lines.start);
        let end = lines.end;
        (first..places.len())
            .map(|ix| (ix, places[ix].clone()))
            .take_while(move |(_, place)| place.start <= end)
            .filter(|(ix, _)| self.sight.shows(*ix))
    }

    /// The lines and letters of this editor that are different.
    fn changes(&self, lines: &Range<usize>) -> Vec<(Range<usize>, Vec<Range<Spot>>)> {
        let model = &self.sight.model;
        let old = |hunk: &Hunk| {
            let marks = hunk.marks.iter().map(|mark| mark.old.clone());
            (hunk.old.clone(), marks.collect())
        };
        let new = |hunk: &Hunk| {
            let marks = hunk.marks.iter().map(|mark| mark.new.clone());
            (hunk.new.clone(), marks.collect())
        };
        let seen = |range: &Range<usize>| range.start <= lines.end && lines.start <= range.end;
        let mut list = Vec::new();
        if self.ix == RESULT {
            for hunk in model.found.iter().filter(|hunk| seen(&hunk.new)) {
                let blocks = &model.blocks;
                let next = blocks.partition_point(|block| block.base.end < hunk.old.start);
                let block = blocks.get(next);
                if block.is_none_or(|b| b.base.start > hunk.old.end || b.conflicting()) {
                    list.push(new(hunk));
                }
            }
            return list;
        }
        for (ix, _) in self.places(lines) {
            let block = &model.blocks[ix];
            if self.ix != BASE {
                if block.conflicting() || !model.done(ix) {
                    list.extend(block.changes[self.ix].iter().map(new));
                }
            } else if let Some(side) = self.against {
                list.extend(block.changes[side].iter().map(old));
            }
        }
        list.retain(|(range, _)| seen(range));
        list
    }

    fn colors(&self, cx: &App) -> Colors {
        let ink = |key, dark, light| rgba(theme::ink(cx, key, dark, light));
        if self.ix == BASE {
            Colors {
                line: ink("mergeEditor.changeBase.background", 0x4b1818ff, 0xffccccff),
                word: ink(
                    "mergeEditor.changeBase.word.background",
                    0x6f1313ff,
                    0xffa3a3ff,
                ),
            }
        } else {
            Colors {
                line: ink("mergeEditor.change.background", 0x9bb95533, 0x9bb95533),
                word: ink("mergeEditor.change.word.background", 0x9ccc2c33, 0x9ccc2c66),
            }
        }
    }

    /// The parts of a change in each visible line.
    fn words(
        &self,
        sheet: &Sheet,
        rows: &Rows,
        mark: &Range<Spot>,
        w: &Window,
    ) -> Vec<Bounds<Pixels>> {
        let text = self.sight.model.text(self.ix);
        let last = mark.end.line.min(text.len().saturating_sub(1));
        let lines = mark.start.line.max(sheet.lines.start)..(last + 1).min(sheet.lines.end);
        let mut list = Vec::new();
        for line in lines {
            let start = match line == mark.start.line {
                true => mark.start.column,
                false => 0,
            };
            let end = match line == mark.end.line {
                true => mark.end.column,
                false => usize::MAX,
            };
            let [start, end] = [start, end].map(|column| text.offset(Spot { line, column }));
            if start < end {
                let pieces = rows.pieces(&(start..end), false, w);
                list.extend(pieces.iter().map(|piece| piece.bounds()));
            } else if mark.is_empty() {
                list.extend(sheet.state.range_to_bounds(&(start..start)));
            }
        }
        list
    }

    fn paint(&self, w: &mut Window, cx: &mut App) {
        let state = self.editor.read(cx);
        let Some(sheet) = Sheet::new(state) else {
            return;
        };
        let ink = |key, dark, light| rgba(theme::ink(cx, key, dark, light));
        let colors = self.colors(cx);
        let rows = Rows::new(state, &self.letters, w);
        let hatch = theme::palette(cx).line_number << 8 | 0x30;
        let mut quads = Vec::new();
        // The rows where another editor has more lines.
        let gaps = self.sight.gaps[self.ix].range(sheet.lines.start..=sheet.lines.end);
        for (&line, gap) in gaps {
            let mut bottom = sheet.top(line);
            for (rows, after) in [(gap.fill, gap.commands), (gap.above, 0)] {
                let top = bottom - sheet.height * rows as f32;
                if rows > 0 {
                    let pattern = pattern_slash(rgba(hatch), 1., 5.);
                    quads.push(fill(sheet.wide(top, bottom), pattern));
                }
                bottom = top - sheet.height * after as f32;
            }
        }
        let bars = self.deletions && self.ix != RESULT;
        for (range, marks) in self.changes(&sheet.lines) {
            if !range.is_empty() {
                let gap = self.sight.gap(self.ix, range.end);
                let last = sheet.top(range.end) - sheet.height * gap.rows() as f32;
                quads.push(fill(sheet.wide(sheet.top(range.start), last), colors.line));
            }
            for mark in marks.iter().filter(|mark| bars || !mark.is_empty()) {
                for word in self.words(&sheet, &rows, mark, w) {
                    let word = if mark.is_empty() {
                        let start = word.origin + point(px(3.), px(0.));
                        Bounds::new(start, size(px(3.), sheet.height))
                    } else {
                        word
                    };
                    quads.push(fill(word, colors.word));
                }
            }
        }
        for (ix, range) in self.places(&sheet.lines) {
            let top = sheet.top(range.start) - self.rows(&sheet, range.start);
            let bottom = sheet.top(range.end).max(top);
            let is_active = self.active == Some(ix);
            let (color, width) = match (self.sight.model.done(ix), is_active) {
                (false, true) => (
                    ink(
                        "mergeEditor.conflict.unhandledFocused.border",
                        0xffa600ff,
                        0xffa600ff,
                    ),
                    2.,
                ),
                (false, false) => (
                    ink(
                        "mergeEditor.conflict.unhandledUnfocused.border",
                        0xffa6007a,
                        0xffa600ff,
                    ),
                    1.,
                ),
                (true, true) => (
                    ink(
                        "mergeEditor.conflict.handledFocused.border",
                        0xc1c1c1cc,
                        0xc1c1c1cc,
                    ),
                    1.,
                ),
                (true, false) => (
                    ink(
                        "mergeEditor.conflict.handledUnfocused.border",
                        0x86868649,
                        0x86868649,
                    ),
                    1.,
                ),
            };
            if top == bottom {
                // Nothing is here, so there is only a line.
                let half = px(width / 2.);
                quads.push(fill(sheet.wide(top - half, top + half), color));
                continue;
            }
            quads.push(quad(
                sheet.wide(top, bottom),
                px(0.),
                gpui::transparent_black(),
                px(width),
                color,
                BorderStyle::Solid,
            ));
        }
        let bounds = sheet.bounds;
        w.with_content_mask(Some(ContentMask { bounds }), |w| {
            for quad in quads {
                w.paint_quad(quad);
            }
        });
    }

    /// The height of the rows that belong to the place before a line.
    fn rows(&self, sheet: &Sheet, line: usize) -> Pixels {
        let gap = self.sight.gap(self.ix, line);
        sheet.height * (gap.commands + gap.fill) as f32
    }

    /// Place this in front of the editor. It is painted when the editor has
    /// its lines, and before their text.
    pub fn under(self) -> impl IntoElement {
        canvas(|_, _, _| (), move |_, _, w, cx| self.paint(w, cx))
            .absolute()
            .size_full()
    }

    fn actions(&self, ix: usize) -> Vec<Action> {
        let model = &self.sight.model;
        match self.ix {
            RESULT => actions::of_result(model, ix, &self.titles),
            BASE => Vec::new(),
            side => actions::of_side(model, ix, side, &self.titles),
        }
    }

    /// Place this behind the editor, for the rows with actions.
    pub fn over(self, owner: WeakEntity<Workbench>) -> impl IntoElement {
        canvas(
            move |_, w, cx| {
                let mut places = Vec::new();
                if let Some(sheet) = Sheet::new(self.editor.read(cx)) {
                    for (ix, range) in self.places(&sheet.lines) {
                        let top = sheet.top(range.start) - self.rows(&sheet, range.start);
                        let row = sheet.wide(top, top + sheet.height);
                        if self.sight.gap(self.ix, range.start).commands > 0
                            && row.intersects(&sheet.bounds)
                        {
                            places.push((ix, row));
                        }
                    }
                }
                let bounds = self.editor.read(cx).input_bounds();
                let rows = places.into_iter().map(|(ix, row)| {
                    let mut element = self.action_row(ix, row, &owner, cx);
                    w.with_content_mask(Some(ContentMask { bounds }), |w| {
                        let space = row.size.map(AvailableSpace::Definite);
                        element.prepaint_as_root(row.origin, space, w, cx);
                    });
                    element
                });
                (bounds, rows.collect::<Vec<_>>())
            },
            |_, (bounds, rows): (_, Vec<AnyElement>), w, cx| {
                w.with_content_mask(Some(ContentMask { bounds }), |w| {
                    for mut row in rows {
                        row.paint(w, cx);
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    fn action_row(
        &self,
        ix: usize,
        bounds: Bounds<Pixels>,
        owner: &WeakEntity<Workbench>,
        cx: &App,
    ) -> AnyElement {
        let colors = theme::palette(cx);
        let dim = theme::tint(cx, "editorCodeLens.foreground", 0x999999, 0x919191);
        let (font, letters) = &self.font;
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(6.))
            .w(bounds.size.width)
            .h(bounds.size.height)
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(px(*letters))
            .when_some(font.clone(), |row, font| row.font(font))
            .text_color(rgb(dim));
        for (n, action) in self.actions(ix).into_iter().enumerate() {
            if n > 0 {
                row = row.child(div().flex_shrink_0().opacity(0.5).child("|"));
            }
            let hint = action.hint;
            let role = match action.act {
                Some(_) => Role::Button,
                None => Role::Paragraph,
            };
            let item = div()
                .id(gpui::SharedString::from(format!(
                    "merge-{}-{}-{ix}-{n}",
                    self.key, self.ix
                )))
                .named(role, action.text.clone())
                .flex_shrink_0()
                .child(action.text)
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .tooltip_show_delay(crate::workbench::view::tip_delay::delay());
            let Some(act) = action.act else {
                row = row.child(item);
                continue;
            };
            let (owner, key) = (owner.clone(), self.key);
            let model = Rc::downgrade(&self.sight.model);
            row = row.child(
                item.cursor_pointer()
                    .hover(move |s| s.text_color(rgb(colors.link)))
                    .on_mouse_down(MouseButton::Left, |_, w, cx| {
                        // The editors keep the focus and their selections.
                        w.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(move |_, w, cx| {
                        let _ = owner.update(cx, |app, cx| {
                            app.run_merge_action(key, &model, ix, act, w, cx);
                        });
                        cx.stop_propagation();
                    }),
            );
        }
        row.into_any_element()
    }
}
