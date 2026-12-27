//! The commands and keys of the viewer, and what follows its chosen line.
use super::{many::Goal, *};
use crate::workbench::signals::Signal;
use gpui::{App, KeyDownEvent, Modifiers, Window};

pub(in crate::workbench) const NEXT: &str = "editor.action.accessibleDiffViewer.next";
pub(in crate::workbench) const PREVIOUS: &str = "editor.action.accessibleDiffViewer.prev";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, NEXT | PREVIOUS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    Up,
    Down,
    /// Back to the comparison.
    Close,
    /// The same, at the chosen line.
    Open,
}

fn press(key: &str, held: Modifiers) -> Option<Press> {
    let only = |allowed: bool| allowed && held.number_of_modifiers() == 1;
    let whole = held.control || held.platform;
    let moves = !held.modified() || only(whole || held.alt);
    match key {
        "up" if moves => Some(Press::Up),
        "down" if moves => Some(Press::Down),
        "escape" if moves || only(held.shift) => Some(Press::Close),
        "enter" | "space" if held == Modifiers::default() => Some(Press::Open),
        _ => None,
    }
}

impl DiffEditor {
    /// The line of the modified text where the cursor is.
    fn cursor_line(&self, cx: &App) -> usize {
        let state = &self.state;
        if let Some(right) = self.right_on(Side::New) {
            return right.cursor_line(cx);
        }
        let model = state.model();
        let change = || Some(model.changes.get(state.current.get())?.ranges().1.start);
        let cursor = state.cursors[Side::New.index()].get();
        cursor.map(|at| at.line).or_else(change).unwrap_or(0)
    }

    /// Whether the viewer is over the texts.
    pub(in crate::workbench) fn covered(&self) -> bool {
        self.state.viewer.is_open()
    }

    /// The cursor and the commands for changes go where the viewer is.
    fn follow_viewer(&self, page: &Page, line: Line, cx: &mut Context<Workbench>) {
        let state = &self.state;
        let at = page.spot(line);
        state.viewer.at.set(at);
        state.side.set(Side::New);
        self.go_to_line(Side::New, at, cx);
        let is_changed = matches!(line, Line::Removed { .. } | Line::Added { .. });
        if self.partial.is_some() && is_changed {
            // Git can stage this line.
            state.select(page.row(line, state.layout()));
        } else {
            state.current.set(page.change(line));
            state.selected.set(None);
        }
    }
}

impl Workbench {
    /// Whether a comparison is in front, alone or in a list of files.
    pub(in crate::workbench) fn compares_in_front(&self) -> bool {
        self.active_comparison()
            .is_some_and(|diff| diff.cells.is_none())
            || self.active_multi_diff().is_some()
    }

    /// Where the keyboard is while the viewer covers the comparison in front.
    pub(in crate::workbench) fn diff_viewer_focus(&self) -> Option<FocusHandle> {
        self.front_comparison()?.state.viewer.focus()
    }

    pub(in crate::workbench) fn diff_viewer_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(diff) = self.front_comparison() else {
            return;
        };
        let (version, state) = (diff.version, diff.state.clone());
        let was_open = state.viewer.is_open();
        if !was_open {
            let at = match self.active_multi_diff() {
                Some(page) => page.cursor_line(version).unwrap_or(0),
                None => diff.cursor_line(cx),
            };
            if !state.open_viewer(at, cx.focus_handle().tab_stop(true)) {
                return self.announce("There are no changes.", cx);
            }
        }
        if was_open || id == PREVIOUS {
            state.turn_page(id == NEXT);
        }
        self.viewer_moved(version, cx);
        if let Some(focus) = state.viewer.focus() {
            w.focus(&focus, cx);
        }
    }

    /// The commands for the next and the previous change turn the open viewer.
    pub(in crate::workbench::diff) fn turn_diff_viewer(
        &mut self,
        version: u64,
        next: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(diff) = self.comparison(version) else {
            return false;
        };
        let state = diff.state.clone();
        let is_open = state.viewer.is_open();
        if is_open {
            state.turn_page(next);
            self.viewer_moved(version, cx);
        }
        is_open
    }

    fn viewer_moved(&mut self, version: u64, cx: &mut Context<Self>) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let Some((page, line)) = diff.state.read() else {
            return;
        };
        diff.follow_viewer(&page, line, cx);
        let layout = diff.state.layout();
        self.list_follows(version, (page.row(line, layout), layout), Goal::Viewer);
        match line {
            Line::Removed { .. } => self.signal(Signal::LineDeleted, cx),
            Line::Added { .. } => self.signal(Signal::LineInserted, cx),
            _ => {}
        }
        cx.notify();
    }

    /// The mouse goes down in the viewer, perhaps on one of its lines.
    pub(super) fn viewer_pressed(
        &mut self,
        version: u64,
        line: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        if let Some(line) = line {
            diff.state.viewer.choose(line);
            self.viewer_moved(version, cx);
        }
        self.focus_comparison(version, w, cx);
    }

    pub(super) fn viewer_key(
        &mut self,
        version: u64,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let Some(press) = press(&key.key, key.modifiers) else {
            return;
        };
        w.prevent_default();
        cx.stop_propagation();
        if let Press::Close | Press::Open = press {
            return self.close_diff_viewer(version, press == Press::Open, w, cx);
        }
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let state = &diff.state;
        let Some((at, count)) = state.viewer_place() else {
            return;
        };
        let line = match press {
            Press::Up => at.saturating_sub(1),
            _ => (at + 1).min(count - 1),
        };
        if line != at {
            state.viewer.choose(line);
            self.viewer_moved(version, cx);
        }
    }

    /// Back to the comparison, with the cursor where the viewer was. `there`
    /// also takes the side of the chosen line.
    pub(super) fn close_diff_viewer(
        &mut self,
        version: u64,
        there: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let state = diff.state.clone();
        let read = state.read();
        state.viewer.close();
        if let Some((page, line)) = read {
            if let Line::Removed { line, .. } = line
                && there
            {
                state.side.set(Side::Old);
                diff.go_to_line(Side::Old, line, cx);
            }
            if let Line::Same { new, .. } = line {
                regions::reveal(&mut state.regions.borrow_mut().list, [new; 2]);
            }
            let layout = state.layout();
            let row = page.row(line, layout);
            let goal = match line {
                Line::Same { new, .. } | Line::Added { line: new, .. } => Goal::Line(new),
                _ => Goal::Change(page.change(line)),
            };
            if !self.list_follows(version, (row, layout), goal) {
                let shown = state.viewport.get().filter(|view| view.layout == layout);
                if !shown.is_some_and(|view| (view.first..view.end).contains(&row)) {
                    state.scroll_to(row, ScrollStrategy::Center);
                }
            }
        }
        self.focus_comparison(version, w, cx);
        cx.notify();
    }

    /// Without changes the comparison itself comes back.
    pub(in crate::workbench) fn sync_diff_viewer(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.front_comparison().map(|diff| diff.state.clone()) else {
            return;
        };
        if let Some(focus) = state.viewer.focus()
            && state.page().is_none()
        {
            state.viewer.close();
            if focus.is_focused(w) {
                self.focus_editor(w, cx);
            }
        }
    }
}

impl State {
    pub(in crate::workbench::diff) fn close_viewer(&self) {
        self.viewer.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_work_with_the_same_modifiers_as_in_vs_code() {
        let none = Modifiers::default();
        let [control, alt, shift] = [Modifiers::control(), Modifiers::alt(), Modifiers::shift()];
        for held in [none, control, alt] {
            assert_eq!(press("up", held), Some(Press::Up));
            assert_eq!(press("down", held), Some(Press::Down));
            assert_eq!(press("escape", held), Some(Press::Close));
        }
        assert_eq!(press("down", shift), None);
        assert_eq!(press("escape", shift), Some(Press::Close));
        assert_eq!(press("enter", none), Some(Press::Open));
        assert_eq!(press("space", none), Some(Press::Open));
        assert_eq!(press("enter", control), None);
        let both = Modifiers {
            control: true,
            alt: true,
            ..none
        };
        assert_eq!(press("down", both), None);
        assert_eq!(press("a", none), None);
    }
}
