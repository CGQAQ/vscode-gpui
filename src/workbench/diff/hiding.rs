//! Hidden unchanged lines beside an editor. They are folded in its text. The
//! controls in their place are on top of it, since a fold keeps the first line
//! of a text, and nothing but a control can cover that one.
use super::{rows::Extra, *};
use crate::workbench::EditorState;
use gpui::{App, AvailableSpace, Entity, Window, canvas, point, size};
use gpui_kit::{
    base::actions::{SelectLeft, SelectRight, SelectUp},
    component::input::{FoldRange, MoveLeft, MovePageUp, MoveRight, MoveUp, RopeExt},
};
use serde_json::Value;

#[derive(Default)]
pub(super) struct Hiding {
    folds: RefCell<Rc<[FoldRange]>>,
    /// The first line that is not hidden.
    first: Cell<usize>,
    /// The ends of all selections in the last frame.
    cursors: RefCell<Option<Vec<usize>>>,
}

/// Whether the empty line at the end is hidden with those before it.
pub(super) fn hides_end(model: &Model, extra: &Extra) -> bool {
    let last = extra.hidden.last().map(|(_, lines)| lines);
    let last = last.filter(|lines| !lines.is_empty() && lines.end == model.new.len());
    // The original can go on after them.
    let row = last.and_then(|lines| model.modified_row(lines.end - 1, Layout::Split));
    row.is_some_and(|row| row + 1 == model.rows(Layout::Split))
}

/// A fold keeps its first line and the one after it.
fn folds(hidden: Vec<Range<usize>>, lines: usize) -> Rc<[FoldRange]> {
    let folds = hidden.into_iter().filter_map(|hidden| {
        let (start, end) = (hidden.start.saturating_sub(1), hidden.end.min(lines));
        (start + 1 < end).then(|| FoldRange::new(start, end))
    });
    folds.collect()
}

impl Right {
    pub(super) fn set_folds(&self, rows: &Rows, cx: &mut App) {
        let lines = self.editor.read(cx).text().lines_len();
        *self.hiding.folds.borrow_mut() = folds(rows.folded(), lines);
        self.hiding.first.set(rows.first());
        self.fold(cx);
    }

    /// An editor opens folds beside a change, and it finds others by itself.
    pub(super) fn fold(&self, cx: &mut App) {
        let folds = self.hiding.folds.borrow().clone();
        let state = self.editor.read(cx);
        if state.fold_candidates() == &*folds && state.display_map().folded_ranges() == &*folds {
            return;
        }
        self.editor.update(cx, |state, cx| {
            state.unfold_all(cx);
            state.apply_highlighter_fold_candidates(folds.to_vec(), cx);
            state.fold_all(cx);
        });
    }

    /// Show hidden lines that a cursor went to.
    fn reveal_cursors(&self, state: &State, cx: &App) {
        let editor = self.editor.read(cx);
        let ranges = editor.selections().into_iter().map(|(range, _)| range);
        let ends = Vec::from_iter(ranges.flat_map(|range| [range.start, range.end]));
        let mut cursors = self.hiding.cursors.borrow_mut();
        let last = cursors.replace(ends);
        let side = self.side;
        let Some(count) = state.source(side).len().checked_sub(1) else {
            return;
        };
        if last.is_none() || last == *cursors {
            return;
        }
        state.sync_regions();
        let line = |&at: &usize| editor.text().offset_to_point(at).row.min(count);
        let mut shows = false;
        for ends in cursors.iter().flat_map(|ends| ends.chunks(2)) {
            for line in [line(&ends[0]), line(&ends[1])] {
                // Only lines that are the same on both sides are hidden.
                let line = state.modified_beside(side, line);
                let regions = &mut state.regions.borrow_mut().list;
                shows |= line.is_some_and(|line| regions::reveal(regions, [line; 2]));
            }
        }
        if shows {
            // The place of the editor counts all lines, and the list knows better.
            self.follow_list();
            state.bring(side, self.cursor_line(cx).min(count));
        }
    }
}

impl State {
    /// Scroll to a line of a side that is not on the screen.
    fn bring(&self, side: Side, line: usize) {
        let layout = self.layout();
        let Some(row) = self.model().side_row(side, line, layout) else {
            return;
        };
        self.goal.set(Some((row, layout)));
        let row = self.rows.borrow().display(row);
        self.scroll.scroll_to_item(row, ScrollStrategy::Center);
    }
}

/// The controls in place of hidden lines, above the editor.
pub(super) fn layer(
    state: &Rc<State>,
    rows: &Rc<Rows>,
    style: Style,
    cx: &mut Context<Workbench>,
) -> Div {
    let (state, rows, owner) = (state.clone(), rows.clone(), cx.weak_entity());
    let (letters, tall) = (state.letters(), px(style.tall));
    let layer = canvas(
        move |area, w, cx| {
            let top = state.top();
            let bottom = top + area.size.height / tall;
            let seen = (rows.controls())
                .filter(|(_, at)| (at.start as f32) < bottom && at.end as f32 > top)
                .map(|(region, at)| {
                    let origin = area.origin + point(px(0.), tall * (at.start as f32 - top));
                    let room = size(area.size.width, tall * at.len() as f32);
                    let mut control = div()
                        .size_full()
                        .bg(rgb(style.colors.editor))
                        .block_mouse_except_scroll()
                        .child(toolbar::hidden(&state, region, at.start, style, &owner))
                        .into_any_element();
                    control.prepaint_as_root(origin, room.map(AvailableSpace::Definite), w, cx);
                    control
                });
            seen.collect::<Vec<_>>()
        },
        |_, controls, w, cx| {
            for mut control in controls {
                control.paint(w, cx);
            }
        },
    );
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .font(letters.font)
        .child(layer.size_full())
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Up,
    PageUp,
    Left,
    Right,
}

impl Right {
    /// Whether a key would take a cursor from its line to a hidden one.
    fn meets_hidden(&self, way: Way, cx: &App) -> bool {
        let first = self.hiding.first.get();
        let editor = self.editor.read(cx);
        let (text, map) = (editor.text(), editor.display_map());
        let hides =
            |line| line < text.lines_len() && (line < first || map.is_buffer_line_hidden(line));
        editor.selections().iter().any(|selection| {
            let head = select::ends(selection).1;
            let at = text.offset_to_point(head);
            match way {
                Way::Up => first > 0 && at.row <= first,
                Way::PageUp => first > 0,
                Way::Left => at.column == 0 && at.row > 0 && hides(at.row - 1),
                Way::Right => {
                    let next = at.row + 1;
                    hides(next) && head + 1 == text.line_start_offset(next)
                }
            }
        })
    }
}

impl Workbench {
    /// The arrow keys of an editor would go to the next hidden line.
    pub(super) fn keys_over_hidden(
        &self,
        editor: &Entity<EditorState>,
        area: Div,
        cx: &Context<Self>,
    ) -> Div {
        let keys = self.keys_of(editor, cx);
        area.capture_action(
            keys.handler::<MoveUp>(|app, of, w, cx| {
                app.go_over_hidden(of, Way::Up, "cursorUp", w, cx)
            }),
        )
        .capture_action(keys.handler::<SelectUp>(|app, of, w, cx| {
            app.go_over_hidden(of, Way::Up, "cursorUpSelect", w, cx)
        }))
        .capture_action(keys.handler::<MovePageUp>(|app, of, w, cx| {
            app.go_over_hidden(of, Way::PageUp, "cursorPageUp", w, cx)
        }))
        .capture_action(keys.handler::<MoveLeft>(|app, of, w, cx| {
            app.go_over_hidden(of, Way::Left, "cursorLeft", w, cx)
        }))
        .capture_action(keys.handler::<SelectLeft>(|app, of, w, cx| {
            app.go_over_hidden(of, Way::Left, "cursorLeftSelect", w, cx)
        }))
        .capture_action(keys.handler::<MoveRight>(|app, of, w, cx| {
            app.go_over_hidden(of, Way::Right, "cursorRight", w, cx)
        }))
        .capture_action(keys.handler::<SelectRight>(|app, of, w, cx| {
            app.go_over_hidden(of, Way::Right, "cursorRightSelect", w, cx)
        }))
    }

    fn go_over_hidden(
        &mut self,
        editor: &Entity<EditorState>,
        way: Way,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let right = self.around(editor).and_then(|diff| diff.right.clone());
        if !right.is_some_and(|right| right.meets_hidden(way, cx)) {
            return false;
        }
        // Nothing is above the first line, whoever knows the way there.
        self.move_cursor(id, &Value::Null, false, w, cx) || way == Way::Up
    }

    pub(super) fn reveal_cursors(&self, ix: usize, right: &Right, now: (u64, bool), cx: &App) {
        // The lines of another text do not count.
        if let Some(diff) = self.seated(ix)
            && right.compared.get() == Some(now)
        {
            right.reveal_cursors(&diff.state, cx);
        }
    }

    /// Whether a comparison has a control in place of the first line.
    pub(in crate::workbench) fn hides_first_line(&self, editor: &Entity<EditorState>) -> bool {
        self.around(editor).is_some_and(|diff| {
            let right = diff.right.as_ref();
            right.is_some_and(|right| right.hiding.first.get() > 0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_leave_the_line_above_and_the_first_one() {
        let ends = |hidden: &[Range<usize>], lines| {
            let folds = folds(hidden.to_vec(), lines);
            Vec::from_iter(folds.iter().map(|fold| (fold.start_line, fold.end_line)))
        };
        assert_eq!(ends(&[0..17, 24..47], 100), [(0, 17), (23, 47)]);
        assert_eq!(ends(&[4..5, 90..101], 101), [(3, 5), (89, 101)]);
        // The control covers a single first line.
        assert!(ends(&[Range { start: 0, end: 1 }], 100).is_empty());
        // The text can be shorter already than the one that was compared.
        assert_eq!(ends(&[24..47, 60..90], 30), [(23, 30)]);
    }
}
