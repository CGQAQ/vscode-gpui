//! The menu of a right click, with the Menu key or Shift+F10: for the text at
//! the cursor, and for the selected row of a list.
use super::*;
use gpui::{
    App, Bounds, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels,
    PlatformInput, Point, ScrollHandle, point, px, size,
};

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
    Own(ScrollHandle),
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
            Self::Own(scroll) => {
                let row = scroll.bounds_for_item(row)?;
                Some((scroll.bounds(), row + point(px(0.), scroll.offset().y)))
            }
        }
    }

    fn reveal(&self, row: usize) {
        match self {
            Self::Even(scroll, _) => scroll.scroll_to_item(row, ScrollStrategy::Nearest),
            Self::Own(scroll) => scroll.scroll_to_item(row),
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
    fn once_drawn(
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

    /// Where the menu of the active editor goes, or nothing if the settings
    /// turn it off.
    fn text_menu_place(&self, cx: &App) -> Option<Result<Point<Pixels>, ()>> {
        let editor = self.tabs.get(self.active)?.editor()?;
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
                let editor = self.tabs[self.active].editor().unwrap().clone();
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
        if let Some(editor) = self.tabs.get(self.active).and_then(Tab::editor) {
            w.focus(&editor.focus_handle(cx), cx);
            #[cfg(feature = "smoke")]
            if smoke::keeps_menu("editor", at) {
                return;
            }
            self.editor_menu(false, cx).show(at, w, cx);
        }
    }

    /// Whether a list has the keyboard.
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
            let shown = repositories.at.unwrap_or(self.shown_repository());
            let all = self.all_repositories();
            let at = all.iter().position(|repo| repo.id == shown);
            return Some((Rows::Own(repositories.scroll.clone()), at));
        }
        self.selected_line(w)
            .map(|(scroll, count, at)| (Rows::Even(scroll, count), at))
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
