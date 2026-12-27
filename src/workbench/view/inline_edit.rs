//! Draws a change that an extension suggests: marks below the letters of the
//! old text, the new text over the editor, and a sign at the edge that tells
//! where the change is. Also draws grey text at the cursor in its colors.
use super::guide_layer::Layout;
use super::*;
use crate::workbench::{
    diff::colors::Colored,
    fonts::Letters,
    inline::{
        edits::{self, Step},
        tint::Tint,
    },
};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, CursorStyle, HighlightStyle, Hitbox,
    HitboxBehavior, Hsla, MouseDownEvent, Pixels, Point, ShapedLine, TextAlign, TextRun,
    WeakEntity, canvas, point, quad, rgba, size,
};
use gpui_kit::component::input::{EditorMode, InputModeKind, RopeExt as _};
use host::{InlineChange, InlineLook as Look};
use std::{cell::RefCell, ops::Range, rc::Rc, sync::LazyLock};

static TAB: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ec3c}').unwrap());
static UP: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{eaa1}').unwrap());
static DOWN: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ea9a}').unwrap());
static AWAY: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ea9c}').unwrap());

const RADIUS: f32 = 3.;
/// Around the new text, and between it and the old one beside it.
const EDGE: f32 = 3.;
const BESIDE: f32 = 20.;
const SIGN: f32 = 22.;
/// Grey text in its colors is this strong.
const FAINT: f32 = 0.7;

#[derive(Clone, Copy)]
struct Colors {
    editor: Hsla,
    old: Hsla,
    old_text: Hsla,
    old_line: Hsla,
    new: Hsla,
    new_text: Hsla,
    new_line: Hsla,
}

/// A color of the theme, or a part of the strength of another one.
fn color(cx: &App, key: &str, from: (&str, u32, u32), share: f32) -> Hsla {
    let base = theme::ink(cx, from.0, from.1, from.2);
    let own = base & !255 | ((base & 255) as f32 * share).round() as u32;
    rgba(theme::ink(cx, key, own, own)).into()
}

impl Colors {
    fn of(cx: &App) -> Self {
        let old = ("diffEditor.removedTextBackground", 0xff000033, 0xff000033);
        let new = ("diffEditor.insertedTextBackground", 0x9ccc2c33, 0x9ccc2c40);
        let line = ("diffEditor.insertedLineBackground", 0x9bb95533, 0x9bb95533);
        Self {
            editor: rgb(theme::palette(cx).editor).into(),
            old: color(cx, "inlineEdit.originalBackground", old, 0.2),
            old_text: color(cx, "inlineEdit.originalChangedTextBackground", old, 0.8),
            old_line: color(cx, "inlineEdit.originalBorder", old, 1.),
            new: color(cx, "inlineEdit.modifiedChangedLineBackground", line, 0.7),
            new_text: color(cx, "inlineEdit.modifiedChangedTextBackground", new, 0.7),
            new_line: color(cx, "inlineEdit.modifiedBorder", new, 1.),
        }
    }
}

/// Where a UTF-16 column of a line is.
pub(super) fn byte_at(line: &str, column: usize) -> usize {
    let mut left = column;
    for (at, ch) in line.char_indices() {
        if left < ch.len_utf16() {
            return at;
        }
        left -= ch.len_utf16();
    }
    line.len()
}

/// How many columns are in front of the first letter.
fn indentation(line: &str, tab: usize) -> Option<usize> {
    let mut column = 0;
    for ch in line.chars() {
        match ch {
            '\t' => column += tab - column % tab,
            ' ' => column += 1,
            _ => return Some(column),
        }
    }
    None
}

/// A part of a line with spaces for its tabs, and how long each style is.
pub(super) fn expand(
    line: &str,
    part: Range<usize>,
    tab: usize,
    styles: &[Colored],
) -> (String, Vec<(usize, HighlightStyle)>) {
    let (mut text, mut column) = (String::new(), 0);
    let mut runs: Vec<(usize, HighlightStyle)> = vec![];
    for (at, ch) in line.char_indices() {
        let width = if ch == '\t' { tab - column % tab } else { 1 };
        column += width;
        if !part.contains(&at) {
            continue;
        }
        let before = text.len();
        match ch {
            '\t' => text.extend(std::iter::repeat_n(' ', width)),
            _ => text.push(ch),
        }
        let style = styles.iter().find(|(range, _)| range.contains(&at));
        let style = style.map_or_else(Default::default, |(_, style)| *style);
        match runs.last_mut() {
            Some((all, last)) if *last == style => *all += text.len() - before,
            _ => runs.push((text.len() - before, style)),
        }
    }
    (text, runs)
}

/// The new lines, and how to shape them.
struct Pen<'a> {
    lines: &'a [String],
    tint: Rc<Tint>,
    letters: &'a Letters,
    tab: usize,
    /// The color of what has none in its language.
    usual: Hsla,
    alpha: f32,
}

impl Pen<'_> {
    fn shape(&self, line: usize, part: Range<usize>, w: &Window, cx: &App) -> ShapedLine {
        let (text, runs) = expand(&self.lines[line], part, self.tab, &self.tint.line(line, cx));
        let runs = runs.into_iter().map(|(len, style)| {
            let mut font = self.letters.font.clone();
            font.weight = style.font_weight.unwrap_or(font.weight);
            font.style = style.font_style.unwrap_or(font.style);
            TextRun {
                len,
                font,
                color: style.color.unwrap_or(self.usual).opacity(self.alpha),
                background_color: None,
                underline: style.underline,
                strikethrough: style.strikethrough,
            }
        });
        let runs: Vec<_> = runs.collect();
        w.text_system()
            .shape_line(text.into(), self.letters.size, &runs, None)
    }

    fn whole(&self, line: usize, w: &Window, cx: &App) -> ShapedLine {
        self.shape(line, 0..self.lines[line].len(), w, cx)
    }

    /// How far a column is from the start of its line.
    fn reach(&self, line: usize, column: usize, w: &Window, cx: &App) -> Pixels {
        self.shape(line, 0..byte_at(&self.lines[line], column), w, cx)
            .width
    }
}

/// Places with a color, and one for the line around them.
type Boxes = Vec<(Bounds<Pixels>, Hsla, Option<Hsla>)>;

#[derive(Default)]
struct Picture {
    boxes: Boxes,
    texts: Vec<(Point<Pixels>, ShapedLine)>,
    /// What takes clicks.
    area: Option<Bounds<Pixels>>,
}

/// All that is over the letters.
struct Shown {
    clip: Bounds<Pixels>,
    height: Pixels,
    picture: Picture,
    signs: Vec<(Point<Pixels>, AnyElement)>,
    hit: Option<Hitbox>,
    owner: WeakEntity<Workbench>,
}

/// The text of an editor on the screen.
struct Page<'a> {
    editor: &'a EditorState,
    layout: Layout,
    above: usize,
}

impl Page<'_> {
    fn top(&self, line: usize) -> Pixels {
        if let Some(row) = self.editor.row_bounds(line) {
            return row.top();
        }
        let text = self.editor.text();
        let line = line.min(text.lines_len().saturating_sub(1));
        let row = scrolling::row(self.editor, text.line_start_offset(line));
        let scrolled = px(self.editor.scroll_y_f64() as f32);
        self.editor.input_bounds().top() + scrolled + self.layout.height * row as f32
    }

    /// Below a line and what else is between it and the next one.
    fn below(&self, line: usize) -> Pixels {
        let bottom = match self.editor.row_bounds(line) {
            Some(row) => row.bottom(),
            None => self.top(line) + self.layout.height,
        };
        bottom + self.layout.height * self.above as f32
    }

    fn x(&self, at: Pos) -> Option<Pixels> {
        let at = at.byte(self.editor.text());
        Some(self.editor.range_to_bounds(&(at..at))?.left())
    }

    /// The right end of the longest of some lines.
    fn right(&self, lines: Range<usize>) -> Pixels {
        let text = self.editor.text();
        let ends = lines
            .take_while(|line| *line < text.lines_len())
            .map(|line| {
                let character = usize::MAX;
                self.x(Pos { line, character })
                    .unwrap_or(self.layout.origin)
            });
        ends.fold(self.layout.origin, Pixels::max)
    }

    /// A place in the old text, one box for each of its lines.
    fn boxes(&self, [start, end]: [Pos; 2]) -> Vec<Bounds<Pixels>> {
        let rows = (start.line..=end.line).filter_map(|line| {
            let row = self.editor.row_bounds(line)?;
            let from = if line == start.line {
                start.character
            } else {
                0
            };
            let to = if line == end.line {
                end.character
            } else {
                usize::MAX
            };
            let (left, right) = (
                self.x(Pos {
                    line,
                    character: from,
                })?,
                self.x(Pos {
                    line,
                    character: to,
                })?,
            );
            // A part of a wrapped line can start in another row than it ends.
            (right > left).then(|| {
                Bounds::from_corners(
                    point(left, row.top()),
                    point(right, row.top() + self.layout.height),
                )
            })
        });
        rows.collect()
    }
}

/// The lines of new text in a box, whose top left corner is given. `skip` is
/// how much of the indentation stays away.
fn stack(
    pen: &Pen,
    what: &InlineChange,
    lines: Range<usize>,
    (at, skip, right): (Point<Pixels>, Pixels, Option<Pixels>),
    height: Pixels,
    colors: Colors,
    (w, cx): (&Window, &App),
) -> Picture {
    let mut picture = Picture::default();
    let edge = px(EDGE);
    let start = at.x - skip;
    let mut end = right.unwrap_or(at.x);
    for (row, line) in lines.clone().enumerate() {
        let place = point(start, at.y + height * row as f32);
        let text = pen.whole(line, w, cx);
        end = end.max(start + text.width);
        picture.texts.push((place, text));
        for change in &what.changes {
            let [from, to] = change.new;
            if !(from.line..=to.line).contains(&line) {
                continue;
            }
            let first = if line == from.line { from.character } else { 0 };
            let last = if line == to.line {
                to.character
            } else {
                usize::MAX
            };
            let (left, right) = (pen.reach(line, first, w, cx), pen.reach(line, last, w, cx));
            if right > left {
                let corner = point(start + left, place.y);
                let mark = Bounds::new(corner, size(right - left, height));
                picture.boxes.push((mark, colors.new_text, None));
            }
        }
    }
    let corner = point(at.x - edge, at.y);
    let paper = Bounds::from_corners(
        corner,
        point(end + edge, at.y + height * lines.len() as f32),
    );
    picture.boxes.insert(0, (paper, colors.editor, None));
    picture
        .boxes
        .insert(1, (paper, colors.new, Some(colors.new_line)));
    picture.area = Some(paper);
    picture
}

/// What a change looks like. Marks are for below the letters.
fn draw(
    page: &Page,
    pen: &Pen,
    what: &InlineChange,
    (can_be_beside, beside): (bool, &std::cell::Cell<Option<bool>>),
    has_room: bool,
    (w, cx): (&Window, &App),
) -> (Boxes, Picture) {
    let colors = Colors::of(cx);
    let (cell, height, origin) = (page.layout.cell, page.layout.height, page.layout.origin);
    let mut marks = vec![];
    let old = |look: Hsla, line: Option<Hsla>| {
        let places = what
            .changes
            .iter()
            .flat_map(|change| page.boxes(change.old));
        places.map(|place| (place, look, line)).collect::<Vec<_>>()
    };
    let changed = |ix: usize| {
        let change = &what.changes[0].new;
        let line = &pen.lines[ix];
        byte_at(line, change[0].character)..match change[1].line == ix {
            true => byte_at(line, change[1].character),
            false => line.len(),
        }
    };
    let picture = match what.look {
        Look::Jump => Picture::default(),
        Look::Cut => {
            marks = old(colors.old_text, Some(colors.old_line));
            Picture::default()
        }
        Look::Inline | Look::Below => {
            let at = page.x(what.target[0]).filter(|_| {
                !what.changes.is_empty()
                    && !pen.lines.is_empty()
                    && (what.look == Look::Below || has_room)
            });
            let Some(at) = at else {
                return Default::default();
            };
            let text = pen.shape(0, changed(0), w, cx);
            let place = point(at, page.top(what.start));
            let mark = Bounds::new(place, size(text.width, height));
            let mut picture = Picture::default();
            if what.look == Look::Below && pen.lines.len() > 1 {
                let at = point(origin, page.below(what.start));
                let rest = 1..pen.lines.len();
                picture = stack(pen, what, rest, (at, px(0.), None), height, colors, (w, cx));
            }
            if text.width > px(0.) {
                picture.boxes.push((mark, colors.new_text, None));
                picture.texts.push((place, text));
                picture.area.get_or_insert(mark);
            }
            picture
        }
        Look::Words => {
            marks = old(colors.old_text, None);
            let mut picture = Picture::default();
            let mut shift = 0isize;
            for word in &what.words {
                let [from, to] = word.range;
                let start = from.character.saturating_add_signed(shift);
                let length = word.text.encode_utf16().count();
                shift += length as isize - (to.character - from.character) as isize;
                marks.extend(page.boxes(word.range).into_iter().map(|place| {
                    let clear = Hsla::transparent_black();
                    (place, clear, Some(colors.old_line))
                }));
                let Some((at, line)) = page.x(from).zip(pen.lines.first()) else {
                    continue;
                };
                let text = pen.shape(
                    0,
                    byte_at(line, start)..byte_at(line, start + length),
                    w,
                    cx,
                );
                let place = point(at + cell * 3., page.top(from.line) + height + px(4.));
                let paper = Bounds::new(place, size(text.width, height)).extend(gpui::Edges {
                    left: px(EDGE),
                    right: px(EDGE),
                    ..Default::default()
                });
                picture.boxes.push((paper, colors.editor, None));
                picture
                    .boxes
                    .push((paper, colors.new_text, Some(colors.new_line)));
                picture.texts.push((place, text));
                picture.area = Some(picture.area.map_or(paper, |all| all.union(&paper)));
            }
            picture
        }
        Look::Lines | Look::Wide | Look::Beside => {
            marks = old(colors.old_text, None);
            let rows = what.start..what.start + what.count;
            let reach = page.right(rows.clone());
            let widths = (0..pen.lines.len()).map(|line| pen.whole(line, w, cx).width);
            let width = widths.fold(px(0.), Pixels::max);
            let indent = |lines: &mut dyn Iterator<Item = Option<usize>>| lines.flatten().min();
            let new = indent(&mut pen.lines.iter().map(|line| indentation(line, pen.tab)));
            let text = page.editor.text();
            let was = indent(
                &mut rows
                    .clone()
                    .map(|line| indentation(&text.slice_line(line).to_string(), pen.tab)),
            );
            let left = [new, was].into_iter().flatten().min().unwrap_or(0);
            let fits = reach - origin + width + px(3. * BESIDE) < page.layout.clip.size.width;
            let is_beside =
                what.look == Look::Beside || what.look == Look::Wide && can_be_beside && fits;
            beside.set(Some(is_beside));
            let edge = px(EDGE);
            let left = origin + cell * left as f32;
            let place = |right: Pixels| {
                Bounds::from_corners(
                    point(left - edge, page.top(rows.start)),
                    point(
                        right + edge,
                        page.below(rows.end.saturating_sub(1)) - height * page.above as f32,
                    ),
                )
            };
            if is_beside {
                let next = rows.start..rows.start + what.count.max(pen.lines.len());
                let skip = cell * new.unwrap_or(0) as f32;
                let wanted = width - skip + edge * 2.;
                let clip = page.layout.clip;
                let x = page.right(next) + px(BESIDE);
                let x = x.min(clip.right() - wanted).max(clip.left() + edge);
                if what.count > 0 {
                    marks.push((place(reach), colors.old, Some(colors.old_line)));
                }
                let at = point(x, page.top(rows.start));
                stack(
                    pen,
                    what,
                    0..pen.lines.len(),
                    (at, skip, None),
                    height,
                    colors,
                    (w, cx),
                )
            } else {
                let right = reach.max(origin + width);
                marks.push((place(right), colors.old, Some(colors.old_line)));
                let at = point(left, page.below(rows.end.saturating_sub(1)));
                let skip = left - origin;
                stack(
                    pen,
                    what,
                    0..pen.lines.len(),
                    (at, skip, Some(right)),
                    height,
                    colors,
                    (w, cx),
                )
            }
        }
    };
    (marks, picture)
}

fn paint_boxes(boxes: &[(Bounds<Pixels>, Hsla, Option<Hsla>)], w: &mut Window) {
    for (place, back, line) in boxes {
        let round = if line.is_some() { px(RADIUS) } else { px(0.) };
        let width = if line.is_some() { px(1.) } else { px(0.) };
        let line = line.unwrap_or_else(Hsla::transparent_black);
        w.paint_quad(quad(*place, round, *back, width, line, Default::default()));
    }
}

/// What the sign at the edge says.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sign {
    Up,
    Down,
    Here,
    /// In another file. It is beside the cursor then.
    Away,
}

/// Where the sign is for a line at this height, and what it points at.
fn sign(top: Pixels, height: Pixels, area: Bounds<Pixels>) -> (Pixels, Sign) {
    let last = area.bottom() - height;
    if top < area.top() {
        (area.top(), Sign::Up)
    } else if top > last {
        (last, Sign::Down)
    } else {
        (top, Sign::Here)
    }
}

impl Workbench {
    /// A change in this editor: what is below the letters, and what is over
    /// them.
    pub(super) fn edit_layers(
        &self,
        editor: &Entity<EditorState>,
        letters: &Letters,
        tab: usize,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, AnyElement)> {
        let (change, step, is_collapsed) = self.change_in(editor, cx)?;
        let what = change.what.clone();
        let line = what.start + what.count.max(1) - 1;
        let others = [
            self.quick_diff_rows(editor),
            self.peek_rows(editor, cx),
            self.exception_rows(editor),
        ];
        let others = others.into_iter().flatten().filter(|(at, _)| *at == line);
        let above = self.rows_below(editor, line, cx) + others.map(|(_, rows)| rows).sum::<usize>();
        let can_be_beside = self.change_setting(change, edits::BESIDE) != "never";
        let (beside, has_room) = (change.beside.clone(), change.has_room.clone());
        let area = change.area.clone();
        let far_area = change.far.clone();
        let far = self.far_edit(change, step, tab, cx);
        let away = what.file.is_some().then_some(change.from);
        let tint = self.inline.tint.clone();
        let (letters, owner) = (letters.clone(), cx.weak_entity());
        let glyphs = [
            ("keyboard-tab", &TAB),
            ("arrow-up", &UP),
            ("arrow-down", &DOWN),
            ("arrow-right", &AWAY),
        ]
        .map(|(name, usual)| self.product_icons.get(name, usual).to_vec());
        let look = match step {
            Some(Step::Accept) => ("successful", 0x0078d4ff, 0x005fb8ff),
            Some(Step::Jump) => ("primary", 0x0078d466, 0x005fb880),
            None => ("secondary", 0x252526ff, 0xf3f3f3ff),
        };
        let part = |part: &str, dark, light| {
            theme::ink(
                cx,
                &format!("inlineEdit.gutterIndicator.{}{part}", look.0),
                dark,
                light,
            )
        };
        let back = part("Background", look.1, look.2);
        let text = match step {
            Some(_) => part("Foreground", 0xffffffff, 0xffffffff),
            None => part("Foreground", 0xccccccff, 0x3b3b3bff),
        };
        let marks = Rc::new(RefCell::new((Bounds::default(), vec![])));
        let below = marks.clone();
        let state = editor.clone();
        let over = canvas(
            move |_, w, cx| {
                let editor = state.read(cx);
                let layout = Layout::new(editor, &letters, w)?;
                let (clip, height) = (layout.clip, layout.height);
                let viewport = editor.input_bounds();
                let page = Page {
                    editor,
                    layout,
                    above,
                };
                let pen = Pen {
                    lines: &what.lines,
                    tint,
                    letters: &letters,
                    tab,
                    usual: rgb(theme::palette(cx).editor_text).into(),
                    alpha: 1.,
                };
                let known = beside.get();
                let (old, picture) = match is_collapsed || away.is_some() {
                    true => Default::default(),
                    false => draw(
                        &page,
                        &pen,
                        &what,
                        (can_be_beside, &beside),
                        has_room.get(),
                        (w, cx),
                    ),
                };
                if beside.get() != known {
                    // The lines below make room before it is drawn.
                    let owner = owner.clone();
                    w.defer(cx, move |_, cx| {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    });
                    return None;
                }
                area.set(picture.area.map(|place| place.intersect(&clip)));
                *marks.borrow_mut() = (clip, old);
                let top = page.top(away.unwrap_or(what.target[0].line));
                let (y, points) = sign(top, height, viewport);
                let points = away.map_or(points, |_| Sign::Away);
                let label = (what.look == Look::Jump && points == Sign::Here)
                    .then(|| page.x(what.target[0]))
                    .flatten();
                let press = |owner: WeakEntity<Workbench>| {
                    move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                        let _ = owner.update(cx, |app, cx| app.change_pressed(true, w, cx));
                    }
                };
                let glyph = &glyphs[match points {
                    Sign::Here => 0,
                    Sign::Up => 1,
                    Sign::Down => 2,
                    Sign::Away => 3,
                }];
                let name = match step {
                    Some(Step::Accept) => "Accept Suggested Edit",
                    _ => "Go to Suggested Edit",
                };
                let pill = |id: &'static str| {
                    row()
                        .id(id)
                        .named(Role::Button, name)
                        .h(height)
                        .justify_center()
                        .rounded(px(RADIUS))
                        .bg(rgba(back))
                        .cursor_pointer()
                        .occlude()
                        .child(icon(glyph, 14., text >> 8))
                };
                let mut signs = vec![];
                let left = (clip.left() - px(SIGN + 4.)).max(viewport.left());
                let sign = pill("suggested-edit")
                    .w(px(SIGN))
                    .on_click(press(owner.clone()));
                signs.push((point(left, y), sign.into_any_element()));
                if let Some(x) = label {
                    let hint = pill("suggested-place")
                        .px(px(4.))
                        .gap_1()
                        .text_size(px(11.))
                        .text_color(rgb(text >> 8))
                        .child("Tab to jump")
                        .on_click(press(owner.clone()));
                    signs.push((point(x + px(6.), y), hint.into_any_element()));
                }
                far_area.set(None);
                if let Some(mut far) = far.filter(|_| points != Sign::Here) {
                    let mut rows = vec![];
                    for line in far.near() {
                        let Some(place) = page.editor.row_bounds(line) else {
                            continue;
                        };
                        // A long line that goes on below leaves no room.
                        let count = (place.size.height / height).round().max(1.) as usize;
                        let end = match count {
                            1 => page.right(line..line + 1),
                            _ => clip.right(),
                        };
                        let tops = (0..count).map(|ix| place.top() + height * ix as f32);
                        rows.extend(tops.map(|top| (line, top, end)));
                    }
                    let sizes = (page.layout.cell, height);
                    let line = rgba(back).into();
                    let shown = far.draw(&rows, sizes, clip, (&letters, line), cx);
                    if let Some((place, width, element)) = shown {
                        far_area.set(Some(Bounds::new(place, size(width, far.height(height)))));
                        let element = element.on_click(press(owner.clone()));
                        signs.push((place, element.into_any_element()));
                    }
                }
                let space = size(AvailableSpace::MinContent, AvailableSpace::MinContent);
                for (place, sign) in &mut signs {
                    sign.layout_as_root(space, w, cx);
                    sign.prepaint_at(*place, w, cx);
                }
                let hit = area
                    .get()
                    .map(|area| w.insert_hitbox(area, HitboxBehavior::Normal));
                Some(Shown {
                    clip,
                    height,
                    picture,
                    signs,
                    hit,
                    owner,
                })
            },
            |_, shown: Option<Shown>, w, cx| {
                let Some(shown) = shown else {
                    return;
                };
                let clip = ContentMask { bounds: shown.clip };
                w.with_content_mask(Some(clip), |w| {
                    paint_boxes(&shown.picture.boxes, w);
                    paint_texts(&shown.picture.texts, shown.height, w, cx);
                });
                for (_, mut sign) in shown.signs {
                    sign.paint(w, cx);
                }
                let (Some(hit), owner) = (shown.hit, shown.owner) else {
                    return;
                };
                w.set_cursor_style(CursorStyle::PointingHand, &hit);
                w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                    if phase.capture() && event.button == MouseButton::Left && hit.is_hovered(w) {
                        cx.stop_propagation();
                        let _ = owner.update(cx, |app, cx| app.change_pressed(false, w, cx));
                    }
                });
            },
        );
        let under = canvas(
            |_, _, _| (),
            move |_, (), w, _| {
                let (clip, boxes) = &*below.borrow();
                w.with_content_mask(Some(ContentMask { bounds: *clip }), |w| {
                    paint_boxes(boxes, w)
                });
            },
        );
        Some((
            under.absolute().inset_0().size_full().into_any_element(),
            over.absolute().inset_0().size_full().into_any_element(),
        ))
    }

    /// Grey text at the cursor, in the colors of its language or in a font of
    /// its own.
    pub(super) fn grey_layer(
        &self,
        editor: &Entity<EditorState>,
        letters: &Letters,
        tab: usize,
    ) -> Option<AnyElement> {
        let lines = self.inline.tinted_lines(editor)?;
        let (state, letters, tint) = (editor.clone(), letters.clone(), self.inline.tint.clone());
        let layer = canvas(
            |_, _, _| (),
            move |_, (), w, cx| {
                let editor = state.read(cx);
                let at = editor.cursor();
                if !EditorMode::has_inline_completion(editor)
                    || !state.focus_handle(cx).is_focused(w)
                {
                    return;
                }
                let place = editor.range_to_bounds(&(at..at));
                let Some((layout, place)) = Layout::new(editor, &letters, w).zip(place) else {
                    return;
                };
                let before = at
                    - editor
                        .text()
                        .line_start_offset(editor.text().offset_to_point(at).row);
                let mut letters = letters.clone();
                if let Some(own) = tint.font() {
                    letters.font.family = own.family.clone();
                    letters.font.fallbacks = own.fallbacks.clone();
                }
                let grey = theme::ink(cx, "editorGhostText.foreground", 0xffff_ff56, 0x0000_0077);
                let (usual, alpha) = match tint.is_plain() {
                    true => (rgba(grey).into(), 1.),
                    false => (rgb(theme::palette(cx).editor_text).into(), FAINT),
                };
                let pen = Pen {
                    lines: &lines,
                    tint,
                    letters: &letters,
                    tab,
                    usual,
                    alpha,
                };
                let texts = lines.iter().enumerate().map(|(ix, line)| {
                    let (x, from) = if ix == 0 {
                        (place.left(), before)
                    } else {
                        (layout.origin, 0)
                    };
                    let at = point(x, place.top() + layout.height * ix as f32);
                    (at, pen.shape(ix, from..line.len(), w, cx))
                });
                let texts: Vec<_> = texts.collect();
                w.with_content_mask(
                    Some(ContentMask {
                        bounds: layout.clip,
                    }),
                    |w| {
                        paint_texts(&texts, layout.height, w, cx);
                    },
                );
            },
        );
        Some(layer.absolute().inset_0().size_full().into_any_element())
    }
}

fn paint_texts(
    texts: &[(Point<Pixels>, ShapedLine)],
    height: Pixels,
    w: &mut Window,
    cx: &mut App,
) {
    for (place, text) in texts {
        let _ = text.paint(*place, height, TextAlign::Left, None, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_become_spaces_up_to_the_next_stop() {
        let text = |line: &str, part| expand(line, part, 4, &[]).0;
        assert_eq!(text("\ta\tb", 0..4), "    a   b");
        // The part starts where it is in the whole line.
        assert_eq!(text("ab\tc", 2..4), "  c");
        assert_eq!(
            [
                indentation("\t  a", 4),
                indentation("  \ta", 4),
                indentation(" ", 4)
            ],
            [Some(6), Some(4), None]
        );
    }

    #[test]
    fn styles_are_as_long_as_their_letters() {
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let (text, runs) = expand("a\té x", 0..6, 4, &[(1..4, bold)]);
        assert_eq!(text, "a   é x");
        assert_eq!(
            runs,
            [(1, Default::default()), (5, bold), (2, Default::default())]
        );
        assert_eq!(
            [byte_at("é😀x", 1), byte_at("é😀x", 3), byte_at("é", 9)],
            [2, 6, 2]
        );
    }

    #[test]
    fn the_sign_stays_on_the_screen() {
        let area = Bounds::new(point(px(0.), px(100.)), size(px(50.), px(200.)));
        let sign = |top| sign(px(top), px(20.), area);
        assert_eq!(sign(150.), (px(150.), Sign::Here));
        assert_eq!(
            [sign(40.), sign(290.)],
            [(px(100.), Sign::Up), (px(280.), Sign::Down)]
        );
    }
}
