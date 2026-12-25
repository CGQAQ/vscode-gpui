//! One row of a comparison: line numbers, signs, and text with its changes.
use super::{
    Ink, Inks, Layout, Model, State,
    colors::{Colored, line_range, merge, within},
    extras::{self, Extras, Frame},
    inline::Lost,
    model::{Row, Side, Source},
    options::{Options, USUAL},
    over::{self, Bar},
    row,
    sides::Marks,
    strips::{self, Strip},
};
use crate::{
    theme::Palette,
    workbench::{
        brackets,
        decorations::{self, Drawn, look::Content},
        fonts::Letters,
        view::roles::words,
    },
};
use gpui::{
    AnyElement, App, Div, FontId, HighlightStyle, Hsla, LineFragment, LineWrapper,
    LineWrapperHandle, Pixels, StrikethroughStyle, StyledText, TextLayout, UnderlineStyle, div,
    pattern_slash, prelude::*, px, rgb, rgba,
};
use gpui_kit::component::{ActiveTheme as _, highlighter::HighlightTheme, input::Rope};
use std::{ops::Range, rc::Rc, sync::Arc};

pub(super) const SIGN: f32 = 20.;

/// A part of a wrapped line and how far it is indented.
type Part = (Range<usize>, usize);

pub(super) fn sides(layout: Layout, item: &Row) -> [Option<usize>; 2] {
    match layout {
        Layout::Split => [item.old, item.new],
        Layout::Unified if item.changed && !item.insertion => [item.old, None],
        Layout::Unified => [None, item.new],
    }
}

/// What a screen reader says for a row: "let a = 1;, line 4, added"
pub(super) fn spoken(model: &Model, layout: Layout, index: usize) -> String {
    let item = model.row(index, layout);
    let line = |source: &Source, line: usize, state: &str| {
        let text = source.display(line, false);
        let text = if text.trim().is_empty() {
            "blank"
        } else {
            &text
        };
        words([text, &format!("line {}", line + 1), state])
    };
    if let (false, Some(old), Some(new)) = (item.changed, item.old, item.new) {
        let was = format!("was line {}", old + 1);
        return line(&model.new, new, if old == new { "" } else { &was });
    }
    let [old, new] = sides(layout, &item);
    let old = old.map(|old| line(&model.old, old, "removed"));
    let new = new.map(|new| line(&model.new, new, "added"));
    words(old.into_iter().chain(new))
}

/// Breaks lines at words like the text editors do.
pub(super) struct Wrapper {
    lines: LineWrapperHandle,
    /// The space in both sides.
    widths: [Pixels; 2],
    cell: Pixels,
}

impl Wrapper {
    pub fn new(Letters { font, size }: Letters, widths: [Pixels; 2], cx: &App) -> Self {
        let system = cx.text_system();
        let id: FontId = system.resolve_font(&font);
        let cell = system.layout_width(id, size, 'm');
        Self {
            lines: system.line_wrapper(font, size),
            widths: widths.map(|width| width.max(cell * 8.)),
            cell,
        }
    }

    /// Whether some line of this many bytes can need a second row.
    pub fn breaks(&self, side: Side, bytes: usize) -> bool {
        self.cell * bytes as f32 > self.widths[side.index()]
    }

    /// The parts of a text and how far each one is indented.
    pub fn parts(&mut self, side: Side, text: &str) -> Vec<Part> {
        if !self.breaks(side, text.len()) {
            return vec![(0..text.len(), 0)];
        }
        let width = self.widths[side.index()];
        let blank = text.len() - text.trim_start().len();
        // Deep indentation would leave no space for the text.
        let indent = if self.cell * blank as f32 > width / 2. {
            gpui::IndentAdjustment::NoIndent
        } else {
            gpui::IndentAdjustment::SameIndent
        };
        parts(&mut self.lines, text, width, indent)
    }
}

fn parts(
    wrapper: &mut LineWrapper,
    text: &str,
    width: Pixels,
    adjustment: gpui::IndentAdjustment,
) -> Vec<Part> {
    let mut parts = Vec::new();
    let (mut start, mut indent) = (0, 0);
    for boundary in wrapper.wrap_line(&[LineFragment::text(text)], width, adjustment) {
        parts.push((start..boundary.ix, indent));
        (start, indent) = (boundary.ix, boundary.next_indent as usize);
    }
    parts.push((start..text.len(), indent));
    parts
}

/// What the text of a comparison in a tab has besides its changes.
pub(super) struct Paint {
    pub state: Rc<State>,
    pub marks: [Marks; 2],
    pub theme: Arc<HighlightTheme>,
    pub hover: Hsla,
    pub tones: Tones,
    pub brackets: brackets::Colors,
    /// The color of the cursor while the comparison has the focus.
    pub cursor: Option<Hsla>,
    /// An editor shows the modified text.
    pub live: bool,
}

/// The colors behind parts of the texts.
#[derive(Clone, Copy, Default)]
pub(super) struct Tones {
    /// What is selected where the keyboard is, and elsewhere.
    pub selection: Hsla,
    pub idle: Hsla,
    /// What Find has found, and where it is now.
    pub found: Hsla,
    pub current: Hsla,
}

fn behind(color: Hsla) -> HighlightStyle {
    HighlightStyle {
        background_color: Some(color),
        ..Default::default()
    }
}

/// Those of the ranges in order that touch another one.
fn near<'a>(all: &'a [Range<usize>], range: &Range<usize>) -> &'a [Range<usize>] {
    let start = all.partition_point(|at| at.end < range.start);
    let count = all[start..].partition_point(|at| at.start <= range.end);
    &all[start..start + count]
}

impl Paint {
    /// The styles of a displayed line, what the hover is about, and the cursor.
    fn line(&self, side: Side, line: usize, source: &Source, cx: &App) -> Look {
        let marks = &self.marks[side.index()];
        let Some(mut range) = line_range(&marks.text, line) else {
            return Look::default();
        };
        let cursors = (marks.cursors.iter())
            .filter(|&at| self.cursor.is_some() && (range.start..=range.end).contains(at))
            .map(|at| source.display_offset(line, at - range.start))
            .collect();
        let selection = match marks.focused && self.cursor.is_some() {
            true => self.tones.selection,
            false => self.tones.idle,
        };
        let goes_on = |at: &Range<usize>| at.start <= range.end && at.end > range.end;
        let tail = marks.selected.iter().any(goes_on).then_some(selection);
        range.end = range.start + source.shown_len(line);
        let extras = marks.drawn.as_ref().map(|drawn| {
            let inks = crate::workbench::decorations::look::Inks::new(cx);
            extras::line(drawn, &marks.text, &range, &inks, &self.state.options.get())
        });
        let mut extras = extras.unwrap_or_default();
        let shown = |at: usize| source.display_offset(line, at);
        for note in &mut extras.notes {
            note.at = shown(note.at);
        }
        for (at, _) in &mut extras.frames {
            *at = shown(at.start)..shown(at.end);
        }
        let colors = &self.state.colors[side.index()];
        let mut layers = vec![
            colors
                .borrow_mut()
                .line(line, range.clone(), &self.theme)
                .to_vec(),
        ];
        if let Some(brackets) = &marks.brackets {
            layers.push(within(brackets.styles(&range, &self.brackets), &range));
        }
        let link = HighlightStyle {
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        };
        let links = marks.links.iter().map(|at| (at.clone(), link)).collect();
        layers.push(within(links, &range));
        layers.append(&mut extras.letters);
        // Problems can be inside of each other.
        let problems = marks.problems.iter().cloned();
        layers.extend(problems.map(|problem| within(vec![problem], &range)));
        let pairs = match self.cursor {
            Some(_) => near(&marks.pairs, &range),
            None => &[],
        };
        let frame = Frame {
            widths: gpui::Edges::all(px(1.)),
            radius: px(0.),
            color: rgba(self.brackets.border).into(),
            dashed: false,
        };
        for pair in pairs {
            let at = pair.start.max(range.start)..pair.end.min(range.end);
            if !at.is_empty() {
                let at = shown(at.start - range.start)..shown(at.end - range.start);
                extras.frames.push((at, frame));
            }
        }
        let tinted = |ranges: &[Range<usize>], color| {
            let styles = ranges.iter().map(|at| (at.clone(), behind(color)));
            within(styles.collect(), &range)
        };
        let same = near(&marks.same.0, &range);
        let mut over = vec![
            tinted(same, marks.same.1),
            tinted(near(&marks.found, &range), self.tones.found),
            tinted(pairs, rgba(self.brackets.fill).into()),
        ];
        // Several cursors can select parts in any order.
        let selected = marks.selected.iter();
        over.extend(selected.map(|at| tinted(std::slice::from_ref(at), selection)));
        over.push(tinted(marks.current.as_slice(), self.tones.current));
        over.push(tinted(marks.hovered.as_slice(), self.hover));
        let show = |mut styles: Vec<Colored>| {
            for (range, _) in &mut styles {
                range.start = source.display_offset(line, range.start);
                range.end = source.display_offset(line, range.end);
            }
            styles
        };
        Look {
            styles: show(merge(&layers)),
            over: show(merge(&over)),
            cursors,
            tail,
            extras,
        }
    }
}

#[derive(Default)]
struct Look {
    styles: Vec<Colored>,
    /// Colors on top of the ones for changes.
    over: Vec<Colored>,
    cursors: Vec<usize>,
    /// The color of a selection that goes on in the next line.
    tail: Option<Hsla>,
    /// What extensions draw.
    extras: Extras,
}

impl Look {
    /// The same in a line with texts of the original.
    fn joined(mut self, lost: &Lost) -> Self {
        for (range, _) in self.styles.iter_mut().chain(&mut self.over) {
            *range = lost.range(range);
        }
        for (range, _) in &mut self.extras.frames {
            *range = lost.range(range);
        }
        let notes = self.extras.notes.iter_mut().map(|note| &mut note.at);
        for at in self.cursors.iter_mut().chain(notes) {
            *at = lost.joined(*at);
        }
        self
    }

    fn part(self, part: Option<&Part>) -> Self {
        let Some((range, indent)) = part else {
            return Self::default();
        };
        let cut = |styles| {
            let mut styles = within(styles, range);
            for (at, _) in &mut styles {
                *at = at.start + indent..at.end + indent;
            }
            styles
        };
        // A cursor between two parts belongs to the second one.
        let cursors = self.cursors.into_iter();
        let cursors = cursors.filter(|at| range.contains(at) || *at == range.end);
        let mut extras = self.extras;
        extras.frames = (extras.frames.into_iter())
            .filter_map(|(at, frame)| {
                let at = at.start.max(range.start)..at.end.min(range.end);
                let place = at.start - range.start.min(at.start) + indent;
                (at.start < at.end).then(|| (place..place + at.len(), frame))
            })
            .collect();
        extras
            .notes
            .retain(|note| range.contains(&note.at) || note.at == range.end);
        for note in &mut extras.notes {
            note.at = note.at - range.start + indent;
        }
        // The picture is beside the number, which only the first part has.
        extras.icon = extras.icon.filter(|_| range.start == 0);
        Self {
            extras,
            styles: cut(self.styles),
            over: cut(self.over),
            cursors: cursors.map(|at| at - range.start + indent).collect(),
            tail: self.tail,
        }
    }
}

/// What one pane shows in one row of the list.
struct Shown {
    side: Side,
    line: usize,
    part: Part,
    look: Look,
    text: String,
    marks: Vec<Range<usize>>,
    /// Words of the original in a line of the modified text.
    lost: Lost,
    struck: Vec<Range<usize>>,
    /// The sign of a changed line, its color and the ones behind the text.
    change: Option<(&'static str, u32, Ink)>,
    first: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Style {
    /// The size of the letters, and how high a line is.
    pub size: f32,
    pub tall: f32,
    pub colors: Palette,
    pub inks: Inks,
    pub removed: u32,
    pub layout: Layout,
    pub gutter: Pixels,
    /// The numbers of the original in one column can be left out.
    pub old_gutter: Pixels,
    pub x: Pixels,
    pub current: Option<usize>,
    pub indicators: bool,
    pub empty_marks: bool,
    pub wrap: bool,
    /// Whether to say that a line break is missing at the end.
    pub notes: bool,
    /// The part of the width that the original has, or a half of it.
    pub split: Option<f32>,
    /// The space at the end of the original for the arrows of moved code.
    pub lanes: Pixels,
    /// The room for buttons of extensions beside the text in one column.
    pub tools: Pixels,
}

impl Style {
    /// Space for the texts of both sides.
    pub fn text_widths(&self, width: Pixels) -> [Pixels; 2] {
        // The buttons that take changes back and the scroll bar are beside it.
        match self.layout {
            Layout::Split => self
                .panes(width)
                .map(|pane| pane - self.gutter - px(SIGN + 22.)),
            Layout::Unified => {
                let beside = self.old_gutter + self.gutter + self.tools;
                [width - beside - px(SIGN + 36.); 2]
            }
        }
    }

    pub fn max_x(&self, state: &State) -> Pixels {
        if self.wrap {
            return px(0.);
        }
        let model = state.model();
        let width = state.width.get();
        let spaces = match self.layout {
            Layout::Split => self.panes(width).map(|pane| pane - self.gutter),
            Layout::Unified => [width - self.old_gutter - self.gutter - self.tools; 2],
        };
        let lost = self.lost_columns(&model);
        // Both sides go together, so the one with less space decides.
        let [old, new] = [(&model.old, spaces[0]), (&model.new, spaces[1])]
            .map(|(text, space)| px(self.cell() * (text.columns() + lost) as f32 + 40.) - space);
        old.max(new).max(px(0.)).max(state.reach.get())
    }

    /// The size of line numbers and of labels between the lines.
    pub fn small(&self) -> Pixels {
        px(12. * self.size / USUAL)
    }

    /// The room for a letter.
    fn cell(&self) -> f32 {
        8. * self.size / USUAL
    }

    fn lost_columns(&self, model: &Model) -> usize {
        match self.layout {
            Layout::Split => 0,
            Layout::Unified => model.lost_columns,
        }
    }

    /// Where the pane of the modified text begins.
    pub fn modified_left(&self, width: Pixels) -> Pixels {
        match self.layout {
            Layout::Split => width - self.halves(width)[1] + self.gutter,
            Layout::Unified => self.old_gutter + self.gutter,
        }
    }

    /// Where the text of a side begins in the window, and its room.
    pub fn text_area(&self, side: Side, state: &State) -> (Pixels, Pixels) {
        let numbers = match self.layout {
            Layout::Split => self.gutter,
            Layout::Unified => self.old_gutter + self.gutter,
        };
        let left = state.area(side).left() + numbers + px(SIGN);
        let widths = self.text_widths(state.width.get());
        (left, widths[side.index()])
    }

    /// The sides that a row shows in this layout.
    fn sides(&self, item: &Row) -> [Option<usize>; 2] {
        sides(self.layout, item)
    }

    /// Rows of the list that a wrapped line takes.
    /// The lines of the modified text can have their own heights.
    pub fn height(
        &self,
        model: &Model,
        index: usize,
        heights: Option<&[usize]>,
        wrapper: &mut Wrapper,
    ) -> usize {
        let item = model.row(index, self.layout);
        let [old, new] = self.sides(&item);
        let lost = new.map_or_else(Lost::default, |line| self.lost(model, line));
        let mut count = |side: Side, line: Option<usize>, lost: &Lost| {
            let source = match side {
                Side::Old => &model.old,
                Side::New => &model.new,
            };
            let most = |line| source.most_columns(line) + lost.len();
            let long = line.filter(|&i| wrapper.breaks(side, most(i)));
            long.map_or(1, |i| {
                let (text, _) = lost.join(&source.display(i, item.changed && self.notes));
                wrapper.parts(side, &text).len()
            })
        };
        let new = match heights {
            Some(heights) => new.and_then(|i| heights.get(i)).map_or(1, |rows| *rows),
            None => count(Side::New, new, &lost),
        };
        count(Side::Old, old, &Lost::default()).max(new)
    }

    fn lost(&self, model: &Model, line: usize) -> Lost {
        match self.layout {
            Layout::Split => Lost::default(),
            Layout::Unified => model.lost(line),
        }
    }

    pub fn line(
        &self,
        model: &Model,
        index: usize,
        part: usize,
        mut wrapper: Option<&mut Wrapper>,
        paint: Option<&Paint>,
        cx: &App,
    ) -> Div {
        let item = model.row(index, self.layout);
        let [old, new] = self.sides(&item);
        let is_inline = self.layout == Layout::Unified && model.is_inline(&item);
        let mut shown = |side: Side, line: Option<usize>| {
            let source = if side == Side::Old {
                &model.old
            } else {
                &model.new
            };
            line.map(|i| {
                let live = side == Side::New && paint.is_some_and(|paint| paint.live);
                if live {
                    return Shown {
                        side,
                        line: i,
                        part: (0..0, 0),
                        look: Look::default(),
                        text: String::new(),
                        marks: Vec::new(),
                        lost: Lost::default(),
                        struck: Vec::new(),
                        change: item
                            .changed
                            .then_some(("+", self.colors.added, self.inks.added)),
                        first: part == 0,
                    };
                }
                let text = source.display(i, item.changed && self.notes);
                let mut marks = model.marks(&item, side, &text);
                if !self.empty_marks || is_inline {
                    marks.retain(|mark| !mark.is_empty());
                }
                let lost = match side {
                    Side::Old => Lost::default(),
                    Side::New => self.lost(model, i),
                };
                let (text, struck) = lost.join(&text);
                let marks: Vec<_> = marks.iter().map(|mark| lost.range(mark)).collect();
                let change = item.changed.then_some(match side {
                    Side::Old => ("−", self.removed, self.inks.removed),
                    Side::New => ("+", self.colors.added, self.inks.added),
                });
                let mut look =
                    paint.map_or_else(Look::default, |paint| paint.line(side, i, source, cx));
                look = look.joined(&lost);
                let mut place = (0..text.len(), 0);
                let (text, marks, struck) = match wrapper.as_mut() {
                    Some(wrapper) => {
                        let parts = wrapper.parts(side, &text);
                        let is_last = part + 1 >= parts.len();
                        look = look.part(parts.get(part));
                        if !is_last {
                            let end = parts[part].0.len() + parts[part].1;
                            look.cursors.retain(|at| *at != end);
                            look.extras.notes.retain(|note| note.at != end);
                            look.tail = None;
                        }
                        place = parts
                            .get(part)
                            .cloned()
                            .unwrap_or((text.len()..text.len(), 0));
                        let (_, struck) = piece(&text, &struck, parts.get(part));
                        let (text, marks) = piece(&text, &marks, parts.get(part));
                        (text, marks, struck)
                    }
                    None => (text, marks, struck),
                };
                Shown {
                    side,
                    line: i,
                    part: place,
                    look,
                    text,
                    marks,
                    lost,
                    struck,
                    change,
                    first: part == 0,
                }
            })
        };
        let (old, new) = (shown(Side::Old, old), shown(Side::New, new));
        let line = row().relative().w_full();
        let line = line.h(px(self.tall)).whitespace_nowrap();
        let old_no =
            |number: Option<usize>, gutter| self.number(number.filter(|_| part == 0), gutter);
        let line = if self.layout == Layout::Split {
            let [old, new] = [(item.old, old), (item.new, new)].map(|(number, shown)| {
                // One text is over, or moved code begins further down in it.
                if shown.is_none() && !item.changed {
                    return div().flex_1().h_full();
                }
                self.pane(old_no(number, self.gutter), shown, paint, cx)
            });
            self.columns(line, old, new)
        } else {
            let removed = old.is_some();
            let left = item.old.filter(|_| !item.insertion || is_inline);
            let right = item.new.filter(|_| !removed);
            line.child(
                self.pane(
                    row()
                        .child(old_no(left, self.old_gutter))
                        .child(old_no(right, self.gutter)),
                    old.or(new),
                    paint,
                    cx,
                ),
            )
        };
        line.when(self.current == Some(index), |line| {
            line.child(
                div()
                    .absolute()
                    .left_0()
                    .w(px(2.))
                    .h_full()
                    .bg(rgb(self.colors.accent)),
            )
        })
    }

    /// The empty line after both texts. Only an editor has a place there.
    pub fn tail(&self, model: &Model, first: bool) -> Div {
        let number = |source: &Source| (first && source.ends_line()).then(|| source.len());
        let (old, new) = (number(&model.old), number(&model.new));
        let line = row().w_full().h(px(self.tall));
        if self.layout == Layout::Unified {
            return line
                .child(self.number(None, self.old_gutter))
                .child(self.number(new, self.gutter));
        }
        let half = |side, number| {
            let pane = row().h_full().overflow_hidden();
            self.share(side, pane.child(self.number(number, self.gutter)))
        };
        let divider = div().w(px(1.)).flex_shrink_0().h_full();
        line.child(half(Side::Old, old))
            .child(divider.bg(rgba(self.inks.middle)))
            .child(half(Side::New, new))
    }

    pub fn number(&self, number: Option<usize>, gutter: Pixels) -> Div {
        if gutter == px(0.) {
            return div();
        }
        div()
            .w(gutter)
            .flex_shrink_0()
            .pr(px(4.))
            .text_right()
            .text_size(self.small())
            .text_color(rgb(self.colors.line_number))
            .when_some(number, |el, i| el.child((i + 1).to_string()))
    }

    /// Nothing is on this side.
    pub fn hatched(&self, pane: Div) -> Div {
        pane.bg(pattern_slash(rgba(self.inks.gap), 1., 5.))
    }

    fn pane(&self, numbers: Div, shown: Option<Shown>, paint: Option<&Paint>, cx: &App) -> Div {
        let pane = row().flex_1().min_w_0().h_full().overflow_hidden();
        let Some(mut shown) = shown else {
            return self.hatched(pane);
        };
        let icon = shown.look.extras.icon.take();
        let icon = icon.filter(|_| self.gutter > px(0.));
        let before_icon = match self.layout {
            Layout::Split => px(0.),
            Layout::Unified => self.old_gutter,
        };
        let behind = std::mem::take(&mut shown.look.extras.behind);
        let mut sign = div().flex_shrink_0().w(px(SIGN)).text_center();
        let mut margin = row().h_full().flex_shrink_0();
        let mut body = row().flex_1().min_w_0().h_full().overflow_hidden();
        let mut ink = Ink::default();
        if let Some((symbol, color, behind)) = shown.change {
            ink = behind;
            if shown.first && self.indicators {
                sign = sign.text_color(rgb(color)).child(symbol);
            }
            margin = margin.bg(rgba(ink.gutter));
            body = body
                .bg(rgba(ink.line))
                .border_y_1()
                .border_dashed()
                .border_color(rgba(ink.edge));
        }
        let caret = paint.and_then(|paint| paint.cursor).unwrap_or_default();
        let strike = strike(self.inks.removed);
        let struck = shown.struck.into_iter().map(|at| (at, strike)).collect();
        let letters = paint.map(|paint| paint.state.letters());
        let chip = |content: &_| match &letters {
            Some(letters) => extras::chip(content, letters, self.tall, cx),
            None => div().into_any_element(),
        };
        let (code, pieces) = code(
            shown.text,
            shown.marks,
            struck,
            shown.look,
            ink,
            (caret, self.tall),
            chip,
        );
        let margin = margin
            .relative()
            .children(icon.map(|icon| extras::icon(&icon, before_icon, self.tall)));
        let layers = behind.into_iter();
        let layers = layers.map(|color| div().absolute().inset_0().bg(color));
        let body = body.relative().children(layers);
        let pane = pane.child(margin.child(numbers).child(sign)).child(
            body.when(paint.is_some(), |text| text.cursor_text()).child(
                row()
                    .relative()
                    .left(-self.x)
                    .flex_shrink_0()
                    .children(code),
            ),
        );
        let Some(paint) = paint.filter(|paint| !paint.live || shown.side == Side::Old) else {
            return pane;
        };
        let state = paint.state.clone();
        let (side, line, x) = (shown.side, shown.line, self.x);
        let tall = px(self.tall);
        let ((part, indent), lost) = (shown.part, shown.lost);
        let pieces = std::cell::Cell::new(pieces);
        pane.on_children_prepainted(move |bounds, _, _| {
            let Some(text) = bounds.last() else { return };
            state.strips.borrow_mut().push(Strip {
                side,
                line,
                part: part.clone(),
                lost: lost.clone(),
                indent,
                area: strips::area(*text, tall),
                left: text.left() - x,
                pieces: pieces.take(),
            });
        })
    }

    /// Labels for one side or both in a row of their own.
    pub fn labels(&self, sides: [Option<AnyElement>; 2]) -> Div {
        let [old, new] = sides.map(|label| {
            let pane = row().flex_1().min_w_0().h_full().overflow_hidden();
            let Some(label) = label else {
                return self.hatched(pane);
            };
            pane.bg(rgba(self.colors.modified << 8 | 0x18))
                .child(div().w(self.gutter + px(SIGN)).flex_shrink_0())
                .child(label)
        });
        self.columns(
            row().w_full().h(px(self.tall)).whitespace_nowrap(),
            old,
            new,
        )
    }
}

/// Cut a wrapped line, and move its marks along.
fn piece(text: &str, marks: &[Range<usize>], part: Option<&Part>) -> (String, Vec<Range<usize>>) {
    let Some((range, indent)) = part else {
        return (String::new(), Vec::new());
    };
    let last = range.end == text.len();
    let marks = marks
        .iter()
        .filter_map(|mark| {
            let start = mark.start.max(range.start);
            let end = mark.end.min(range.end);
            // An empty mark between two parts belongs to the second one.
            let inside = mark.is_empty() && start == end && (end < range.end || last);
            (start < end || inside)
                .then(|| start - range.start + indent..end - range.start + indent)
        })
        .collect();
    (" ".repeat(*indent) + &text[range.clone()], marks)
}

/// How words look that only the original has.
fn strike(ink: Ink) -> HighlightStyle {
    HighlightStyle {
        background_color: Some(rgba(ink.text).into()),
        strikethrough: Some(StrikethroughStyle {
            thickness: px(1.),
            color: None,
        }),
        ..Default::default()
    }
}

// Only notes take room between two pieces of the text. Frames, cursors and marks
// without characters lie over it.
fn code(
    mut text: String,
    marks: Vec<Range<usize>>,
    struck: Vec<Colored>,
    look: Look,
    ink: Ink,
    (caret, tall): (Hsla, f32),
    chip: impl Fn(&Content) -> AnyElement,
) -> Code {
    let strong = HighlightStyle {
        background_color: Some(rgba(ink.text).into()),
        underline: (ink.edge != 0).then(|| UnderlineStyle {
            thickness: px(1.),
            color: Some(rgba(ink.edge).into()),
            wavy: false,
        }),
        ..Default::default()
    };
    let changed = |mark: &Range<usize>| (!mark.is_empty()).then(|| (mark.clone(), strong));
    let changes: Vec<_> = marks.iter().filter_map(changed).collect();
    let both = extras::over(&look.styles, &changes);
    let mut over = look.over;
    if let Some(color) = look.tail {
        over.push((text.len()..text.len() + 1, behind(color)));
    }
    // The colors of a selection or of a hover let those below through.
    let below = merge(&[look.styles, changes, both, struck]);
    let tints = extras::over(&over, &below);
    let styles = merge(&[below, over, tints]);
    // One at a note belongs before or after it.
    let thin = |bar: Bar| {
        let line = div().relative().flex_shrink_0().w(px(0.)).h(px(tall));
        let bar = over::layer(vec![], vec![], vec![(0, bar)], tall);
        line.child(bar).into_any_element()
    };
    let Extras { notes, frames, .. } = look.extras;
    let length = text.len();
    let empty = marks.iter().filter(|mark| mark.is_empty());
    let empty = empty.map(|at| (at.start, Bar::Mark(mark(ink))));
    let cursors = look.cursors.iter();
    let cursors = cursors.map(|at| (*at.min(&length), Bar::Cursor(caret)));
    let (beside, bars): (Vec<_>, Vec<_>) = empty
        .chain(cursors)
        .partition(|(at, _)| notes.iter().any(|note| note.at.min(length) == *at));
    let chip = &chip;
    let notes = |after| {
        let notes = notes.iter().filter(move |note| note.after == after);
        notes.map(move |note| (note.at.min(length), chip(&note.content)))
    };
    let mut ends: Vec<_> = notes(false)
        .chain(beside.into_iter().map(|(at, bar)| (at, thin(bar))))
        .chain(notes(true))
        .map(|(at, element)| (at, Some(element)))
        .collect();
    ends.sort_by_key(|(at, _)| *at);
    if look.tail.is_some() {
        text.push(' ');
    }
    let (mut elements, mut pieces) = (Vec::new(), Vec::new());
    let mut start = 0;
    for (stop, element) in ends.into_iter().chain([(text.len(), None)]) {
        if stop > start {
            let piece = StyledText::new(text[start..stop].to_owned())
                .with_highlights(within(styles.clone(), &(start..stop)));
            pieces.push((start, piece.layout().clone()));
            elements.push(piece.into_any_element());
        }
        elements.extend(element);
        start = stop;
    }
    if !frames.is_empty() || !bars.is_empty() {
        elements.push(over::layer(pieces.clone(), frames, bars, tall));
    }
    (elements, pieces)
}

/// The pieces of a line, and the layouts of those with letters.
type Code = (Vec<AnyElement>, Vec<(usize, TextLayout)>);

/// A line of a text that is in no comparison, with what extensions draw there.
/// `at` says which of its letters the shown text has, and where that begins.
/// The layouts of its pieces come with it.
pub(in crate::workbench) fn listed(
    text: String,
    drawn: &Drawn,
    source: &Rope,
    line: &Range<usize>,
    at: (Range<usize>, usize),
    found: Vec<Colored>,
    cx: &App,
) -> (Vec<Hsla>, Code) {
    let options = Options::FIXED;
    let letters = Letters {
        font: gpui::font(cx.theme().mono_font_family.clone()),
        size: px(options.size),
    };
    let mut extras = extras::line(
        drawn,
        source,
        line,
        &decorations::look::Inks::new(cx),
        &options,
    );
    let (shown, start) = at;
    let place = |byte: usize| {
        let byte = byte.clamp(shown.start, shown.end) - shown.start + start;
        text.floor_char_boundary(byte.min(text.len()))
    };
    let moved = |range: &Range<usize>| place(range.start)..place(range.end);
    for layer in &mut extras.letters {
        for (range, _) in layer.iter_mut() {
            *range = moved(range);
        }
        layer.retain(|(range, _)| !range.is_empty());
    }
    extras
        .frames
        .iter_mut()
        .for_each(|(range, _)| *range = moved(range));
    extras.frames.retain(|(range, _)| !range.is_empty());
    extras
        .notes
        .iter_mut()
        .for_each(|note| note.at = place(note.at));
    let behind = std::mem::take(&mut extras.behind);
    let mut layers = vec![found];
    layers.append(&mut extras.letters);
    let look = Look {
        styles: merge(&layers),
        extras,
        ..Default::default()
    };
    let chip = |content: &_| extras::chip(content, &letters, options.tall, cx);
    let code = code(
        text,
        vec![],
        vec![],
        look,
        Ink::default(),
        (Hsla::default(), options.tall),
        chip,
    );
    (behind, code)
}

fn mark(ink: Ink) -> Hsla {
    rgba(if ink.text == 0 { ink.edge } else { ink.text }).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_parts_keep_their_marks_and_indentation() {
        let text = "    first second";
        let marks = [6..12, 10..10, 16..16];
        let (first, mut inside) = piece(text, &marks, Some(&(0..10, 0)));
        assert_eq!(first, "    first ");
        assert_eq!((inside.pop(), inside.len()), (Some(6..10), 0));
        let second = piece(text, &marks, Some(&(10..16, 4)));
        assert_eq!(second, ("    second".into(), vec![4..6, 4..4, 10..10]));
        assert_eq!(piece(text, &marks, None), (String::new(), vec![]));
    }

    #[test]
    fn a_row_is_said_with_its_line_and_what_happened_to_it() {
        let old = "first\nold\nlast".to_owned();
        let model = Model::new(old, "\nnew\nfirst\nother\nlast".to_owned());
        let said = |layout| -> Vec<_> {
            let rows = 0..model.rows(layout);
            rows.map(|row| spoken(&model, layout, row)).collect()
        };
        let (gone, new) = ("old, line 2, removed", "other, line 4, added");
        let start = [
            "blank, line 1, added",
            "new, line 2, added",
            "first, line 3, was line 1",
        ];
        let last = "last, line 5, was line 3";
        let both = &*format!("{gone}, {new}");
        assert_eq!(said(Layout::Split), [&start[..], &[both, last]].concat());
        assert_eq!(
            said(Layout::Unified),
            [&start[..], &[gone, new, last]].concat()
        );
    }

    #[test]
    fn only_notes_cut_the_text() {
        let code = |text: &str, marks: Vec<Range<usize>>, cursor, note| {
            let mut look = Look {
                cursors: Vec::from_iter(cursor),
                ..Default::default()
            };
            look.extras.notes.extend(note);
            let ink = Ink::default();
            let (elements, pieces) = code(
                text.into(),
                marks,
                vec![],
                look,
                ink,
                (gpui::black(), 20.),
                |_| div().into_any_element(),
            );
            let starts: Vec<_> = pieces.into_iter().map(|(start, _)| start).collect();
            (elements.len(), starts)
        };
        // What lies over the text is one element.
        let both = vec![0..4, 6..6];
        assert_eq!(code("call(a)", both.clone(), None, None), (2, vec![0]));
        assert_eq!(code("call(a)", both, Some(2), None), (2, vec![0]));
        let one = |mark: Range<usize>| Vec::from([mark]);
        assert_eq!(code("call(a)", one(0..4), None, None), (1, vec![0]));
        assert_eq!(code("", one(0..0), None, None), (1, vec![]));
        assert_eq!(code("", vec![], Some(0), None), (1, vec![]));
        let note = |at| {
            Some(extras::Note {
                at,
                after: false,
                content: Arc::default(),
            })
        };
        assert_eq!(code("call(a)", vec![], None, note(4)), (3, vec![0, 4]));
        // A cursor beside it is between the pieces, too.
        assert_eq!(code("call(a)", vec![], Some(4), note(4)), (4, vec![0, 4]));
        assert_eq!(code("call(a)", vec![], Some(2), note(4)), (4, vec![0, 4]));
    }

    #[test]
    fn wrapped_parts_keep_their_colors_and_the_cursor() {
        let bold = HighlightStyle {
            font_weight: Some(gpui::FontWeight::BOLD),
            ..Default::default()
        };
        let look = |cursor| Look {
            styles: vec![(4..13, bold)],
            over: vec![(11..12, bold)],
            cursors: vec![cursor],
            tail: Some(gpui::red()),
            extras: Extras::default(),
        };
        let second = look(12).part(Some(&(10..16, 4)));
        assert_eq!(second.styles, [(4..7, bold)]);
        assert_eq!(second.over, [(5..6, bold)]);
        assert_eq!(second.cursors, [6]);
        assert_eq!(second.tail, Some(gpui::red()));
        let first = look(12).part(Some(&(0..10, 0)));
        assert_eq!((first.styles, first.cursors), (vec![(4..10, bold)], vec![]));
        assert!(look(0).part(None).styles.is_empty());
    }

    #[test]
    fn a_line_has_only_what_is_near_it() {
        let all = [0..2, 3..5, 5..9, 12..14];
        assert_eq!(near(&all, &(4..6)), [3..5, 5..9]);
        assert_eq!(near(&all, &(9..12)), [5..9, 12..14]);
        assert!(near(&all, &(10..11)).is_empty());
        assert!(near(&all, &(20..30)).is_empty());
        assert!(near(&[], &(0..5)).is_empty());
    }

    #[test]
    fn a_selection_that_goes_on_has_an_end_of_its_own() {
        let look = |tail| Look {
            tail,
            ..Default::default()
        };
        let count = |text: &str, tail| {
            let ink = Ink::default();
            code(
                text.into(),
                vec![],
                vec![],
                look(tail),
                ink,
                (gpui::black(), 20.),
                |_| unreachable!(),
            )
            .0
            .len()
        };
        assert_eq!(count("text", None), 1);
        // It is a part of the text, so there is no gap before it.
        assert_eq!(count("text", Some(gpui::red())), 1);
        assert_eq!(count("", None), 0);
        assert_eq!(count("", Some(gpui::red())), 1);
    }
}
