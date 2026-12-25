//! Refactor Preview: the changes of a rename or another refactoring as a tree,
//! where each can be compared and left out before anything happens.
mod model;
mod review;

use super::*;
use crate::host::refactor::Kind;
use gpui::{App, FocusHandle, Keystroke, WeakFocusHandle};
pub(super) use model::{Model, Row, Snippet};
pub(super) use review::is_preview;
use search::list::Opening;
use std::collections::HashSet;
use tree_find::{Names, Query};

pub(super) const APPLY: &str = "refactorPreview.apply";
pub(super) const DISCARD: &str = "refactorPreview.discard";
pub(super) const TOGGLE: &str = "refactorPreview.toggleCheckedState";
pub(super) const BY_FILE: &str = "refactorPreview.groupByFile";
pub(super) const BY_TYPE: &str = "refactorPreview.groupByType";
pub(super) const GROUPING: &str = "refactorPreview.toggleGrouping";
pub(super) const FOCUS: &str = "refactorPreview.focus";

/// Lines below a file that begin open.
const OPEN: usize = 10;

pub(super) fn handles(id: &str) -> bool {
    [APPLY, DISCARD, TOGGLE, BY_FILE, BY_TYPE, GROUPING, FOCUS].contains(&id)
}

pub(super) struct Refactor {
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    pub live: Option<Live>,
    /// The next refactoring with more than one type begins like this.
    pub by_type: bool,
    #[cfg(feature = "smoke")]
    pub bounds: Vec<gpui::Bounds<gpui::Pixels>>,
}

/// The refactoring that waits for an answer.
pub(super) struct Live {
    request: u64,
    pub model: Model,
    pub rows: Vec<Row>,
    open: HashSet<Row>,
    /// Groups by file and by type keep their own cursor.
    cursors: [Option<Row>; 2],
    by_type: bool,
    /// Clicks on rows that are gone do nothing.
    pub generation: u64,
    panel: (Bottom, bool),
    focus: Option<WeakFocusHandle>,
    opening: Option<Task<()>>,
    /// What rows need to have, while a search hides the others.
    wanted: Option<Query>,
}

impl Refactor {
    pub fn new(cx: &mut App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            live: None,
            by_type: false,
            #[cfg(feature = "smoke")]
            bounds: vec![],
        }
    }

    /// The panel that comes back later, if it was open.
    pub fn panel_before(&self) -> Option<Bottom> {
        let (panel, open) = self.live.as_ref()?.panel;
        open.then_some(panel)
    }
}

impl Live {
    fn arrange(&mut self) {
        self.rows = (self.model).rows(!self.by_type, |row| self.open.contains(&row));
        if let Some(query) = &self.wanted {
            let rows = std::mem::take(&mut self.rows);
            self.rows = query.sift(rows, |row| self.depth(*row), |row| self.names(*row));
        }
        self.generation += 1;
        if self.at().is_none() {
            let cursor = self.cursor();
            // The file of a closed line is still there.
            self.cursors[usize::from(self.by_type)] = match cursor {
                Some(Row::Text(category, file, _)) => {
                    let above = [Row::File(category, file)];
                    let category = category.map(Row::Category);
                    let mut above = above.into_iter().chain(category);
                    above.find(|row| self.rows.contains(row))
                }
                Some(Row::File(Some(category), _)) => Some(Row::Category(category)),
                _ => None,
            };
        }
    }

    pub fn look_for(&mut self, wanted: Option<Query>) {
        self.wanted = wanted;
        self.arrange();
    }

    /// The texts of a row that a search looks at. It does not look at edits.
    pub fn names(&self, row: Row) -> Names {
        match row {
            Row::Category(ix) => vec![Model::title(&self.model.categories[ix].label).into()],
            Row::File(_, file) => vec![self.model.files[file].name()],
            Row::Text(..) => vec![],
        }
    }

    pub fn cursor(&self) -> Option<Row> {
        self.cursors[usize::from(self.by_type)]
    }

    pub fn at(&self) -> Option<usize> {
        let cursor = self.cursor()?;
        self.rows.iter().position(|row| *row == cursor)
    }

    pub fn grouped_by_type(&self) -> bool {
        self.by_type
    }

    /// `None` for a row with nothing inside.
    pub fn is_open(&self, row: Row) -> Option<bool> {
        let branch = match row {
            Row::Category(_) => true,
            Row::File(category, file) => !self.model.texts_of(category, file).is_empty(),
            Row::Text(..) => false,
        };
        branch.then(|| self.open.contains(&row))
    }

    pub fn depth(&self, row: Row) -> usize {
        match row {
            Row::Category(_) => 0,
            Row::File(category, _) => usize::from(category.is_some()),
            Row::Text(category, ..) => 1 + usize::from(category.is_some()),
        }
    }

    pub fn go_to(&mut self, row: usize) {
        let row = self.rows.get(row).copied();
        self.cursors[usize::from(self.by_type)] = row;
    }

    pub fn turn(&mut self, row: usize) {
        let Some(row) = self.rows.get(row).copied() else {
            return;
        };
        if self.is_open(row).is_some() {
            if !self.open.remove(&row) {
                self.open.insert(row);
            }
            self.arrange();
        }
    }

    /// The first files, or everything in the first types, begins open.
    fn open_first(&mut self) {
        let model = &self.model;
        let files = model.sorted().into_iter().take(OPEN);
        self.open.extend(files.map(|file| Row::File(None, file)));
        for (ix, category) in model.categories.iter().enumerate().take(OPEN) {
            self.open.insert(Row::Category(ix));
            let files = category.parts.iter();
            self.open
                .extend(files.map(|part| Row::File(Some(ix), part.file)));
        }
    }
}

impl Workbench {
    pub(super) fn refactoring(&self) -> bool {
        self.refactor.live.is_some()
    }

    fn refactor_visible(&self) -> bool {
        self.tab_open(Bottom::RefactorPreview)
    }

    pub(super) fn refactor_focused(&self, w: &Window) -> bool {
        self.refactor_visible() && self.refactor.focus.is_focused(w)
    }

    /// The same, also while one of the buttons below the rows has it.
    pub(super) fn refactor_has_keys(&self, w: &Window) -> bool {
        let button = || self.parts.links.focused(w);
        self.refactor_focused(w)
            || self.refactor_visible() && button().is_some_and(|id| id == APPLY || id == DISCARD)
    }

    /// Whether a command can do something now.
    pub(super) fn refactor_command_listed(&self, id: &str) -> bool {
        let live = self.refactor.live.as_ref();
        match id {
            APPLY => live.is_some_and(|live| live.model.any_checked()),
            DISCARD => live.is_some(),
            // Without the view there is no row and nothing to group.
            TOGGLE | GROUPING | BY_FILE | BY_TYPE => false,
            _ => true,
        }
    }

    pub(super) fn refactor_context(&self) -> Vec<(&'static str, bool)> {
        let live = self.refactor.live.as_ref();
        let by_type = live.map_or(self.refactor.by_type, |live| live.by_type);
        vec![
            ("refactorPreview.enabled", live.is_some()),
            (
                "refactorPreview.hasCategories",
                live.is_some_and(|live| live.model.grouped()),
            ),
            ("refactorPreview.groupByFile", !by_type),
            (
                "refactorPreview.hasCheckedChanges",
                live.is_some_and(|live| live.model.any_checked()),
            ),
        ]
    }

    /// Show the changes of a refactoring. An answer goes back to the
    /// extension host, which then makes the accepted ones.
    pub(super) fn preview_refactoring(
        &mut self,
        request: u64,
        model: Model,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.refactoring() {
            return self.start_refactoring(request, model, w, cx);
        }
        let answer = w.ask(
            gpui::PromptLevel::Info,
            "Another refactoring is being previewed.",
            Some(
                "Press 'Continue' to discard the previous refactoring and continue with the current refactoring.",
            ),
            &[
                gpui::PromptButton::new("Continue"),
                gpui::PromptButton::cancel("Cancel"),
            ],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let go = answer.await == Ok(0);
            let _ = this.update_here(cx, |app, w, cx| {
                if !go {
                    return app.reply(request, false, Value::Null);
                }
                app.finish_refactoring(false, w, cx);
                app.start_refactoring(request, model, w, cx);
            });
        })
        .detach();
    }

    fn start_refactoring(
        &mut self,
        request: u64,
        model: Model,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_some() {
            self.dismiss(w, cx);
        }
        let by_type = self.refactor.by_type && model.grouped();
        let mut live = Live {
            request,
            model,
            rows: vec![],
            open: HashSet::new(),
            cursors: [None; 2],
            by_type,
            generation: 0,
            panel: (self.bottom, self.bottom_visible),
            focus: w.focused(cx).map(|focus| focus.downgrade()),
            opening: None,
            wanted: None,
        };
        live.open_first();
        live.arrange();
        self.refactor.live = Some(live);
        self.sift_tree(list_commands::List::Refactor);
        self.refactor.scroll = UniformListScrollHandle::new();
        self.show_bottom(Bottom::RefactorPreview, w, cx);
    }

    /// Answer the refactoring, and put the panel and the editors back.
    fn finish_refactoring(&mut self, accept: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = self.refactor.live.take() else {
            return;
        };
        let here = self.refactor_visible();
        let focused = self.refactor_has_keys(w);
        if self.bottom == Bottom::RefactorPreview {
            (self.bottom, self.bottom_visible) = live.panel;
            self.bottom_visible &= here;
            self.sync_terminal_selection();
        } else {
            self.leave_tab(Bottom::RefactorPreview);
        }
        // What was there before may have moved in the meantime.
        self.rearrange_views(w, cx);
        self.close_refactor_comparison(w, cx);
        if focused {
            match live.focus.and_then(|focus| focus.upgrade()) {
                Some(focus) if self.focus_is_shown(&focus, cx) => w.focus(&focus, cx),
                _ => self.focus_editor(w, cx),
            }
        }
        let value = match accept {
            true => json!(live.model.accepted()),
            false => Value::Null,
        };
        self.reply(live.request, accept, value);
        cx.notify();
    }

    /// The editor that had the keyboard may be closed by now.
    fn focus_is_shown(&self, focus: &FocusHandle, cx: &App) -> bool {
        let editor = self.tabs.get(self.active).and_then(Tab::editor);
        editor.is_some_and(|editor| editor.focus_handle(cx) == *focus)
    }

    /// Nobody waits for the answer any more.
    pub(super) fn drop_refactoring(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.finish_refactoring(false, w, cx);
    }

    pub(super) fn refactor_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if id == FOCUS {
            return self.show_bottom(Bottom::RefactorPreview, w, cx);
        }
        let Some(live) = &mut self.refactor.live else {
            return;
        };
        match id {
            APPLY if live.model.any_checked() => self.finish_refactoring(true, w, cx),
            DISCARD => self.finish_refactoring(false, w, cx),
            TOGGLE => {
                if let Some(row) = live.cursor() {
                    self.check_refactoring(row, cx);
                }
            }
            BY_FILE | BY_TYPE if live.by_type == (id == BY_TYPE) => {}
            BY_FILE | BY_TYPE | GROUPING if live.model.grouped() => {
                live.by_type = !live.by_type;
                self.refactor.by_type = live.by_type;
                live.arrange();
                let row = live.at().unwrap_or_default();
                (self.refactor.scroll).scroll_to_item(row, ScrollStrategy::Nearest);
                cx.notify();
            }
            _ => {}
        }
    }

    pub(super) fn check_refactoring(&mut self, row: Row, cx: &mut Context<Self>) {
        if let Some(live) = &mut self.refactor.live {
            live.model.toggle(row);
            self.refresh_refactor_comparison();
            cx.notify();
        }
    }

    pub(super) fn refactor_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.refactor_focused(w) || self.picker.is_some() {
            return false;
        }
        let list = list_commands::List::Refactor;
        let (typing, stops) = (self.seeks_in(list), self.stops(list));
        let Some(live) = &mut self.refactor.live else {
            return false;
        };
        let plain = key.modifiers == Default::default();
        let primary = key.modifiers == gpui::Modifiers::secondary_key(cx);
        let at = live.at();
        match key.key.as_str() {
            "enter" if primary => self.refactor_command(APPLY, w, cx),
            "enter" if plain => {
                let how = Opening {
                    focus: true,
                    ..Default::default()
                };
                self.open_refactored(how, w, cx);
            }
            "space" if plain && !typing => self.refactor_command(TOGGLE, w, cx),
            "escape" if plain => self.focus_editor(w, cx),
            name @ ("up" | "down" | "home" | "end" | "pageup" | "pagedown") if plain => {
                if let Some(row) = tree_find::step(stops, live.rows.len(), at, name) {
                    self.go_in_refactoring(row);
                    self.open_refactored_soon(w, cx);
                }
            }
            name @ ("left" | "right") if plain => {
                let Some(at) = at else { return true };
                let rows: Vec<_> = (live.rows.iter())
                    .map(|row| (live.depth(*row), live.is_open(*row)))
                    .collect();
                match tree_keys::sideways(&rows, at, name == "right") {
                    Some(tree_keys::Step::Fold(_)) => live.turn(at),
                    Some(tree_keys::Step::Focus(row)) => {
                        self.go_in_refactoring(row);
                        self.open_refactored_soon(w, cx);
                    }
                    None => {}
                }
            }
            _ => {
                let event = gpui::KeyDownEvent {
                    keystroke: key.clone(),
                    is_held: false,
                    prefer_character_input: false,
                };
                match self.type_in(list, &event) {
                    None => return false,
                    Some(None) => {}
                    Some(Some(row)) => {
                        self.go_in_refactoring(row);
                        self.open_refactored_soon(w, cx);
                    }
                }
            }
        }
        cx.notify();
        true
    }

    pub(super) fn go_in_refactoring(&mut self, row: usize) {
        if let Some(live) = &mut self.refactor.live {
            live.go_to(row);
            (self.refactor.scroll).scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn turn_in_refactoring(
        &mut self,
        generation: u64,
        row: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(live) = &mut self.refactor.live
            && live.generation == generation
        {
            live.turn(row);
            cx.notify();
        }
    }

    pub(super) fn refactor_clicked(
        &mut self,
        generation: u64,
        row: usize,
        event: &gpui::ClickEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.takes_pinned(list_commands::List::Refactor, row, event, w, cx) {
            return;
        }
        w.focus(&self.refactor.focus, cx);
        let Some(live) = &mut self.refactor.live else {
            return;
        };
        if live.generation != generation {
            return;
        }
        live.go_to(row);
        cx.notify();
        if self.click_opens(event) {
            let twice = event.click_count() > 1;
            let how = Opening {
                focus: twice,
                keep: twice,
                side: self.click_goes_beside(event.modifiers(), cx),
            };
            self.open_refactored(how, w, cx);
        }
    }

    pub(super) fn refactor_menu(
        &mut self,
        generation: u64,
        row: usize,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        w.focus(&self.refactor.focus, cx);
        let Some(live) = &mut self.refactor.live else {
            return;
        };
        if live.generation != generation {
            return;
        }
        live.go_to(row);
        cx.notify();
        let menu = NativeMenu::new()
            .menu("Toggle Change", Box::new(Cmd(TOGGLE)))
            .separator();
        let menu = match live.model.any_checked() {
            true => menu.menu("Apply Refactoring", Box::new(Cmd(APPLY))),
            false => menu,
        };
        let menu = menu.menu("Discard Refactoring", Box::new(Cmd(DISCARD)));
        let menu = match live.model.grouped() {
            true => {
                let title = "Group Changes By Type";
                menu.menu_with_check(title, live.by_type, Box::new(Cmd(GROUPING)))
            }
            false => menu,
        };
        menu.show(position, w, cx);
    }
}
