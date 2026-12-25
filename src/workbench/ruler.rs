//! Marks beside the scroll bar. The component draws them at the edge of its
//! text and does not tell which ones it has. If that is not the edge of the
//! editor, they are drawn here.
use super::*;
use gpui::{
    App, Bounds, EntityId, Global, Hsla, PaintQuad, Pixels, WeakEntity, fill, point, px, rgb, size,
};
use gpui_kit::base::{Scrollbar, ScrollbarHandle, input::EditorScrollbarContext};
use gpui_kit::component::input::{
    OverviewRulerDecoration as Mark, OverviewRulerDecorationCollection, OverviewRulerLane as Lane,
    RopeExt,
};
use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

const LEAST: f64 = 6.;

#[derive(Default)]
struct Known {
    marks: RefCell<Vec<Mark>>,
    shown: OverviewRulerDecorationCollection,
    /// The editor shows no marks at all.
    is_quiet: bool,
}

type Editors = HashMap<EntityId, (WeakEntity<EditorState>, Vec<Rc<Known>>)>;

#[derive(Default)]
struct All(Editors, HashMap<EntityId, WeakEntity<EditorState>>);

impl Global for All {}

/// An editor without marks, such as the text of a cell in a notebook.
pub(super) fn silence(editor: &Entity<EditorState>, cx: &mut App) {
    let quiet = &mut cx.default_global::<All>().1;
    quiet.retain(|_, editor| editor.is_upgradable());
    quiet.insert(editor.entity_id(), editor.downgrade());
}

/// Whether it is the text of a cell.
pub(super) fn is_silent(editor: EntityId, cx: &App) -> bool {
    cx.try_global::<All>()
        .is_some_and(|all| all.1.contains_key(&editor))
}

/// Some marks of one editor. Its text moves them along.
#[derive(Clone, Default)]
pub(super) struct Ruler(Rc<Known>);

impl Ruler {
    pub(super) fn new(
        state: &mut EditorState,
        marks: Vec<Mark>,
        cx: &mut Context<EditorState>,
    ) -> Self {
        let id = cx.entity_id();
        let is_quiet = cx.default_global::<All>().1.contains_key(&id);
        let marks = if is_quiet { Vec::new() } else { marks };
        let known = Rc::new(Known {
            shown: state.create_overview_ruler_decorations_collection(marks.clone(), cx),
            marks: RefCell::new(marks),
            is_quiet,
        });
        let editor = cx.weak_entity();
        let all = &mut cx.default_global::<All>().0;
        all.retain(|_, (editor, _)| editor.is_upgradable());
        let (_, list) = all.entry(id).or_insert_with(|| (editor, Vec::new()));
        list.push(known.clone());
        Self(known)
    }

    pub(super) fn set(&self, marks: Vec<Mark>, cx: &mut App) {
        if self.0.is_quiet {
            return;
        }
        self.0.marks.replace(marks.clone());
        self.0.shown.set(marks, cx);
    }

    pub(super) fn clear(&self, cx: &mut App) {
        self.set(Vec::new(), cx);
    }

    pub(super) fn dispose(&self, cx: &mut App) {
        self.0.shown.dispose(cx);
        for (_, list) in cx.default_global::<All>().0.values_mut() {
            list.retain(|known| !Rc::ptr_eq(known, &self.0));
        }
    }

    pub(super) fn get_ranges(&self, cx: &App) -> Vec<Range<usize>> {
        self.0.shown.get_ranges(cx)
    }
}

/// A mark: its lane, or 3 for the whole width, its top and bottom, and its
/// color.
pub(super) type Stripe = (u8, f64, f64, Hsla);

/// The part of a track for some rows. A short one grows around its middle.
pub(super) fn part(rows: &Range<usize>, line: f64, content: f64, track: f64) -> (f64, f64) {
    let at = |row: usize| track * (line * row as f64 / content).clamp(0., 1.);
    let (top, bottom) = (at(rows.start), at(rows.end));
    let height = (bottom - top).max(LEAST);
    let top = (top + (bottom - top - height) / 2.).clamp(0., (track - height).max(0.));
    (top, top + height)
}

/// The rows of a mark. An empty one is a line between two rows.
fn rows(state: &EditorState, range: &Range<usize>) -> Range<usize> {
    let (text, map) = (state.text(), state.display_map());
    let first = text.offset_to_point(range.start).row;
    let start = map.buffer_line_to_display_row(first);
    if range.is_empty() && !map.is_buffer_line_hidden(first) {
        let rows = map.buffer_line_to_display_row_range(first);
        let rows = rows.unwrap_or_default();
        let row = if text.line_start_offset(first) == range.start {
            rows.start
        } else {
            rows.end
        };
        return row..row;
    }
    let mut last = text.offset_to_point(range.end).row;
    if last > first && text.line_start_offset(last) == range.end {
        last -= 1;
    }
    let end = map.buffer_line_to_display_row_range(last);
    let end = end.map_or_else(|| map.buffer_line_to_display_row(last) + 1, |rows| rows.end);
    start..end.max(start + 1)
}

/// What an editor marks: the lanes, the parts of its text, and the colors.
pub(super) fn known(editor: EntityId, cx: &App) -> Vec<(u8, Range<usize>, Hsla)> {
    let all = cx.try_global::<All>();
    let Some((_, list)) = all.and_then(|all| all.0.get(&editor)) else {
        return Vec::new();
    };
    let usual = Hsla::from(rgb(theme::palette(cx).editor_text));
    let mut marks = Vec::new();
    for known in list {
        let ranges = known.shown.get_ranges(cx);
        for (mark, range) in known.marks.borrow().iter().zip(ranges) {
            let lane = match mark.lane() {
                Lane::Left => 0,
                Lane::Center => 1,
                Lane::Right => 2,
                _ => 3,
            };
            marks.push((lane, range, mark.color().unwrap_or(usual)));
        }
    }
    marks
}

/// All marks of an editor, on the track of its scroll bar.
pub(super) fn quads(
    state: &Entity<EditorState>,
    context: &EditorScrollbarContext,
    cx: &App,
) -> Vec<PaintQuad> {
    let editor = state.read(cx);
    let content = context.content_height_f64();
    let Some(line) = editor.line_height().filter(|_| content > 0.) else {
        return Vec::new();
    };
    let line = f64::from(f32::from(line));
    let view = context.viewport_bounds();
    let track = f64::from(f32::from(view.size.height));
    let marks = known(state.entity_id(), cx).into_iter();
    let marks = marks.map(|(lane, range, color)| {
        let (top, bottom) = part(&rows(editor, &range), line, content, track);
        (lane, top, bottom, color)
    });
    stripes(marks.collect(), view)
}

/// The marks on a track at the right edge of a place. Those that touch become
/// one.
pub(super) fn stripes(mut marks: Vec<Stripe>, view: Bounds<Pixels>) -> Vec<PaintQuad> {
    marks.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    marks.dedup_by(|next, last| {
        let joins = next.0 == last.0 && next.3 == last.3 && next.1 <= last.2 + 1.;
        if joins {
            last.2 = last.2.max(next.2);
        }
        joins
    });
    let width = Scrollbar::width();
    let third = width / 3.;
    let quad = |(lane, top, bottom, color): Stripe| {
        let (left, wide) = match lane {
            3 => (px(0.), width),
            lane => (third * f32::from(lane), third),
        };
        let origin = point(view.right() - width + left, view.top() + px(top as f32));
        fill(
            Bounds::new(origin, size(wide, px((bottom - top) as f32))),
            color,
        )
    };
    marks.into_iter().map(quad).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_marks_stay_inside_the_track() {
        assert_eq!(part(&(10..20), 20., 1000., 100.), (20., 40.));
        assert_eq!(part(&(10..11), 20., 1000., 100.), (18., 24.));
        assert_eq!(part(&(0..0), 20., 1000., 100.), (0., 6.));
        assert_eq!(part(&(49..50), 20., 1000., 100.), (94., 100.));
        assert_eq!(part(&(90..95), 20., 1000., 100.), (94., 100.));
    }
}
