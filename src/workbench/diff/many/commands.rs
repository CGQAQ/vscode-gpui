//! The commands and keys of the tab, and what the mouse does in it.
use super::super::right::Seat;
use super::*;
use crate::workbench::signals::Signal;
use gpui::{KeyDownEvent, MouseButton, MouseDownEvent};

pub(in crate::workbench) const OPEN: &str = "multiDiffEditor.goToFile";
pub(in crate::workbench) const NEXT: &str = "multiDiffEditor.goToNextChange";
pub(in crate::workbench) const PREVIOUS: &str = "multiDiffEditor.goToPreviousChange";
pub(in crate::workbench) const COLLAPSE_ALL: &str = "multiDiffEditor.collapseAll";
pub(in crate::workbench) const EXPAND_ALL: &str = "multiDiffEditor.expandAll";

const ALL: [&str; 5] = [OPEN, NEXT, PREVIOUS, COLLAPSE_ALL, EXPAND_ALL];

pub(in crate::workbench) fn handles(id: &str) -> bool {
    ALL.contains(&id) || contents::ALL.contains(&id)
}

/// The key context in which the shortcuts of these commands work.
pub(crate) fn key_context(id: &str) -> Option<&'static str> {
    handles(id).then_some("MultiDiff")
}

/// Where the next change is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Row(usize),
    File(usize, Goal),
}

impl File {
    /// The line of the modified text where the cursor would be.
    fn line(&self) -> Option<usize> {
        let diff = self.text()?;
        let model = diff.state.model();
        let (row, layout) = self.row.get()?;
        let range = model.modified_range(row..model.rows(layout), layout);
        Some(range.map_or(model.new.len().saturating_sub(1), |range| range.start.line))
    }

    /// Show all changes again if only a moved block was compared.
    fn leave_move(&self) {
        if let Some(diff) = self.text()
            && diff.state.leave_move()
        {
            let row = diff.state.cursor_row();
            self.row.set(row.map(|row| (row, Layout::Split)));
        }
    }

    /// The change after or before the line of the cursor.
    fn step(&self, next: bool) -> Option<usize> {
        let diff = self.text().filter(|_| !self.collapsed.get())?;
        let model = diff.state.model();
        let layout = diff.state.layout();
        let Some((row, from)) = self.row.get() else {
            // Nobody was here before.
            let first = if next {
                Some(0)
            } else {
                model.changes.len().checked_sub(1)
            };
            return first.filter(|&ix| ix < model.changes.len());
        };
        let row = model.translate(row.min(model.rows(from)), from, layout);
        let mut changes = model.changes.iter();
        if next {
            changes.position(|change| change.start(layout) > row)
        } else {
            changes.rposition(|change| change.start(layout) < row)
        }
    }
}

impl List {
    /// The next change in this file or in the next one. After the last file
    /// comes the first.
    fn step(&self, next: bool) -> Option<Step> {
        let count = self.files.len();
        let active = self.active.get().and_then(|id| self.position(id));
        let Some(active) = active else {
            return (count > 0).then_some(Step::File(0, Goal::First));
        };
        if let Some(change) = self.files[active].step(next) {
            return Some(Step::Row(change));
        }
        let ix = (active + if next { 1 } else { count - 1 }) % count;
        let goal = if next { Goal::First } else { Goal::Last };
        Some(Step::File(ix, goal))
    }

    /// Choose a file, and go to a place in it when it is read.
    fn choose(&self, ix: usize, goal: Goal) {
        let file = &self.files[ix];
        file.row.set(None);
        if let Some(diff) = file.text() {
            diff.state.close_viewer();
        }
        if goal != Goal::Header {
            file.collapsed.set(false);
        }
        self.active.set(Some(file.id));
        self.goal.set(Some((file.id, goal)));
    }

    fn fold_all(&self, collapsed: bool) {
        for file in &self.files {
            file.collapsed.set(collapsed);
        }
        // The file in front keeps its place.
        let mut top = self.track.place();
        if collapsed {
            top.down = 0.;
        }
        self.track.set_place(top);
    }

    fn fold(&self, ix: usize) {
        let file = &self.files[ix];
        let collapsed = !file.collapsed.get();
        file.collapsed.set(collapsed);
        if matches!(file.body, Body::Failed(_)) {
            file.ask();
        }
        let mut top = self.track.place();
        if collapsed && top.file == ix && top.down > 0. {
            // Its header is at the upper edge and stays there.
            top.down = 0.;
            self.track.set_place(top);
        }
    }
}

impl Page {
    /// The line of the modified text where the cursor of a file is.
    pub(in crate::workbench::diff) fn cursor_line(&self, version: u64) -> Option<usize> {
        self.list.file_of(version)?.line()
    }
}

impl Workbench {
    /// The cursor of a file goes to a row, if the comparison is in a list, and
    /// the list goes along.
    pub(in crate::workbench::diff) fn list_follows(
        &self,
        version: u64,
        row: (usize, Layout),
        goal: Goal,
    ) -> bool {
        let found = self.tabs.iter().find_map(|tab| match tab {
            Tab::Changes(page) => Some((&page.list, page.list.file_of(version)?)),
            _ => None,
        });
        if let Some((list, file)) = found {
            file.row.set(Some(row));
            list.active.set(Some(file.id));
            list.goal.set(Some((file.id, goal)));
        }
        found.is_some()
    }

    pub(in crate::workbench) fn multi_diff_available(&self, id: &str) -> bool {
        if !handles(id) {
            return true;
        }
        match self.active_multi_diff() {
            Some(page) => match id {
                // It is in the header of each file.
                OPEN => false,
                COLLAPSE_ALL => !page.list.all_collapsed(),
                EXPAND_ALL => page.list.all_collapsed(),
                _ => !contents::in_menu(id),
            },
            None => false,
        }
    }

    /// The `when` names that tell about this tab.
    pub(in crate::workbench) fn multi_diff_context(
        &self,
        w: &Window,
        cx: &gpui::App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let page = self.active_multi_diff();
        let listed = page.is_some();
        let side_by_side = page.and_then(|page| page.list.chosen());
        let side_by_side = side_by_side.is_none_or(|diff| diff.state.layout() == Layout::Split);
        [
            (
                "inMultiDiffEditor",
                page.is_some_and(|page| page.focus.is_focused(w)),
            ),
            (
                "multiDiffEditorAllCollapsed",
                page.is_some_and(|page| page.list.all_collapsed()),
            ),
            ("multiDiffEditorRenderSideBySide", side_by_side),
            ("multiDiffEditorFileListAvailable", listed),
            (
                "multiDiffEditorFileListEnabled",
                listed && !self.file_choices(cx).hidden,
            ),
            (
                "multiDiffEditorFileListFocus",
                self.focused_contents(w).is_some(),
            ),
        ]
        .into_iter()
    }

    pub(in crate::workbench) fn multi_diff_command(
        &mut self,
        id: &str,
        page: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = match page {
            Some(id) => self.multi_diff(id),
            None => self.active_multi_diff(),
        };
        let Some(page) = page else { return };
        if matches!(id, NEXT | PREVIOUS)
            && let Some(diff) = page.list.active().and_then(File::text)
            && diff.state.viewer.is_open()
        {
            self.turn_diff_viewer(diff.version, id == NEXT, cx);
            return;
        }
        let (page_id, list) = (page.id, &page.list);
        if contents::ALL.contains(&id) {
            return self.contents_command(id, page_id, w, cx);
        }
        if let Some(file) = list.active().filter(|_| matches!(id, NEXT | PREVIOUS)) {
            file.leave_move();
        }
        match id {
            NEXT | PREVIOUS => match list.step(id == NEXT) {
                Some(Step::Row(change)) => {
                    let Some(file) = list.active() else { return };
                    let Some(diff) = file.text() else { return };
                    let state = diff.state.clone();
                    let model = state.model();
                    let layout = state.layout();
                    let change_at = &model.changes[change];
                    file.row.set(Some((change_at.start(layout), layout)));
                    state.current.set(change);
                    state.horizontal.set(px(0.));
                    list.goal.set(Some((file.id, Goal::Change(change))));
                    let (old, new) = change_at.ranges();
                    self.signal(Signal::of_change(&old, &new), cx);
                }
                Some(Step::File(ix, goal)) => list.choose(ix, goal),
                None => {}
            },
            COLLAPSE_ALL | EXPAND_ALL => list.fold_all(id == COLLAPSE_ALL),
            OPEN => {
                if let Some(file) = list.active().map(|file| file.id) {
                    self.open_listed_file(page_id, file, w, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// Open the file of an entry at the line where its cursor would be.
    pub(super) fn open_listed_file(
        &mut self,
        page: u64,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.multi_diff(page) else {
            return;
        };
        let Some(file) = page.list.position(id).map(|ix| &page.list.files[ix]) else {
            return;
        };
        let position = file.line().map(|line| Pos { line, character: 0 });
        if let Some(path) = file.entry.opens() {
            self.open_file(&path, position, w, cx);
            return;
        }
        // A version of a commit has no file.
        let (Some(git), Some(uri)) = (&page.git, &file.entry.modified) else {
            return;
        };
        let (root, uri, entry) = (git.root.clone(), uri.clone(), file.entry.clone());
        let path = super::super::commands::place(&uri);
        if path.is_some_and(|path| self.compares_images(&path)) {
            self.open_listed_pictures(root, &entry, w, cx);
        } else {
            self.open_version((root, &uri, None), position, w, cx);
        }
    }

    pub(super) fn open_change_diff(
        &mut self,
        page: u64,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.multi_diff(page);
        let entry = page.and_then(|page| {
            let ix = page.list.position(id)?;
            Some((page.list.files[ix].entry.clone(), page.git.clone()))
        });
        if let Some((entry, git)) = entry {
            self.open_change_pair(&entry, git, w, cx);
        }
    }

    pub(super) fn fold_change(&mut self, page: u64, id: u64, cx: &mut Context<Self>) {
        if let Some(page) = self.multi_diff(page)
            && let Some(ix) = page.list.position(id)
        {
            page.list.fold(ix);
            cx.notify();
        }
    }

    /// The mouse goes down on a file.
    pub(in crate::workbench::diff) fn press_change(
        &mut self,
        page: u64,
        id: u64,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = event.position;
        let look = self.multi_diff_look();
        let Some(page) = self.multi_diff(page) else {
            return;
        };
        let list = &page.list;
        let Some(ix) = list.position(id) else { return };
        list.active.set(Some(id));
        list.in_text.set(false);
        cx.notify();
        let page_id = page.id;
        let own = self.seat_index(Seat::List(page_id));
        if let Some(own) = own.filter(|&own| self.groups.inner(own) == Some(self.active)) {
            // The keyboard leaves the editor.
            self.activate(own, w, cx);
        }
        let Some(page) = self.multi_diff(page_id) else {
            return;
        };
        let list = &page.list;
        let viewer = list.files[ix].text();
        if let Some(focus) = viewer.and_then(|diff| diff.state.viewer.focus()) {
            w.focus(&focus, cx);
            return;
        }
        w.focus(&page.focus, cx);
        if w.default_prevented() {
            return;
        }
        let file = &list.files[ix];
        let Some(diff) = file.text().filter(|_| !file.collapsed.get()) else {
            return;
        };
        let state = &diff.state;
        let view = list.track.view.get();
        let shown = list.track.shown();
        let Some((_, y)) = shown.iter().find(|(other, _)| *other == ix) else {
            return;
        };
        let y = f32::from(at.y - view.origin.y) - *y as f32 - look.head;
        let (rows, tall) = (state.rows.borrow(), state.tall());
        let before = file.height.get().unwrap_or(0.) - rows.len() as f32 * tall;
        // The header covers the lines below it.
        if y < before || at.y - view.origin.y < px(look.head) && list.track.place().file == ix {
            return;
        }
        let model = state.model();
        let layout = state.layout();
        let index = (((y - before) / tall) as usize).min(rows.len().saturating_sub(1));
        let row = rows.source(index..index + 1).start;
        let row = row.min(model.rows(layout).saturating_sub(1));
        file.row.set(Some((row, layout)));
        let current = model.changes.partition_point(|h| h.start(layout) <= row);
        state.current.set(current.saturating_sub(1));
        state.side.set(state.half(at).unwrap_or(Side::New));
        let is_end = matches!(rows.item(index), rows::Item::Tail(_));
        if !is_end && !matches!(rows.item(index), rows::Item::Line { .. }) {
            return;
        }
        drop(rows);
        list.in_text.set(true);
        let (version, state) = (diff.version, state.clone());
        let is_new = state.side.get() == Side::New;
        if let Some(right) = diff.right.clone().filter(|_| is_new) {
            // Beside the text of the editor.
            if let Some(own) = own {
                self.activate(own, w, cx);
            }
            if event.button == MouseButton::Left {
                right.number_pressed(&state, event, cx);
            }
            return;
        }
        self.make_compared_texts(version, w, cx);
        if is_end
            && is_new
            && let Some(diff) = self.comparison(version)
        {
            return diff.go_to_line(Side::New, usize::MAX, cx);
        }
        self.press_text(version, event, w, cx);
    }

    /// Keys that scroll the list, or open and close the chosen file.
    pub(super) fn multi_diff_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.groups.is_inner(self.active) && self.diff_viewer_focus().is_none() {
            // The editor has its own keys.
            return;
        }
        self.comparison_key(event, w, cx);
        if w.default_prevented() || self.reads_comparison(w) {
            return;
        }
        let key = &event.keystroke;
        let held = key.modifiers;
        let Some(page) = self.active_multi_diff() else {
            return;
        };
        let list = &page.list;
        let track = &list.track;
        let room = f64::from(f32::from(track.view.get().size.height));
        let line = f64::from(list.tall());
        let whole = held.secondary(cx) && held.number_of_modifiers() == 1;
        match key.key.as_str() {
            _ if held.modified() && !whole => return,
            "home" if whole => track.go(0.),
            "end" if whole => track.go(f64::INFINITY),
            _ if whole => return,
            "up" => track.scroll(-line),
            "down" => track.scroll(line),
            "pageup" => track.scroll(2. * line - room),
            "pagedown" => track.scroll(room - 2. * line),
            "home" => track.go(0.),
            "end" => track.go(f64::INFINITY),
            "enter" | "space" => {
                let first = track.shown().first().map(|(ix, _)| *ix);
                let active = list.active.get().and_then(|id| list.position(id));
                let Some(ix) = active.or(first) else { return };
                list.active.set(Some(list.files[ix].id));
                list.fold(ix);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Save every file of the list that has unsaved edits.
    pub(in crate::workbench) fn save_multi_diff(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.active_multi_diff() {
            self.save_tabs(self.unsaved_listed(page), false, w, cx);
        }
    }

    /// The tabs with the unsaved files of a list.
    pub(in crate::workbench) fn unsaved_listed(&self, page: &Page) -> Vec<usize> {
        let files = page.list.files.iter();
        let mut tabs = files
            .filter_map(|file| self.index(&file.entry.opens()?))
            .filter(|&ix| self.tabs[ix].dirty())
            .collect::<Vec<_>>();
        tabs.sort_unstable();
        tabs.dedup();
        tabs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(files: &[(&str, &str)]) -> List {
        let mut list = List::new(vec![Entry::default(); files.len()], Mode::List);
        for (file, (old, new)) in list.files.iter_mut().zip(files) {
            let prepared = Prepared::new((*old).into(), (*new).into());
            let diff = DiffEditor::new("".into(), "a:/a".into(), "b:/a".into(), prepared);
            file.body = Body::Text(Box::new(diff));
        }
        list
    }

    /// What the view does with a goal in a file that was read.
    fn arrive(list: &List, step: Option<Step>) -> (usize, usize) {
        let (ix, change) = match step.unwrap() {
            Step::Row(change) => (list.position(list.active.get().unwrap()).unwrap(), change),
            Step::File(ix, goal) => {
                list.choose(ix, goal);
                let count = list.files[ix].text().unwrap().state.model().changes.len();
                (ix, if goal == Goal::Last { count - 1 } else { 0 })
            }
        };
        let state = &list.files[ix].text().unwrap().state;
        let layout = state.layout();
        let row = state.model().changes[change].start(layout);
        list.files[ix].row.set(Some((row, layout)));
        (ix, change)
    }

    #[test]
    fn steps_go_through_all_files_and_begin_again() {
        let two = ("a\nb\nc\nd\n", "x\nb\nc\ny\n");
        let one = ("a\n", "b\n");
        let list = list(&[two, one, two]);
        let mut places = Vec::new();
        for _ in 0..6 {
            places.push(arrive(&list, list.step(true)));
        }
        assert_eq!(places, [(0, 0), (0, 1), (1, 0), (2, 0), (2, 1), (0, 0)]);
        places.clear();
        for _ in 0..4 {
            places.push(arrive(&list, list.step(false)));
        }
        assert_eq!(places, [(2, 1), (2, 0), (1, 0), (0, 1)]);
        // A line between two changes is a place too.
        list.files[0].row.set(Some((1, Layout::Split)));
        assert_eq!(list.step(true), Some(Step::Row(1)));
        assert_eq!(list.step(false), Some(Step::Row(0)));
        // A closed file opens again.
        list.fold(1);
        list.files[0].row.set(Some((3, Layout::Split)));
        assert_eq!(list.step(true), Some(Step::File(1, Goal::First)));
        list.choose(1, Goal::First);
        assert!(!list.files[1].collapsed.get());
        assert_eq!(List::new(vec![], Mode::List).step(true), None);
    }

    #[test]
    fn a_long_file_closes_at_its_header() {
        let list = list(&[("a", "b"), ("a", "b"), ("a", "b")]);
        list.track.set_heights(vec![500.; 3]);
        list.track.set_place(Top {
            file: 1,
            down: 300.,
        });
        list.fold(2);
        assert_eq!(
            list.track.place(),
            Top {
                file: 1,
                down: 300.
            }
        );
        list.fold(1);
        assert_eq!(list.track.place(), Top { file: 1, down: 0. });
        assert!(!list.all_collapsed());
        list.fold_all(true);
        assert!(list.all_collapsed());
        list.fold_all(false);
        assert!(list.files.iter().all(|file| !file.collapsed.get()));
    }

    #[test]
    fn every_command_has_a_title_and_works_only_in_this_tab() {
        for id in ALL.into_iter().chain(contents::ALL) {
            let mut own = crate::workbench::COMMANDS.iter().filter(|c| c.0 == id);
            assert!(own.next().is_some_and(|c| !c.1.is_empty()), "{id}");
            assert!(own.next().is_none(), "{id}");
            assert_eq!(key_context(id), Some("MultiDiff"));
        }
        assert!(!handles("wrap") && key_context("wrap").is_none());
    }
}
