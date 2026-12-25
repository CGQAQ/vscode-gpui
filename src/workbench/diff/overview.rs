//! Marks beside the scroll bar of a comparison: its changes, and what the
//! editors of both texts would mark there.
use super::*;
use crate::workbench::ruler;
use gpui::{App, Bounds, Rgba, canvas, fill, point, rgba, size};
use gpui_kit::{base::Scrollbar, component::input::RopeExt};

/// The color of the changes on a side, twice as strong as behind their text.
pub(in crate::workbench) fn color(side: usize, cx: &App) -> Rgba {
    let kind = ["removed", "inserted"][side];
    let own = format!("diffEditorOverview.{kind}Foreground");
    let named = theme::ink(cx, &own, 0, 0);
    if named != 0 {
        return rgba(named);
    }
    let usual = [(0xff000033, 0xff000033), (0x9ccc2c33, 0x9ccc2c40)][side];
    let text = format!("diffEditor.{kind}TextBackground");
    let text = theme::ink(cx, &text, usual.0, usual.1);
    rgba(text & !0xff | ((text & 0xff) * 2).min(0xff))
}

/// The rows of the list with some lines of a side.
fn rows_of(rows: &Rows, model: &Model, side: Side, lines: &Range<usize>) -> Option<Range<usize>> {
    let row = |line| match side {
        Side::Old => model.original_row(line, rows.layout()),
        Side::New => model.modified_row(line, rows.layout()),
    };
    let last = lines.end.max(lines.start + 1) - 1;
    let (first, last) = (row(lines.start)?, row(last)?);
    Some(rows.display(first)..rows.below(last))
}

/// Where the changes are. In two columns, both sides of one are as high.
fn changes(rows: &Rows, model: &Model) -> Vec<(Side, Range<usize>)> {
    let layout = rows.layout();
    let mut all = Vec::new();
    for change in &model.changes {
        let (old, new) = change.ranges();
        for (side, lines) in Side::BOTH.into_iter().zip([old, new]) {
            if lines.is_empty() {
                continue;
            }
            all.extend(match layout {
                Layout::Split => {
                    let last = change.end(layout) - 1;
                    Some((side, rows.display(change.start(layout))..rows.below(last)))
                }
                Layout::Unified => rows_of(rows, model, side, &lines).map(|rows| (side, rows)),
            });
        }
    }
    all
}

impl DiffEditor {
    /// Place this over the lines and below the scroll bar. `count` is the number
    /// of rows with the empty ones at the end.
    pub(super) fn overview(
        &self,
        rows: &Rc<Rows>,
        count: usize,
    ) -> impl IntoElement + Styled + use<> {
        let (rows, model, tall) = (rows.clone(), self.state.model(), self.state.tall());
        let right = self.right.as_ref().map(|right| right.editor.clone());
        let editors = Side::BOTH.map(|side| match &right {
            Some(right) if side == Side::New => Some(right.clone()),
            _ => self.text(side).map(|doc| doc.editor.clone()),
        });
        canvas(
            |_, _, _| (),
            move |view, (), w, cx| {
                let track = f64::from(f32::from(view.size.height));
                let line = f64::from(tall);
                let content = (line * count as f64).max(track);
                if content <= 0. {
                    return;
                }
                let part = |rows: &Range<usize>| ruler::part(rows, line, content, track);
                let half = view.size.width / 2.;
                for (side, rows) in changes(&rows, &model) {
                    let (top, bottom) = part(&rows);
                    let at = point(half * side.index() as f32, px(top as f32));
                    let area = size(half, px((bottom - top) as f32));
                    let mark = Bounds::new(view.origin + at, area);
                    w.paint_quad(fill(mark, color(side.index(), cx)));
                }
                let mut marks = Vec::new();
                for (side, editor) in Side::BOTH.into_iter().zip(&editors) {
                    let Some(editor) = editor else { continue };
                    let known = ruler::known(editor.entity_id(), cx);
                    let text = editor.read(cx).text();
                    marks.extend(known.into_iter().filter_map(|(lane, range, color)| {
                        let line = |at| text.offset_to_point(at).row;
                        let first = line(range.start);
                        let mut end = line(range.end) + 1;
                        if end - 1 > first && text.line_start_offset(end - 1) == range.end {
                            end -= 1;
                        }
                        let (top, bottom) = part(&rows_of(&rows, &model, side, &(first..end))?);
                        Some((lane, top, bottom, color))
                    }));
                }
                for mark in ruler::stripes(marks, view) {
                    w.paint_quad(mark);
                }
            },
        )
        .absolute()
        .right_0()
        .bottom_0()
        .w(Scrollbar::width())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_marked_on_the_sides_that_have_lines_of_it() {
        let old = "a\nb\nc\nd\ne\n";
        let new = "a\nB\nB2\nB3\nc\ne\nf\n";
        let model = Arc::new(Model::new(old.to_owned(), new.to_owned()));
        let marks = |layout| -> Vec<_> {
            let rows = Rows::plain(model.clone(), layout);
            let all = changes(&rows, &model).into_iter();
            all.map(|(side, rows)| (side.index(), rows)).collect()
        };
        // The gap below the changed line counts as a part of the change.
        let split = [(0, 1..4), (1, 1..4), (0, 5..6), (1, 7..8)];
        assert_eq!(marks(Layout::Split), split);
        let unified = [(0, 1..2), (1, 2..5), (0, 6..7), (1, 8..9)];
        assert_eq!(marks(Layout::Unified), unified);
    }

    #[test]
    fn lines_are_found_in_the_rows_of_their_side() {
        let model = Arc::new(Model::new("a\nb\nc\n".into(), "a\nc\nd\n".into()));
        let rows = Rows::plain(model.clone(), Layout::Split);
        let of = |side, lines: Range<usize>| rows_of(&rows, &model, side, &lines);
        assert_eq!(of(Side::Old, 1..3), Some(1..3));
        assert_eq!(of(Side::New, 1..2), Some(2..3));
        assert_eq!(of(Side::New, 1..1), Some(2..3));
        assert_eq!(of(Side::New, 7..8), None);
    }
}
