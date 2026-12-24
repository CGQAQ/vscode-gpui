//! The editors of a merge: which one was used last, the rows without text
//! between their lines, and their common scrolling.
use super::{
    align::{BASE, Gap, Gaps, Map, Rules, gaps, shown},
    *,
};
use crate::{theme, workbench::diff::Spot};
use gpui::{App, Pixels, Subscription, px};
use gpui_kit::component::input::{
    OverviewRulerDecoration, OverviewRulerDecorationCollection, RopeExt, Spacer, SpacerProvider,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    ops::Range,
    rc::Rc,
};

/// The left side, the right side, the result and the base.
pub(super) type Editors = [Entity<EditorState>; 4];

/// Everything that painting needs, as it is after a change.
#[derive(Clone)]
pub(super) struct Sight {
    pub model: Rc<Model>,
    pub rules: Rules,
    /// Where the places are in each editor.
    pub places: [Vec<Range<usize>>; 4],
    pub gaps: Gaps,
}

impl Sight {
    pub fn new(model: Rc<Model>, rules: Rules) -> Self {
        let has_actions = |ix| SIDES.iter().any(|&side| actions::has(&model, ix, side));
        let gaps = gaps(&model, rules, has_actions);
        let count = 0..model.blocks.len();
        let places = [
            model.blocks.iter().map(|b| b.sides[0].clone()).collect(),
            model.blocks.iter().map(|b| b.sides[1].clone()).collect(),
            count.map(|ix| model.result_range(ix)).collect(),
            model.blocks.iter().map(|b| b.base.clone()).collect(),
        ];
        Self {
            model,
            rules,
            places,
            gaps,
        }
    }

    /// The place at a line of an editor.
    pub fn at(&self, editor: usize, line: usize) -> Option<usize> {
        let places = &self.places[editor];
        let ix = places.partition_point(|place| place.end < line);
        (ix..places.len())
            .take_while(|&ix| places[ix].start <= line)
            .find(|&ix| places[ix].contains(&line) || places[ix] == (line..line))
    }

    pub fn shows(&self, ix: usize) -> bool {
        shown(&self.model, ix, self.rules.all)
    }

    pub fn gap(&self, editor: usize, line: usize) -> Gap {
        self.gaps[editor].get(&line).copied().unwrap_or_default()
    }
}

struct Rows {
    gaps: BTreeMap<usize, Gap>,
    lines: usize,
}

impl SpacerProvider for Rows {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        let own = self.gaps.range(lines.start..=lines.end);
        own.filter_map(|(&line, gap)| {
            let rows = gap.commands + gap.fill;
            if line < self.lines {
                (line < lines.end).then(|| Spacer::above(line, rows))
            } else {
                Some(Spacer::below(line.checked_sub(1)?, rows))
            }
        })
        .collect()
    }
}

/// Keeps related lines of the editors next to each other.
pub(super) struct Scroll {
    editors: Editors,
    base: bool,
    rules: Rules,
    /// From each editor to each other one.
    maps: Vec<Vec<Map>>,
    /// Where each editor was, across and down.
    seen: [(Pixels, f64); 4],
    /// Which ones only follow, and get there with the next frame.
    waiting: [bool; 4],
    /// Move the others to the lines of this one as soon as they have a size.
    leader: Option<usize>,
    /// Lines of an editor to show then.
    first: Option<(usize, Range<usize>)>,
}

/// The distance from the top of a text to one of its lines.
fn top(state: &EditorState, line: usize, height: f64) -> f64 {
    let map = state.display_map();
    let rows = (line < state.text().lines_len())
        .then(|| map.buffer_line_to_display_row_range(line))
        .flatten();
    rows.map_or_else(|| map.display_row_count(), |rows| rows.start) as f64 * height
}

fn line_height(state: &EditorState) -> Option<f64> {
    let height = f64::from(f32::from(state.line_height()?));
    (height > 0. && state.display_map().wrap_row_count() > 0).then_some(height)
}

/// The scroll position that shows the lines another editor has at its top.
fn follow(from: &EditorState, to: &EditorState, map: &Map) -> Option<f64> {
    let (own, other) = (line_height(from)?, line_height(to)?);
    let at = -from.scroll_y_f64();
    let line = (from.display_map()).display_row_to_buffer_line((at / own) as usize);
    let (from_lines, to_lines) = map.at(line);
    let [start, end] = [from_lines.start, from_lines.end].map(|line| top(from, line, own));
    let [first, last] = [to_lines.start, to_lines.end].map(|line| top(to, line, other));
    let part = if end > start {
        ((at - start) / (end - start)).min(1.)
    } else {
        0.
    };
    Some(-(first + (last - first) * part).max(0.))
}

impl Scroll {
    fn is_shown(&self, editor: usize) -> bool {
        editor != BASE || self.base
    }

    /// Whether two editors have the same height for the same lines.
    fn joined(&self, a: usize, b: usize) -> bool {
        let own = |editor| match editor {
            RESULT => self.rules.result,
            BASE => self.rules.base,
            _ => true,
        };
        own(a) && own(b)
    }

    fn position(&self, editor: usize, cx: &App) -> (Pixels, f64) {
        let state = self.editors[editor].read(cx);
        (state.scroll_offset().x, state.scroll_y_f64())
    }

    fn has_moved(&self, editor: usize, cx: &App) -> bool {
        let (now, seen) = (self.position(editor, cx), self.seen[editor]);
        (now.0 - seen.0).abs() > px(0.5) || (now.1 - seen.1).abs() > 0.5
    }

    /// An editor may have scrolled.
    fn moved(&mut self, editor: usize, cx: &mut App) {
        if self.is_shown(editor) && !self.waiting[editor] && self.has_moved(editor, cx) {
            self.lead(editor, cx);
        }
    }

    fn lead(&mut self, leader: usize, cx: &mut App) {
        let (x, y) = self.position(leader, cx);
        self.seen[leader] = (x, y);
        for editor in (0..4).filter(|&editor| editor != leader) {
            if !self.is_shown(editor) {
                continue;
            }
            let state = self.editors[editor].read(cx);
            let y = if self.joined(leader, editor) {
                Some(y)
            } else {
                let from = self.editors[leader].read(cx);
                follow(from, state, &self.maps[leader][editor])
            };
            let (now_x, now_y) = (state.scroll_offset().x, state.scroll_y_f64());
            let Some(y) = y else { continue };
            let stays = (now_x - x).abs() <= px(0.5) && (now_y - y).abs() <= 0.5;
            if stays && !self.waiting[editor] {
                self.seen[editor] = (now_x, now_y);
                continue;
            }
            self.waiting[editor] = true;
            self.editors[editor].update(cx, |state, cx| {
                state.set_scroll_offset(gpui::point(x, px(y as f32)), cx);
                state.set_scroll_y_f64(y, cx);
            });
        }
    }

    /// The editors have their places in this frame. One may have scrolled to
    /// show its cursor. Tells whether another frame has to follow.
    pub fn settle(&mut self, cx: &mut App) -> bool {
        if let Some((editor, lines)) = self.first.take() {
            if !reveal(&self.editors[editor], lines.clone(), 0.5, cx) {
                self.first = Some((editor, lines));
            }
            // The others follow when this one is there.
            return true;
        }
        for editor in 0..4 {
            if std::mem::take(&mut self.waiting[editor]) {
                self.seen[editor] = self.position(editor, cx);
            }
        }
        let leader = self.leader.take();
        let leader = leader
            .or_else(|| (0..4).find(|&editor| self.is_shown(editor) && self.has_moved(editor, cx)));
        if let Some(leader) = leader {
            self.lead(leader, cx);
        }
        self.waiting.contains(&true)
    }
}

pub(super) struct Panes {
    pub editors: Editors,
    pub sight: Rc<Sight>,
    pub scroll: Rc<RefCell<Scroll>>,
    /// The editor that had the focus last, and the line of its cursor.
    pub last: Cell<usize>,
    pub line: Cell<usize>,
    /// The conflicts in the scroll bars.
    marks: [OverviewRulerDecorationCollection; 4],
    _events: Vec<Subscription>,
}

fn cursor_line(editor: &Entity<EditorState>, cx: &App) -> usize {
    editor.read(cx).cursor_position().line as usize
}

impl Panes {
    pub fn new(
        editors: Editors,
        model: Rc<Model>,
        layout: Layout,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Self {
        let key = editors[RESULT].entity_id().as_u64();
        let mut events = Vec::new();
        for (ix, editor) in editors.iter().enumerate() {
            events.push(cx.observe_here(editor, w, move |app, editor, _, cx| {
                let Some(merge) = app.git_merges.get_mut(&key) else {
                    return;
                };
                let panes = &merge.panes;
                panes.scroll.borrow_mut().moved(ix, cx);
                let line = cursor_line(&editor, cx);
                if panes.last.get() == ix && panes.line.replace(line) != line {
                    merge.picked = None;
                    cx.notify();
                }
            }));
        }
        let rules = layout.rules();
        let scroll = Scroll {
            editors: editors.clone(),
            base: layout.show_base,
            rules,
            maps: Vec::new(),
            seen: [(px(0.), 0.); 4],
            waiting: [false; 4],
            leader: None,
            first: None,
        };
        let marks = editors.each_ref().map(|editor| {
            editor.update(cx, |state, cx| {
                state.create_overview_ruler_decorations_collection(Vec::new(), cx)
            })
        });
        let panes = Self {
            sight: Rc::new(Sight::new(model, rules)),
            marks,
            editors,
            scroll: Rc::new(RefCell::new(scroll)),
            last: Cell::new(RESULT),
            line: Cell::new(0),
            _events: events,
        };
        panes.show(None, cx);
        panes
    }

    /// Change what is known about the merge. `refresh` comes next.
    pub fn edit(&mut self, change: impl FnOnce(&mut Model)) {
        change(Rc::make_mut(&mut Rc::make_mut(&mut self.sight).model));
    }

    /// The model or the layout has changed.
    pub fn refresh(&mut self, layout: Layout, cx: &mut App) {
        let next = Sight::new(self.sight.model.clone(), layout.rules());
        let old = std::mem::replace(&mut self.sight, Rc::new(next));
        let mut scroll = self.scroll.borrow_mut();
        if (scroll.rules, scroll.base) != (layout.rules(), layout.show_base) {
            scroll.leader = Some(match self.last.get() {
                BASE => RESULT,
                last => last,
            });
        }
        scroll.rules = layout.rules();
        scroll.base = layout.show_base;
        drop(scroll);
        self.show(Some(&old), cx);
    }

    fn show(&self, old: Option<&Sight>, cx: &mut App) {
        let sight = &self.sight;
        for (ix, editor) in self.editors.iter().enumerate() {
            let text = sight.model.text(ix);
            let lines = text.len();
            let same = old.is_some_and(|old| old.gaps[ix] == sight.gaps[ix]);
            if !same || ix == RESULT {
                let rows = Rows {
                    gaps: sight.gaps[ix].clone(),
                    lines,
                };
                editor.update(cx, |state, cx| {
                    state.set_spacer_provider(Some(Rc::new(rows)), cx);
                });
            }
            let places = sight.places[ix].iter().enumerate();
            let conflicts = places.filter(|(ix, _)| sight.model.blocks[*ix].conflicting());
            let marks = conflicts.map(|(ix, place)| {
                let start = |line| text.offset(Spot { line, column: 0 });
                let end = start(place.end).max(start(place.start) + 1) - 1;
                let color = if sight.model.done(ix) {
                    (
                        "mergeEditor.conflict.handled.minimapOverViewRuler",
                        0xadaca8ee,
                    )
                } else {
                    (
                        "mergeEditor.conflict.unhandled.minimapOverViewRuler",
                        0xfcba03ff,
                    )
                };
                let color = theme::ink(cx, color.0, color.1, color.1);
                OverviewRulerDecoration::new(start(place.start)..end)
                    .with_color(gpui::rgba(color).into())
            });
            let marks = marks.collect();
            self.marks[ix].set(marks, cx);
        }
        let model = &sight.model;
        let maps = |from| (0..4).map(move |to| Map::new(model, from, to)).collect();
        self.scroll.borrow_mut().maps = (0..4).map(maps).collect();
    }

    /// Show a place in the middle as soon as the editors have a size.
    pub fn start_at(&self, ix: usize) {
        self.scroll.borrow_mut().first = Some((0, self.sight.places[0][ix].clone()));
    }

    /// The cursor moved with the text and not by itself.
    pub fn keep_line(&self, cx: &App) {
        self.line
            .set(cursor_line(&self.editors[self.last.get()], cx));
    }
}

/// Scroll to lines that are not visible yet. A part of the free space is above
/// them.
pub(super) fn reveal(
    editor: &Entity<EditorState>,
    lines: Range<usize>,
    part: f64,
    cx: &mut App,
) -> bool {
    editor.update(cx, |state, cx| {
        let Some(height) = line_height(state) else {
            return false;
        };
        let area = f64::from(f32::from(state.input_bounds().size.height));
        let [start, end] = [lines.start, lines.end].map(|line| top(state, line, height));
        let now = -state.scroll_y_f64();
        if start < now + height || end.max(start + height) > now + area {
            let room = (area - (end - start)).max(0.) * part;
            state.set_scroll_y_f64(-(start - room).max(0.), cx);
        }
        true
    })
}
