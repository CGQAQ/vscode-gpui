//! A cursor that steps over the spaces of an indentation as if they were tabs.
//! The rules are those of the atomic tab moves in VS Code.
use super::*;
use document::indentation::leading;
use gpui_kit::component::input::Rope;
use linked::Position;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Toward {
    Left,
    Right,
    /// Where the mouse puts a cursor.
    Nearest,
}

/// The tab stop for a cursor in the indentation of a line. None if the cursor
/// moves by one letter there, as in front of a step that is not complete.
pub(super) fn stop(line: &str, at: usize, tab: usize, toward: Toward) -> Option<usize> {
    let tab = tab.max(1);
    let indent = leading(line).as_bytes();
    let mut columns = vec![0];
    for byte in indent {
        let column = *columns.last()?;
        columns.push(match byte {
            b'\t' => column + tab - column % tab,
            _ => column + 1,
        });
    }
    let column = *columns.get(at)?;
    let over = column % tab;
    let left = match toward {
        Toward::Left => true,
        Toward::Right => false,
        Toward::Nearest if over == 0 => return Some(at),
        Toward::Nearest => over * 2 <= tab,
    };
    if left {
        let start = (0..at).rev().find(|at| columns[*at] % tab == 0)?;
        columns.contains(&(columns[start] + tab)).then_some(start)
    } else {
        let next = column + tab - over;
        (at..columns.len()).find(|at| columns[*at] == next)
    }
}

/// The tab stop nearest to a place in a text.
pub(in crate::workbench) fn nearest(text: &Rope, at: usize, tab: Option<usize>) -> usize {
    let Some(tab) = tab else {
        return at;
    };
    let row = text.offset_to_point(at).row;
    let start = text.line_start_offset(row);
    let line = text.slice(start..text.line_end_offset(row)).to_string();
    stop(&line, at - start, tab, Toward::Nearest).map_or(at, |stop| start + stop)
}

/// Bring a cursor that the mouse has just put here to the nearest tab stop.
pub(in crate::workbench) fn snap(
    editor: &Entity<EditorState>,
    at: usize,
    tab: Option<usize>,
    cx: &mut gpui::App,
) {
    let state = editor.read(cx);
    let to = nearest(state.text(), at, tab);
    if to == at || state.is_composing() {
        return;
    }
    let mut ranges = state.selections();
    for (range, reversed) in &mut ranges {
        let (anchor, head) = match *reversed {
            true => (range.end, range.start),
            false => (range.start, range.end),
        };
        if head == at {
            let anchor = if anchor == head { to } else { anchor };
            (*range, *reversed) = (to.min(anchor)..to.max(anchor), to < anchor);
        }
    }
    if ranges != state.selections() {
        let place = Position::capture(state).with(ranges);
        editor.update(cx, |state, cx| place.restore(state, cx));
    }
}

impl settings::Settings {
    /// The size of a tab if the cursor stops only there.
    pub(in crate::workbench) fn tab_stops(
        &self,
        path: Option<&Path>,
        language: &str,
        tab: usize,
    ) -> Option<usize> {
        (self.at(path, "editor.stickyTabStops", language) == true).then_some(tab)
    }
}

impl Workbench {
    /// Left or Right in an indentation. False leaves the key to the editor.
    fn step(
        &mut self,
        editor: &Entity<EditorState>,
        right: bool,
        select: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = editor.read(cx);
        let Some(target) = self.shown_target(editor).filter(|_| !state.is_composing()) else {
            return false;
        };
        let path = target.path.as_deref();
        let tab = target.indent.tab_size;
        let Some(tab) = self.settings.tab_stops(path, &target.language, tab) else {
            return false;
        };
        let (text, selections) = (state.value(), state.selections());
        let rows = Rows::new(state, &text, tab).stopping(true);
        let stops = |(range, reversed): &Selection| {
            let head = if *reversed { range.start } else { range.end };
            (select || range.is_empty()) && rows.stop(head, right).is_some()
        };
        if !selections.iter().any(stops) {
            return false;
        }
        let motion = Motion {
            to: Destination::Horizontal { right, half: false },
            count: 1,
            select,
        };
        let step = |selection| {
            let several = selections.len() > 1;
            motion
                .apply(&rows, selection, Goal::default(), Rules::default(), several)
                .0
        };
        let next = selections.iter().map(step).collect();
        self.leave_inline(cx);
        editor.update(cx, |state, cx| state.set_selections(next, cx));
        true
    }

    pub(in crate::workbench) fn step_left(
        &mut self,
        editor: &Entity<EditorState>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.step(editor, false, false, cx)
    }

    pub(in crate::workbench) fn step_right(
        &mut self,
        editor: &Entity<EditorState>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.step(editor, true, false, cx)
    }

    pub(in crate::workbench) fn select_left(
        &mut self,
        editor: &Entity<EditorState>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.step(editor, false, true, cx)
    }

    pub(in crate::workbench) fn select_right(
        &mut self,
        editor: &Entity<EditorState>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.step(editor, true, true, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_stop_where_a_tab_would_end() {
        type Stops = &'static [isize];
        const NO: isize = -1;
        let cases: [(&str, Stops, Stops, Stops); 6] = [
            (
                "        ",
                &[NO, 0, 0, 0, 0, 4, 4, 4, 4, NO],
                &[4, 4, 4, 4, 8, 8, 8, 8, NO, NO],
                &[0, 0, 0, 4, 4, 4, 4, 8, 8, NO],
            ),
            (" \t", &[NO, 0, 0, NO], &[2, 2, NO, NO], &[0, 0, 2, NO]),
            ("\t ", &[NO, 0, NO, NO], &[1, NO, NO, NO], &[0, 1, NO, NO]),
            (
                " \t ",
                &[NO, 0, 0, NO, NO],
                &[2, 2, NO, NO, NO],
                &[0, 0, 2, NO, NO],
            ),
            (
                "        A",
                &[NO, 0, 0, 0, 0, 4, 4, 4, 4, NO, NO],
                &[4, 4, 4, 4, 8, 8, 8, 8, NO, NO, NO],
                &[0, 0, 0, 4, 4, 4, 4, 8, 8, NO, NO],
            ),
            (
                "      foo",
                &[NO, 0, 0, 0, 0, NO, NO, NO, NO, NO, NO],
                &[4, 4, 4, 4, NO, NO, NO, NO, NO, NO, NO],
                &[0, 0, 0, 4, 4, NO, NO, NO, NO, NO, NO],
            ),
        ];
        for (line, left, right, nearest) in cases {
            for (toward, expected) in [
                (Toward::Left, left),
                (Toward::Right, right),
                (Toward::Nearest, nearest),
            ] {
                let found = (0..expected.len())
                    .map(|at| stop(line, at, 4, toward).map_or(NO, usize::cast_signed));
                assert_eq!(found.collect::<Vec<_>>(), expected, "{line:?} {toward:?}");
            }
        }
        assert_eq!(stop("   ", 1, 3, Toward::Nearest), Some(0));
        assert_eq!(stop("   ", 2, 3, Toward::Nearest), Some(3));
    }

    #[test]
    fn the_mouse_only_snaps_in_an_indentation() {
        let text = Rope::from("a    b\n        中");
        let near = |at| nearest(&text, at, Some(4));
        assert_eq!([near(2), near(3), near(7)], [2, 3, 7]);
        assert_eq!([near(9), near(10), near(15)], [7, 11, 15]);
        assert_eq!(near(text.len()), text.len());
        assert_eq!(nearest(&text, 9, None), 9);
    }
}
