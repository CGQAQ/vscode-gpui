//! Commands for the list that has the keyboard, and what clicks do in lists.
use super::*;
use comment_threads::list::{Pick, Row as Entry};
use debug::values::Pane;
use explorer::sections::Section;
use gpui::{App, ClickEvent, KeyDownEvent, Keystroke, Modifiers, OperatingSystem, px};
use std::ops::Range;
use view_locations::Inner;

const OPEN: &str = "workbench.list.openMode";
const EXPAND: &str = "workbench.tree.expandMode";
const ADD: &str = "workbench.list.multiSelectModifier";

const TOGGLE: &str = "list.toggleSelection";
const PRESERVE: &str = "list.selectAndPreserveFocus";
const PARENT: &str = "list.focusParent";
const CLEAR: &str = "list.clear";
const FOLD_ALL: &str = "list.collapseAll";
const FOLD_BELOW: &str = "list.collapseAllToFocus";
const SCROLL_UP: &str = "list.scrollUp";
const SCROLL_DOWN: &str = "list.scrollDown";

/// The height of a row.
pub(super) const ROW: f32 = 22.;

/// Each list knows what these keys do, so the commands press them.
const PRESSES: [(&str, &str); 13] = [
    ("list.focusDown", "down"),
    ("list.focusUp", "up"),
    ("list.focusPageDown", "pagedown"),
    ("list.focusPageUp", "pageup"),
    ("list.focusFirst", "home"),
    ("list.focusLast", "end"),
    ("list.expandSelectionDown", "shift-down"),
    ("list.expandSelectionUp", "shift-up"),
    ("list.collapse", "left"),
    ("list.expand", "right"),
    ("list.select", "enter"),
    ("list.toggleExpand", "space"),
    ("list.selectAll", "secondary-a"),
];

/// The commands that take a number of rows.
pub(super) fn counts(id: &str) -> bool {
    matches!(
        id,
        "list.focusDown"
            | "list.focusUp"
            | "list.focusAnyDown"
            | "list.focusAnyUp"
            | "list.expandSelectionDown"
            | "list.expandSelectionUp"
    )
}

/// Keys that mean the same in every list.
const SHORTCUTS: [(&str, &str); 8] = [
    ("list.focusAnyDown", "alt-down"),
    ("list.focusAnyUp", "alt-up"),
    ("list.focusAnyFirst", "alt-home"),
    ("list.focusAnyLast", "alt-end"),
    (FOLD_ALL, "secondary-left"),
    (TOGGLE, "secondary-shift-enter"),
    (SCROLL_UP, "secondary-up"),
    (SCROLL_DOWN, "secondary-down"),
];

/// More keys on macOS. The last two are for lists that can't scroll.
const MAC: [(&str, &str); 7] = [
    ("list.focusDown", "ctrl-n"),
    ("list.focusUp", "ctrl-p"),
    ("list.focusAnyDown", "ctrl-alt-n"),
    ("list.focusAnyUp", "ctrl-alt-p"),
    (FOLD_ALL, "cmd-shift-up"),
    (SELECT, "cmd-down"),
    (COLLAPSE, "cmd-up"),
];
const SELECT: &str = "list.select";
const COLLAPSE: &str = "list.collapse";

pub(super) fn keys(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    let more = MAC.into_iter().filter(move |_| os == OperatingSystem::Mac);
    PRESSES.into_iter().chain(SHORTCUTS).chain(more)
}

/// Commands for keys, which the command palette leaves out.
pub(super) fn handles(id: &str) -> bool {
    matches!(id, PRESERVE | PARENT | CLEAR | FOLD_BELOW)
        || matches!(
            id,
            list_extras::LEFT
                | list_extras::RIGHT
                | list_extras::HOVER
                | list_extras::HOVER_ANY
                | problems::columns::RESIZE
        )
        || tree_pins::handles(id)
        || (PRESSES.iter().chain(&SHORTCUTS)).any(|(name, _)| *name == id)
}

fn shortcut(key: &Keystroke, os: OperatingSystem) -> Option<&'static str> {
    let is = |keys: &str| {
        Keystroke::parse_with_os(keys, os)
            .is_ok_and(|wanted| wanted.key == key.key && wanted.modifiers == key.modifiers)
    };
    let more = MAC.iter().filter(|_| os == OperatingSystem::Mac);
    (SHORTCUTS.iter().chain(more))
        .find(|(_, keys)| is(keys))
        .map(|(id, _)| *id)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum List {
    Files,
    Editors,
    Outline,
    Timeline,
    Search,
    Calls,
    Problems,
    Comments,
    /// The changes of a refactoring.
    Refactor,
    /// The list below a part of the breadcrumbs.
    Crumbs,
    /// The tree of an extension.
    Tree(usize),
    /// A list in the Extensions view.
    Extensions(gallery::shelves::Shelf),
    Tests,
    /// The changes in Source Control.
    Changes,
    /// The files beside their changes, in the tab with this number.
    Listed(u64),
    /// The commits in Source Control.
    Graph,
    Coverage,
    /// The places beside the preview of references.
    References,
    /// Variables or Watch.
    Values(Pane),
    /// The call stack.
    Stack,
    /// The breakpoints.
    Points,
    /// The loaded scripts.
    Scripts,
}

impl List {
    /// Whether its rows can show their text for the keyboard.
    pub fn has_tips(self) -> bool {
        !self.in_debugger() && !matches!(self, List::Graph | List::Coverage | List::References)
    }

    fn in_debugger(self) -> bool {
        matches!(
            self,
            List::Values(_) | List::Stack | List::Points | List::Scripts
        )
    }
}

/// A row, whatever it shows.
#[derive(Clone, Copy, Debug)]
pub(super) struct Line {
    pub depth: usize,
    /// `None` without anything inside.
    open: Option<bool>,
}

impl Line {
    pub fn is_closed(&self) -> bool {
        self.open == Some(false)
    }
}

fn problem_depth(row: &problems::Row) -> usize {
    match row {
        problems::Row::File { .. } => 0,
        problems::Row::Marker { parent, .. } => usize::from(parent.is_some()),
        problems::Row::Line { .. } | problems::Row::Related { .. } => 2,
    }
}

fn comment_depth(row: &Entry) -> usize {
    match row {
        Entry::File { .. } => 0,
        Entry::Thread(_) => 1,
        Entry::Replies(_) => 2,
    }
}

fn parent(lines: &[Line], at: usize) -> Option<usize> {
    lines[..at]
        .iter()
        .rposition(|line| line.depth < lines[at].depth)
}

/// The rows inside this one, and the row itself.
fn branch(lines: &[Line], at: usize) -> Range<usize> {
    let inside = |line: &&Line| line.depth > lines[at].depth;
    at..at + 1 + lines[at + 1..].iter().take_while(inside).count()
}

/// Where a row or the top row above it is once everything is closed.
fn top(lines: &[Line], at: usize) -> usize {
    let tops = lines[..=at].iter().filter(|line| line.depth == 0);
    tops.count().saturating_sub(1)
}

pub(super) fn scroll_by(scroll: &UniformListScrollHandle, x: f32, y: f32) -> bool {
    let handle = &scroll.0.borrow().base_handle;
    let (old, most) = (handle.offset(), handle.max_offset());
    let next = gpui::point(
        (old.x + px(x)).clamp(-most.x, px(0.)),
        (old.y + px(y)).clamp(-most.y, px(0.)),
    );
    if next == old {
        return false;
    }
    handle.set_offset(next);
    true
}

/// Whether a list shows its first row, and whether it shows its last one.
pub(super) fn ends(scroll: &UniformListScrollHandle) -> (bool, bool) {
    let handle = &scroll.0.borrow().base_handle;
    let y = handle.offset().y;
    (y >= px(0.), y <= -handle.max_offset().y)
}

impl Workbench {
    /// Whether a click opens the row, or waits for the second one.
    pub(super) fn click_opens(&self, event: &ClickEvent) -> bool {
        event.click_count() == 2 || !self.waits_to_open()
    }

    pub(super) fn waits_to_open(&self) -> bool {
        self.settings.get(OPEN, "") == "doubleClick"
    }

    /// Whether a click on a name opens and closes the row.
    pub(super) fn click_expands(&self, event: &ClickEvent) -> bool {
        event.click_count() == 2 || !self.waits_to_expand()
    }

    /// Then only the arrow in front of a name reacts to one click.
    pub(super) fn waits_to_expand(&self) -> bool {
        self.settings.get(EXPAND, "") == "doubleClick"
    }

    /// Whether a click adds the row to the selection.
    pub(super) fn click_adds(&self, mods: Modifiers, cx: &App) -> bool {
        match self.settings.get(ADD, "") == "alt" {
            true => mods.alt,
            false => mods.secondary(cx),
        }
    }

    /// The other key opens a file to the side.
    pub(super) fn click_goes_beside(&self, mods: Modifiers, cx: &App) -> bool {
        match self.settings.get(ADD, "") == "alt" {
            true => mods.secondary(cx),
            false => mods.alt,
        }
    }

    pub(super) fn focused_list(&self, w: &Window) -> Option<List> {
        let calls = self.hierarchy.as_ref();
        if self.explorer.focus.is_focused(w) && self.side_visible(Sidebar::Explorer) {
            Some(List::Files)
        } else if self.open_editors.focus.is_focused(w) && self.section_open(Section::OpenEditors) {
            Some(List::Editors)
        } else if self.outline.focus.is_focused(w) && self.section_open(Section::Outline) {
            Some(List::Outline)
        } else if self.timeline.focus.is_focused(w) && self.section_open(Section::Timeline) {
            Some(List::Timeline)
        } else if self.found.focus.is_focused(w) && self.side_visible(Sidebar::Search) {
            Some(List::Search)
        } else if calls.is_some_and(|view| view.focus.is_focused(w))
            && self.side_visible(Sidebar::Hierarchy)
        {
            Some(List::Calls)
        } else if self.problem_view.focus.is_focused(w) && self.tab_open(Bottom::Problems) {
            Some(List::Problems)
        } else if self.comments.focus.is_focused(w) && self.tab_open(Bottom::Comments) {
            Some(List::Comments)
        } else if self.refactoring() && self.refactor_focused(w) {
            Some(List::Refactor)
        } else if self.crumbs.list.is_some() && self.crumbs.focus.is_focused(w) {
            Some(List::Crumbs)
        } else if let Some(shelf) = self.focused_shelf(w) {
            Some(List::Extensions(shelf))
        } else if self.test_tree.focus.is_focused(w) && self.side_visible(Sidebar::Testing) {
            Some(List::Tests)
        } else if self.changes.focus.is_focused(w) && self.side_visible(Sidebar::Git) {
            Some(List::Changes)
        } else if let Some(page) = self.focused_contents(w) {
            Some(List::Listed(page.id))
        } else if self.graph.focus.is_focused(w) && self.inner_open(Inner::Graph) {
            Some(List::Graph)
        } else if (self.coverage.focus.as_ref()).is_some_and(|focus| focus.is_focused(w)) {
            Some(List::Coverage)
        } else if (self.peek.as_ref()).is_some_and(|peek| peek.focus.is_focused(w)) {
            Some(List::References)
        } else {
            let tree = self.focused_tree(w).map(List::Tree);
            tree.or_else(|| self.debug.focused_list(w))
        }
    }

    /// Whether the list with the keyboard is at its first or last row, and
    /// whether its arrows leave the selection where it is.
    pub(super) fn list_state(&self, w: &Window) -> (&'static str, bool) {
        let list = self.focused_list(w);
        let scroll = list.and_then(|list| self.scroll_of(list)).cloned();
        let place = match scroll.or_else(|| self.page_list(w)).as_ref().map(ends) {
            Some((true, true)) => "both",
            Some((true, false)) => "top",
            Some((false, true)) => "bottom",
            _ => "none",
        };
        let walks = matches!(
            list,
            Some(List::Search | List::Problems | List::Comments | List::Refactor)
        );
        let cells = match self.tabs.get(self.active) {
            Some(Tab::Notebook(book)) => book.has_list_keys(w),
            _ => false,
        };
        (place, walks || cells || self.terminals.has_list_keys(w))
    }

    pub(super) fn list_focused(&self, w: &Window) -> bool {
        self.focused_list(w).is_some()
    }

    pub(super) fn focus_of(&self, list: List) -> Option<FocusHandle> {
        Some(match list {
            List::Files => self.explorer.focus.clone(),
            List::Editors => self.open_editors.focus.clone(),
            List::Outline => self.outline.focus.clone(),
            List::Timeline => self.timeline.focus.clone(),
            List::Search => self.found.focus.clone(),
            List::Calls => self.hierarchy.as_ref()?.focus.clone(),
            List::Problems => self.problem_view.focus.clone(),
            List::Comments => self.comments.focus.clone(),
            List::Refactor => self.refactor.focus.clone(),
            List::Crumbs => self.crumbs.focus.clone(),
            List::Tree(ix) => {
                let id = &self.trees.get(ix)?.0.id;
                self.view_locations.panes.focus(id)?.body.clone()
            }
            List::Changes => self.changes.focus.clone(),
            List::Listed(page) => self.multi_diff(page)?.contents.focus.clone(),
            List::Extensions(shelf) => self.gallery.shelves.focus(shelf).body.clone(),
            List::Tests => self.test_tree.focus.clone(),
            List::Graph => self.graph.focus.clone(),
            List::Coverage => self.coverage.focus.clone()?,
            List::References => self.peek.as_ref()?.focus.clone(),
            List::Values(_) | List::Stack | List::Points | List::Scripts => {
                self.debug.focus_in(list)?
            }
        })
    }

    /// How deep a row of a tree is. Other lists are flat.
    pub(super) fn depth(&self, list: List, row: usize) -> usize {
        let depth = match list {
            List::Files => self.workspace.rows().get(row).map(|row| row.depth),
            List::Outline => self.outline.rows.get(row).map(|row| row.depth),
            List::Search => self.found.results.rows().get(row).map(|row| row.depth),
            List::Problems => self.problem_view.tree.rows.get(row).map(problem_depth),
            List::Comments => self.comments.list.rows.get(row).map(comment_depth),
            List::Refactor => (self.refactor.live.as_ref())
                .and_then(|live| live.rows.get(row).map(|row| live.depth(*row))),
            List::Crumbs => self.crumbs.list.as_ref().and_then(|list| list.depth(row)),
            List::Tree(ix) => (self.trees.get(ix))
                .and_then(|(tree, _)| tree.rows.get(row).map(|row| row.depth as usize)),
            List::Changes => self.changes.rows.get(row).map(|row| row.depth),
            List::Listed(page) => (self.multi_diff(page))
                .and_then(|page| self.contents_rows(page).get(row).map(|row| row.depth)),
            List::Tests => self.testing.items.get(row).map(|item| item.depth),
            List::Graph => self.graph.rows.get(row).map(|row| row.depth),
            List::Coverage => self.coverage.tree.rows.get(row).map(|row| row.depth),
            List::References | List::Values(_) | List::Stack | List::Points | List::Scripts => {
                self.lines(list).0.get(row).map(|line| line.depth)
            }
            List::Editors | List::Timeline | List::Calls | List::Extensions(_) => None,
        };
        depth.unwrap_or(0)
    }

    pub(super) fn lines(&self, list: List) -> (Vec<Line>, Option<usize>) {
        let line = |depth, open| Line { depth, open };
        let flat = |count| vec![line(0, None); count];
        match list {
            List::Files if !self.expanded => (vec![], None),
            List::Files => {
                let files = &self.workspace;
                let rows = files.rows().iter();
                let at = self.explorer.selection.cursor.as_ref();
                (
                    rows.map(|row| line(row.depth, row.branch().then_some(row.expanded)))
                        .collect(),
                    at.and_then(|path| files.position(path)),
                )
            }
            List::Editors => {
                let rows = self.open_editor_rows();
                let depth = usize::from(self.groups.len() > 1);
                let lines = rows.iter().map(|row| match row {
                    open_editors::Row::Group(_) => line(0, None),
                    open_editors::Row::Editor { .. } => line(depth, None),
                });
                (lines.collect(), self.selected_open_row(&rows))
            }
            List::Outline => {
                let rows = self.outline.rows.iter();
                let lines = rows.map(|row| line(row.depth, row.open));
                (lines.collect(), self.outline.selected())
            }
            List::Timeline => {
                let state = &self.timeline;
                (flat(state.rows.len()), state.selection.focus)
            }
            List::Search => {
                let results = &self.found.results;
                let lines = results.rows().iter().map(|row| {
                    let hit = row.item == search::results::Item::Hit;
                    line(row.depth, (!hit).then_some(row.open))
                });
                (lines.collect(), results.at(&self.search.matches))
            }
            List::Calls => {
                let view = self.hierarchy.as_ref();
                let count = view.map_or(0, |view| view.page.items.len());
                let at = view.map(|view| view.selected);
                (flat(count), at.filter(|at| *at < count))
            }
            List::Problems => {
                let tree = &self.problem_view.tree;
                let lines = tree.rows.iter().map(|row| {
                    let open = match row {
                        problems::Row::File { expanded, .. } => Some(*expanded),
                        problems::Row::Marker { open, .. } => *open,
                        problems::Row::Line { .. } | problems::Row::Related { .. } => None,
                    };
                    line(problem_depth(row), open)
                });
                (lines.collect(), tree.selected)
            }
            List::Comments => {
                let list = &self.comments.list;
                let lines = list.rows.iter().map(|row| {
                    let open = match row {
                        Entry::File { open, .. } => Some(*open),
                        Entry::Thread(_) | Entry::Replies(_) => None,
                    };
                    line(comment_depth(row), open)
                });
                (lines.collect(), list.position())
            }
            List::Extensions(shelf) => {
                let rows = self.shelf_ids(shelf);
                (flat(rows.len()), self.selected_shelf_row(shelf))
            }
            List::Tests => {
                let items = self.testing.items.iter();
                let lines =
                    items.map(|item| line(item.depth, item.expandable.then_some(item.expanded)));
                (lines.collect(), self.selected_test())
            }
            List::Refactor => self.refactor.live.as_ref().map_or((vec![], None), |live| {
                let lines = live.rows.iter();
                let lines = lines.map(|row| line(live.depth(*row), live.is_open(*row)));
                (lines.collect(), live.at())
            }),
            List::Crumbs => self.crumbs.list.as_ref().map_or((vec![], None), |list| {
                let lines = list.lines().into_iter();
                (
                    lines.map(|(depth, open)| line(depth, open)).collect(),
                    list.selected,
                )
            }),
            List::Tree(ix) => {
                let tree = &self.trees[ix].0;
                let lines = tree.rows.iter().map(|row| {
                    let depth = row.depth as usize;
                    line(depth, row.branch.then_some(row.expanded))
                });
                (lines.collect(), tree.at())
            }
            List::Changes => {
                let lines = self.changes.rows.iter();
                let lines = lines.map(|row| line(row.depth, row.open));
                (lines.collect(), self.changes.position())
            }
            List::Listed(page) => {
                let (lines, at) = self.contents_lines(page);
                let lines = lines.into_iter().map(|(depth, open)| line(depth, open));
                (lines.collect(), at)
            }
            List::Graph => {
                let lines = self.graph.rows.iter();
                let lines = lines.map(|row| line(row.depth, row.open));
                (lines.collect(), self.graph.position())
            }
            List::Coverage => {
                let tree = &self.coverage.tree;
                let lines = tree.rows.iter().map(|row| line(row.depth, row.open));
                (lines.collect(), tree.position())
            }
            List::References | List::Values(_) | List::Stack | List::Points | List::Scripts => {
                let (lines, at) = match (list, &self.peek) {
                    (List::References, Some(peek)) => peek.lines(),
                    _ => self.debug.lines_of(list),
                };
                let lines = lines.into_iter().map(|(depth, open)| line(depth, open));
                (lines.collect(), at)
            }
        }
    }

    pub(super) fn scroll_of(&self, list: List) -> Option<&UniformListScrollHandle> {
        Some(match list {
            List::Files => &self.tree_scroll,
            List::Editors => &self.open_editors.scroll,
            List::Outline => &self.outline.scroll,
            List::Timeline => &self.timeline.scroll,
            List::Search => &self.found.scroll,
            List::Calls => &self.hierarchy.as_ref()?.scroll,
            List::Problems => &self.problem_view.scroll,
            List::Comments => &self.comments.list_scroll,
            List::Refactor => &self.refactor.scroll,
            List::Extensions(shelf) => self.gallery.shelves.scroll(shelf),
            List::Crumbs => &self.crumbs.list.as_ref()?.scroll,
            List::Tree(ix) => &self.trees.get(ix)?.1,
            List::Changes => &self.changes.scroll,
            List::Listed(page) => &self.multi_diff(page)?.contents.scroll,
            List::Tests => &self.test_tree.scroll,
            List::Graph => &self.graph.scroll,
            List::Coverage => &self.coverage.scroll,
            List::References => &self.peek.as_ref()?.scroll,
            // These draw all of their rows and find the chosen one themselves.
            List::Values(_) | List::Stack | List::Points | List::Scripts => return None,
        })
    }

    pub(super) fn go_to_line(&mut self, list: List, row: usize) {
        match list {
            List::Files => {
                let path = self.workspace.rows().get(row).map(|row| row.path.clone());
                self.explorer.selection.single(path);
            }
            List::Editors => {
                let row = self.open_editor_rows().get(row).copied();
                self.open_editors.selected = row.map(|row| self.row_key(row));
            }
            List::Outline => self.outline.select(row),
            List::Timeline => self.timeline.selection.select(row, false, false),
            List::Search => self.choose_row(row),
            List::Calls => {
                if let Some(view) = &mut self.hierarchy {
                    view.selected = row;
                }
            }
            List::Problems => self.problem_view.select(row, &self.problems),
            List::Comments => {
                let list = &mut self.comments.list;
                list.selected = list.rows.get(row).map(Entry::pick);
            }
            List::Refactor => self.go_in_refactoring(row),
            List::Extensions(shelf) => self.select_shelf_row(shelf, row),
            List::Crumbs => {
                if let Some(list) = &mut self.crumbs.list {
                    list.select(row);
                }
            }
            List::Tree(ix) => self.go_in_tree(ix, row, false),
            List::Tests => self.select_test(row),
            List::Changes => self.changes.select(row),
            List::Listed(page) => self.go_in_contents(page, row),
            List::Graph => self.graph.select(row, ScrollStrategy::Nearest),
            List::Coverage => self.go_in_coverage(row),
            List::References => {
                if let Some(peek) = &mut self.peek {
                    peek.go_to(row);
                }
            }
            List::Values(_) | List::Stack | List::Points | List::Scripts => {
                self.debug.go_in(list, row);
            }
        }
        self.show_line(list, row);
    }

    /// Scroll to a row.
    pub(super) fn show_line(&mut self, list: List, row: usize) {
        if list.in_debugger() {
            self.debug.go_in(list, row);
        }
        if let Some(scroll) = self.scroll_of(list) {
            scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    /// Close these rows from the last one up, so that the others keep their
    /// numbers.
    fn close_lines(
        &mut self,
        list: List,
        lines: &[Line],
        rows: Range<usize>,
        cx: &mut Context<Self>,
    ) {
        for row in rows.rev().filter(|row| lines[*row].open == Some(true)) {
            match list {
                List::Files => {
                    let path = self.workspace.rows()[row].path.clone();
                    self.workspace.toggle(&path);
                }
                List::Outline => self.outline.turn(row, false),
                List::Search => self.toggle_row(row),
                List::Problems => self.problem_view.toggle(row, &self.problems),
                List::Comments => {
                    let list = &mut self.comments.list;
                    if let Pick::File(place) = list.rows[row].pick() {
                        list.toggle(&place);
                        self.refresh_comment_list();
                    }
                }
                List::Refactor => {
                    if let Some(live) = &mut self.refactor.live {
                        live.turn(row);
                    }
                }
                List::Crumbs => self.turn_crumb_row(row),
                List::Tests => {
                    let id = self.testing.items[row].id.clone();
                    self.test_action("toggle", Some(&id), cx);
                }
                List::Changes => self.turn_changes(row, cx),
                List::Listed(page) => self.turn_contents(page, row, cx),
                List::Graph => self.turn_graph(row, cx),
                List::Coverage => self.toggle_coverage_row(row, cx),
                List::References => {
                    if let Some(peek) = &mut self.peek {
                        peek.close(row);
                    }
                }
                List::Values(_) | List::Stack | List::Points | List::Scripts => {
                    self.debug.close_in(list, row);
                }
                _ => {}
            }
        }
    }

    fn close_whole(&mut self, list: List, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let (lines, at) = self.lines(list);
        match list {
            List::Editors | List::Timeline | List::Calls | List::Extensions(_) => return false,
            List::Tree(ix) => {
                self.act_on_tree(ix, None, "collapseAll", json!({}));
                return true;
            }
            List::Files => self.workspace.collapse_all(),
            // The Outline makes its new rows when it is drawn.
            List::Outline => {
                let above = at.and_then(|at| (0..=at).rev().find(|row| lines[*row].depth == 0));
                if let Some(row) = above {
                    self.outline.select(row);
                }
                self.outline_command(outline::COLLAPSE, w, cx);
                return true;
            }
            _ => self.close_lines(list, &lines, 0..lines.len(), cx),
        }
        if let Some(at) = at {
            self.go_to_line(list, top(&lines, at));
        }
        true
    }

    /// Nothing happens at the end, so that the key can do something else.
    fn scroll_list(&self, list: List, x: f32, y: f32) -> bool {
        self.scroll_of(list)
            .is_some_and(|scroll| scroll_by(scroll, x, y))
    }

    pub(super) fn press_in_list(
        &mut self,
        list: List,
        keys: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Ok(keystroke) = Keystroke::parse_with_os(keys, cx.platform_info().os) else {
            return false;
        };
        let event = KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: false,
        };
        match list {
            List::Files => self.explorer_key(&event, w, cx),
            List::Editors => self.open_editors_key(&event, w, cx),
            List::Outline => self.outline_key(&event, w, cx),
            List::Search => self.search_key(&event, w, cx),
            List::Calls => self.hierarchy_key(&event, w, cx),
            List::Problems => self.problem_key(&event.keystroke, w, cx),
            List::Comments => self.comment_list_key(&event.keystroke, w, cx),
            List::Refactor => self.refactor_key(&event.keystroke, w, cx),
            List::Extensions(_) => self.shelves_key(&event, w, cx),
            List::Crumbs => self.crumb_list_key(&event, w, cx),
            List::Tree(_) => self.tree_key(&event, w, cx),
            List::Tests => self.test_key(&event, w, cx),
            List::Changes => self.changes_key(&event, w, cx),
            List::Listed(_) => self.contents_key(&event, w, cx),
            List::Timeline => {
                self.timeline_key(&event, w, cx);
                true
            }
            List::Graph => self.graph_key(&event, w, cx),
            List::Coverage => self.coverage_key(&event, w, cx),
            List::References => self.peek_list_key(&event.keystroke, w, cx),
            List::Values(pane) => {
                self.value_list_key(pane, &event, w, cx);
                true
            }
            List::Stack => {
                self.stack_key(&event, w, cx);
                true
            }
            List::Points => {
                self.point_list_key(&event, w, cx);
                true
            }
            List::Scripts => {
                self.script_key(&event, w, cx);
                true
            }
        }
    }

    fn clear_list(&mut self, list: List, at: Option<usize>, w: &Window) -> bool {
        match list {
            List::Files => {
                let selection = &mut self.explorer.selection;
                let cursor = selection.cursor.take().filter(|_| selection.multiple());
                selection.single(cursor);
            }
            List::Search if self.found.results.many() => {
                if let Some(at) = at {
                    self.choose_row(at);
                }
            }
            List::Problems if self.problem_view.tree.many() => {
                if let Some(at) = at {
                    self.problem_view.select(at, &self.problems);
                }
            }
            List::Timeline => {
                self.timeline.selection.clear();
                self.sync_timeline_context(w);
            }
            List::Tree(ix) => self.act_on_tree(ix, None, "clear", json!({})),
            _ => return false,
        }
        true
    }

    fn toggle_line(&mut self, list: List, row: usize, w: &Window) -> bool {
        match list {
            List::Files => (self.explorer.selection).select(&self.workspace, row, true, false),
            List::Search => {
                let results = &mut self.found.results;
                let key = results.rows()[row].key(&self.search.matches);
                key.into_iter().for_each(|key| results.also(key));
            }
            List::Timeline => {
                self.timeline.selection.select(row, true, false);
                self.sync_timeline_context(w);
            }
            List::Problems => self.problem_view.tree.also(row, &self.problems),
            List::Tree(ix) if self.trees[ix].0.many => {
                self.act_on_tree(ix, Some(row), "open", json!({"toggle":true}));
            }
            _ => return false,
        }
        true
    }

    /// Open what the row shows. The list keeps the keyboard.
    fn open_line(&mut self, list: List, row: usize, w: &mut Window, cx: &mut Context<Self>) {
        let focus = w.focused(cx);
        match list {
            List::Files
            | List::Editors
            | List::Search
            | List::Extensions(_)
            | List::Tests
            | List::Listed(_) => {
                self.press_in_list(list, "space", w, cx);
            }
            List::Outline => {
                let place = (self.outline.revision, row);
                self.open_symbol(place, false, false, w, cx);
            }
            _ => {
                self.press_in_list(list, "enter", w, cx);
            }
        }
        if let Some(focus) = focus {
            w.focus(&focus, cx);
        }
    }

    fn run_in_list(
        &mut self,
        list: List,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let find = |keys: &[(&str, &'static str)]| {
            let found = keys.iter().find(|(name, _)| *name == id);
            found.map(|(_, keys)| *keys)
        };
        if let Some(keys) = find(&PRESSES) {
            // Enter renames a file on macOS.
            let renames = cfg!(target_os = "macos") && list == List::Files;
            let keys = if renames && keys == "enter" {
                "cmd-down"
            } else {
                keys
            };
            return self.press_in_list(list, keys, w, cx);
        }
        // These also stop at rows that a search does not match.
        if let Some(key) = find(&SHORTCUTS).and_then(|keys| keys.strip_prefix("alt-")) {
            if !matches!(list, List::Files | List::Outline) && !self.is_searching(list) {
                return self.press_in_list(list, key, w, cx);
            }
            let (lines, at) = self.lines(list);
            if let Some(row) = tree_find::step(vec![], lines.len(), at, key) {
                self.go_to_line(list, row);
            }
            return true;
        }
        match id {
            SCROLL_UP => return self.scroll_list(list, 0., 10.),
            SCROLL_DOWN => return self.scroll_list(list, 0., -10.),
            list_extras::LEFT => return self.scroll_list(list, 10., 0.),
            list_extras::RIGHT => return self.scroll_list(list, -10., 0.),
            list_extras::HOVER => return self.show_list_hover(list, cx),
            problems::columns::RESIZE => {
                return list == List::Problems && self.ask_problem_column(w, cx);
            }
            FOLD_ALL => return self.close_whole(list, w, cx),
            _ => {}
        }
        let (lines, at) = self.lines(list);
        if id == CLEAR {
            return self.clear_list(list, at, w);
        }
        let Some(at) = at else {
            return false;
        };
        match (id, list) {
            (TOGGLE, _) => return self.toggle_line(list, at, w),
            (PRESERVE, _) => self.open_line(list, at, w, cx),
            (PARENT, _) => {
                if let Some(row) = parent(&lines, at) {
                    self.go_to_line(list, row);
                }
            }
            (FOLD_BELOW, List::Tree(ix)) => {
                self.act_on_tree(ix, Some(at), "collapseDeep", json!({}));
            }
            (FOLD_BELOW, _) => {
                self.close_lines(list, &lines, branch(&lines, at), cx);
                self.go_to_line(list, at);
            }
            _ => return false,
        }
        true
    }

    /// A shortcut can say how many rows to go.
    pub(super) fn repeat_list_command(
        &mut self,
        id: &str,
        times: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(&(id, _, _)) = COMMANDS.iter().find(|entry| entry.0 == id) else {
            return;
        };
        let rows = self.selected_line(w).map_or(1000, |(_, rows, _)| rows);
        for _ in 0..times.min(rows as u64) {
            self.command(&Cmd(id), w, cx);
        }
    }

    pub(super) fn run_list_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if tree_pins::handles(id) {
            self.pins_command(id, w, cx);
        } else if let Some(list) = self.focused_list(w) {
            self.run_in_list(list, id, w, cx);
            cx.notify();
        }
    }

    /// The list that has the keyboard, how many rows it has, and which one is
    /// selected.
    pub(super) fn selected_line(
        &self,
        w: &Window,
    ) -> Option<(UniformListScrollHandle, usize, Option<usize>)> {
        let list = self.focused_list(w)?;
        let (lines, at) = self.lines(list);
        Some((self.scroll_of(list)?.clone(), lines.len(), at))
    }

    pub(super) fn list_shortcut(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &event.keystroke;
        if self.picker.is_some() {
            return false;
        }
        if menu_key::opens(key) {
            return self.show_own_menu(key, w, cx);
        }
        if self.hide_list_hover(&key.key, cx) || self.pins_key(event, w, cx) {
            return true;
        }
        let Some(id) = shortcut(key, cx.platform_info().os) else {
            return false;
        };
        let Some(list) = self.focused_list(w) else {
            return false;
        };
        let ends = || self.scroll_of(list).map_or((true, true), ends);
        let id = match id {
            _ if cx.platform_info().os != OperatingSystem::Mac => id,
            SCROLL_UP if ends().0 => COLLAPSE,
            SCROLL_DOWN if ends().1 => SELECT,
            id => id,
        };
        // In Explorer these keys move without selecting.
        let moves = list == List::Files && matches!(id, SCROLL_UP | SCROLL_DOWN);
        !moves && !self.takes_key(id, key, w, cx) && self.run_in_list(list, id, w, cx)
    }

    /// What the conditions of shortcuts can ask about the list.
    pub(super) fn list_context(&self, w: &Window, cx: &App) -> Vec<(&'static str, bool)> {
        let pins = self.focused_pins(w);
        // The field above a tree is a part of it.
        let list = pins.or_else(|| self.focused_list(w));
        let Some(list) = list.or_else(|| self.focused_tree_field(w, cx)) else {
            return vec![];
        };
        let (lines, at) = self.lines(list);
        let open = at.and_then(|at| lines[at].open);
        let (many, several) = match list {
            List::Files => (true, self.explorer.selection.multiple()),
            List::Search => (true, self.found.results.many()),
            List::Timeline => (true, self.timeline.selection.many()),
            List::Problems => (true, self.problem_view.tree.many()),
            List::Tree(ix) => {
                let tree = &self.trees[ix].0;
                (tree.many, tree.selection.len() > 1)
            }
            _ => (false, false),
        };
        let child = at.is_some_and(|at| branch(&lines, at).len() > 1);
        let (top, bottom) = self.scroll_of(list).map_or((true, true), ends);
        vec![
            ("listScrollAtTop", top),
            ("listScrollAtBottom", bottom),
            ("listFocus", true),
            ("treestickyScrollFocused", pins.is_some()),
            ("listSupportsMultiselect", many),
            ("listMultiSelection", several),
            ("listHasSelectionOrFocus", at.is_some()),
            ("listSupportsFind", tree_find::supports(list)),
            ("listSupportsTypeNavigation", true),
            ("listSupportsKeyboardNavigation", true),
            ("treeFindOpen", self.is_searching(list)),
            ("treeElementCanCollapse", open == Some(true)),
            ("treeElementCanExpand", open == Some(false)),
            ("treeElementHasChild", child),
            (
                "treeElementHasParent",
                at.is_some_and(|at| parent(&lines, at).is_some()),
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_know_what_is_around_them() {
        let lines = [0, 1, 2, 1, 0, 0].map(|depth| Line { depth, open: None });
        let parents: Vec<_> = (0..6).map(|at| parent(&lines, at)).collect();
        assert_eq!(parents, [None, Some(0), Some(1), Some(0), None, None]);
        let below: Vec<_> = (0..6).map(|at| branch(&lines, at)).collect();
        assert_eq!(below, [0..4, 1..3, 2..3, 3..4, 4..5, 5..6]);
        let tops: Vec<_> = (0..6).map(|at| top(&lines, at)).collect();
        assert_eq!(tops, [0, 0, 0, 0, 1, 2]);
    }

    #[test]
    fn every_command_is_known_and_every_key_is_its_own() {
        for os in [OperatingSystem::Mac, OperatingSystem::Windows] {
            for (id, keys) in SHORTCUTS {
                let key = Keystroke::parse_with_os(keys, os).unwrap();
                assert_eq!(shortcut(&key, os), Some(id));
            }
            let plain = Keystroke::parse_with_os("down", os).unwrap();
            assert_eq!(shortcut(&plain, os), None);
        }
        let ids = keys(OperatingSystem::Mac)
            .map(|(id, _)| id)
            .chain([PRESERVE, PARENT, CLEAR, FOLD_BELOW]);
        for id in ids {
            assert!(handles(id));
            assert!(COMMANDS.iter().any(|(name, ..)| *name == id), "{id}");
        }
        assert!(!handles("list.find"));
    }
}
