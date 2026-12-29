//! The menu of a right click, with the Menu key or Shift+F10: for the text at
//! the cursor, and for the selected row of a list.
use super::*;
use gpui::{
    App, Bounds, Keystroke, ListState, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, PlatformInput, Point, ScrollHandle, point, px, size,
};
use std::{cell::Cell, rc::Rc};
use view_locations::Inner;

pub(crate) const SHOW: &str = "editor.action.showContextMenu";
/// The key beside the right Ctrl key.
pub(crate) const KEY: &str = "menu";

pub(super) fn opens(key: &Keystroke) -> bool {
    let mods = key.modifiers;
    match key.key.as_str() {
        KEY => !mods.modified(),
        "f10" => mods == Modifiers::shift(),
        _ => false,
    }
}

/// The lines of a list, to find one on the screen.
pub(super) enum Rows {
    /// All are as high as each other.
    Even(UniformListScrollHandle, usize),
    Lines(ListState),
    /// The selected row notes its place when it is drawn, and scrolls into
    /// view if it is asked to.
    Noted {
        scroll: ScrollHandle,
        place: Rc<Cell<Option<Bounds<Pixels>>>>,
        reveal: Rc<Cell<bool>>,
    },
}

/// A list of the debugger, if it has the keyboard.
fn noted<T>(
    list: &debug::list::List<T>,
    scroll: &ScrollHandle,
    w: &Window,
) -> Option<(Rows, Option<usize>)> {
    let rows = Rows::Noted {
        scroll: scroll.clone(),
        place: list.place.clone(),
        reveal: list.reveal.clone(),
    };
    let row = list.chosen.is_some().then_some(0);
    list.is_focused(w).then_some((rows, row))
}

/// Show a menu. The checks of the desktop only take down where it would be.
pub(super) fn show(
    _about: &str,
    menu: NativeMenu,
    at: Point<Pixels>,
    w: &mut Window,
    cx: &mut App,
) {
    #[cfg(feature = "smoke")]
    if smoke::keeps_menu(_about, at) {
        return smoke::keep_items(&menu);
    }
    menu.show(at, w, cx);
}

impl Rows {
    /// The list and one of its rows, also if it is out of sight.
    fn place(&self, row: usize) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
        match self {
            Self::Even(scroll, count) => {
                let state = scroll.0.borrow();
                let view = state.base_handle.bounds();
                let whole = state.last_item_size?.contents.height;
                let height = whole / (*count).max(1) as f32;
                let top = view.top() + state.base_handle.offset().y + height * row as f32;
                let row = Bounds::new(point(view.left(), top), size(view.size.width, height));
                Some((view, row))
            }
            Self::Lines(list) => Some((list.viewport_bounds(), list.bounds_for_item(row)?)),
            Self::Noted { scroll, place, .. } => Some((scroll.bounds(), place.get()?)),
        }
    }

    fn reveal(&self, row: usize) {
        match self {
            Self::Even(scroll, _) => scroll.scroll_to_item(row, ScrollStrategy::Nearest),
            Self::Lines(list) => list.scroll_to_reveal_item(row),
            Self::Noted { reveal, .. } => reveal.set(true),
        }
    }
}

/// Low in the row, so that the menu leaves its name free.
fn spot((view, row): (Bounds<Pixels>, Bounds<Pixels>)) -> Option<Point<Pixels>> {
    let at = point(row.left() + px(8.), row.bottom() - px(2.));
    (row.top() > view.top() - px(1.) && view.contains(&at)).then_some(at)
}

/// Below the cursor, if it is in sight.
fn below_caret(editor: &EditorState) -> Option<Point<Pixels>> {
    let geometry = editor.prepaint_caret_geometry()?;
    let caret = geometry.cursor_bounds();
    let top = caret.top() + geometry.scroll_offset().y;
    let at = point(caret.left(), top + geometry.line_height());
    let area = geometry.input_bounds();
    (top > area.top() - px(1.)
        && at.y <= area.bottom() + px(1.)
        && area.contains(&point(at.x, top)))
    .then_some(at)
}

/// Rows and extensions have their menus on a right click, so this makes one.
fn press(at: Point<Pixels>, w: &mut Window, cx: &mut App) {
    w.defer(cx, move |w, cx| {
        let pointer = w.mouse_position();
        let click = MouseDownEvent {
            button: MouseButton::Right,
            position: at,
            click_count: 1,
            ..Default::default()
        };
        w.dispatch_event(PlatformInput::MouseDown(click), cx);
        // The mouse itself has not moved.
        let back = MouseMoveEvent {
            position: pointer,
            pressed_button: None,
            modifiers: Modifiers::default(),
        };
        w.dispatch_event(PlatformInput::MouseMove(back), cx);
    });
}

impl Workbench {
    /// Run this when the next frame shows what has just been scrolled to.
    pub(super) fn once_drawn(
        w: &Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let this = cx.weak_entity();
        cx.notify();
        // The first one comes before that frame is drawn.
        w.on_next_frame(move |w, _| {
            w.on_next_frame(move |w, cx| {
                let _ = this.update(cx, |app, cx| run(app, w, cx));
            });
        });
    }

    /// The active editor, or the one of the selected cell in a notebook.
    fn editor_with_menu(&self) -> Option<&Entity<EditorState>> {
        let own = self.tabs.get(self.active)?.editor();
        own.or_else(|| self.focused_cell())
    }

    /// Where the menu of the active editor goes, or nothing if the settings
    /// turn it off.
    fn text_menu_place(&self, cx: &App) -> Option<Result<Point<Pixels>, ()>> {
        let editor = self.editor_with_menu()?;
        let (path, language) = self.scope_of(editor).unwrap_or_default();
        if self.settings.at(path, "editor.contextmenu", language) == false {
            return None;
        }
        Some(below_caret(editor.read(cx)).ok_or(()))
    }

    pub(super) fn show_text_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.text_menu_place(cx) {
            Some(Ok(at)) => self.open_text_menu(at, w, cx),
            Some(Err(())) => {
                let Some(editor) = self.editor_with_menu().cloned() else {
                    return;
                };
                let state = editor.read(cx);
                let at = Pos::at(state.text(), state.cursor());
                Self::reveal_editor(&editor, at, at, 0, cx);
                Self::once_drawn(w, cx, |app, w, cx| {
                    if let Some(Ok(at)) = app.text_menu_place(cx) {
                        app.open_text_menu(at, w, cx);
                    }
                });
            }
            None => {}
        }
    }

    fn open_text_menu(&self, at: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor_with_menu() {
            w.focus(&editor.focus_handle(cx), cx);
            show("editor", self.text_items(w, cx), at, w, cx);
        }
    }

    /// Whether something with a menu has the keyboard, besides a text.
    pub(super) fn show_own_menu(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // A shell gets Shift+F10, as in Code OSS.
        let terminal = self.focused_terminal(w, cx).filter(|_| key.key == KEY);
        if let Some(terminal) = terminal.cloned() {
            terminal.update(cx, |terminal, cx| terminal.show_menu(cx));
            return true;
        }
        if let Some(ix) = self.tab_with_keys(w) {
            self.open_tab_menu(ix, self.parts.links.corner(), w, cx);
            return true;
        }
        if self.has_empty_keys(w) {
            let middle = self.parts.empty.get().center();
            self.table_menu_at(view::EMPTY_GROUP_MENU, middle, w, cx);
            return true;
        }
        if let Some((bar, name, at)) = self.parts.links.menu(w) {
            self.button_menu(&bar, &name, at, w, cx);
            return true;
        }
        // Those of extensions open theirs themselves.
        let own = self.view_locations.panes.head.is_none();
        if own && self.parts.headings.has_keys(w) {
            press(self.parts.links.corner() + point(px(8.), px(-4.)), w, cx);
            return true;
        }
        if let Some(id) = self.parts.links.in_title(w) {
            let own = |name: &&str| id.strip_prefix("header-") == Some(*name);
            match [accounts::ACCOUNTS, accounts::MANAGE]
                .iter()
                .find(|name| own(name))
            {
                Some(name) => self.hide_menu(name, w, cx),
                None => self.title_bar_menu(w, cx),
            }
            return true;
        }
        self.show_row_menu(w, cx)
            || self.cell_menu_key(w, cx)
            || self.comparison_menu_key(w, cx)
            || self.notice_menu_key(w, cx)
    }

    pub(super) fn show_row_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((rows, row)) = self.rows_with_menu(w) else {
            return false;
        };
        let Some(row) = row else {
            // Nothing is selected, so it is about the folder of all.
            if self.explorer.focus.is_focused(w) {
                let corner = self.tree_scroll.0.borrow().base_handle.bounds().origin;
                let root = self.workspace.root.clone();
                self.explorer_menu(root, true, corner + point(px(8.), px(8.)), w, cx);
            }
            return true;
        };
        if let Some(at) = rows.place(row).and_then(spot) {
            press(at, w, cx);
        } else {
            rows.reveal(row);
            Self::once_drawn(w, cx, move |_, w, cx| {
                if let Some(at) = rows.place(row).and_then(spot) {
                    press(at, w, cx);
                }
            });
        }
        true
    }

    fn rows_with_menu(&self, w: &Window) -> Option<(Rows, Option<usize>)> {
        let (changes, repositories) = (&self.changes, &self.repositories);
        if changes.focus.is_focused(w) {
            let rows = Rows::Even(changes.scroll.clone(), changes.rows.len());
            return Some((rows, changes.position()));
        }
        if repositories.focus.is_focused(w) {
            let (count, at) = self.repository_place();
            return Some((Rows::Even(repositories.scroll.clone(), count), at));
        }
        let variables = &self.variables;
        if (variables.list.focus.as_ref()).is_some_and(|focus| focus.is_focused(w)) {
            let rows = Rows::Even(variables.scroll.clone(), variables.rows.len());
            return Some((rows, variables.place()));
        }
        let selected = self.selected_line(w);
        selected
            .or_else(|| self.line_with_menu(w))
            .map(|(scroll, count, at)| (Rows::Even(scroll, count), at))
            .or_else(|| self.debug_row_with_menu(w))
    }

    fn line_with_menu(
        &self,
        w: &Window,
    ) -> Option<(UniformListScrollHandle, usize, Option<usize>)> {
        let (results, graph) = (&self.results, &self.graph);
        if let Some(peek) = &results.peek
            && peek.focus.is_focused(w)
        {
            let (_, tree) = results.view(test_results::Spot::Peek)?;
            return Some((peek.scroll.clone(), tree.rows.len(), tree.position()));
        }
        if results.focus.is_focused(w) {
            let (_, tree) = results.view(test_results::Spot::Panel)?;
            return Some((results.scroll.clone(), tree.rows.len(), tree.position()));
        }
        if let Some(row) = self.terminals.focused_row(w) {
            return Some(row);
        }
        if let Some(row) = self.ports.focused_row(w) {
            return Some(row);
        }
        if let Some(page) = self.active_shortcuts()
            && let Some(row) = page.list(w)
        {
            return Some(row);
        }
        if let Some(row) = self.focused_setting(w) {
            return Some(row);
        }
        let is_open = graph.focus.is_focused(w) && self.inner_open(Inner::Graph);
        is_open.then(|| (graph.scroll.clone(), graph.rows.len(), graph.position()))
    }

    fn debug_row_with_menu(&self, w: &Window) -> Option<(Rows, Option<usize>)> {
        use debug::values::Pane;
        let (debug, repl) = (&self.debug, &self.repl);
        if repl.lines_focus.is_focused(w) {
            let rows = repl.rows()?;
            let at = rows.current().and_then(|row| rows.index(row));
            return Some((Rows::Lines(rows.list.clone()), at));
        }
        let scroll = |inner| self.debug_scroll(inner);
        let values = |pane| &debug.tree(pane).list;
        noted(&debug.list, scroll(Inner::Breakpoints), w)
            .or_else(|| noted(&debug.stack, scroll(Inner::CallStack), w))
            .or_else(|| noted(values(Pane::Variables), scroll(Inner::Variables), w))
            .or_else(|| noted(values(Pane::Watch), scroll(Inner::Watch), w))
            .or_else(|| noted(values(Pane::Hover), &debug.hover_scroll, w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_usual_keys_open_a_menu() {
        let opens = |keys: &'static str| opens(&Keystroke::parse(keys).unwrap());
        assert!(opens("menu") && opens("shift-f10"));
        for keys in ["f10", "ctrl-shift-f10", "alt-menu", "shift-f9", "m"] {
            assert!(!opens(keys), "{keys}");
        }
    }

    #[test]
    fn a_menu_opens_low_in_a_row_that_is_in_sight() {
        let bounds = |top: f32, height: f32| {
            Bounds::new(point(px(50.), px(top)), size(px(200.), px(height)))
        };
        let view = bounds(100., 220.);
        let at = |top| spot((view, bounds(top, 22.)));
        assert_eq!(at(100.), Some(point(px(58.), px(120.))));
        assert_eq!(at(298.), Some(point(px(58.), px(318.))));
        // Half of a row is not enough, above or below.
        assert_eq!((at(90.), at(310.), at(700.)), (None, None, None));
    }
}
