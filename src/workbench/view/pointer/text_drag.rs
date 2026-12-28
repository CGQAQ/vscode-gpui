//! Selected text that is dragged to another editor, also in another window of
//! the app. The mouse belongs to the window where the drag began, so all other
//! editors only hear of it from here.
use super::*;
use gpui::{AnyWindowHandle, Hitbox};
use std::rc::Weak;

mod drop;
mod screen;
use screen::Under;
#[cfg(feature = "smoke")]
pub(in crate::workbench) use screen::place_in;

/// How near to its upper or lower edge an editor scrolls.
const EDGE: f32 = 24.;

/// An editor on the screen. The frame that drew it keeps this.
pub(super) struct Shown {
    editor: WeakEntity<EditorState>,
    app: WeakEntity<Workbench>,
    window: AnyWindowHandle,
    pub area: Hitbox,
    drags: bool,
    stops: Option<usize>,
}

/// Where the mouse is with the text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Place {
    /// In the editor that the text is from.
    #[default]
    Own,
    /// In another one, which takes it.
    Other,
    /// In another one, which can't be edited.
    Refused,
    /// Beside all editors.
    Beside,
}

impl Place {
    /// Whether the mouse has left the first editor for another one.
    pub fn is_other(self) -> bool {
        matches!(self, Self::Other | Self::Refused)
    }
}

/// The other editor under the mouse.
struct Over {
    editor: WeakEntity<EditorState>,
    app: WeakEntity<Workbench>,
    window: AnyWindowHandle,
    /// Where the mouse is in its window.
    at: Point<Pixels>,
    /// Where the text would go.
    to: Option<usize>,
    /// Text of other programs scrolls by the time that has passed.
    #[cfg(any(windows, target_os = "macos"))]
    since: Instant,
}

thread_local! {
    static SHOWN: RefCell<Vec<Weak<Shown>>> = RefCell::default();
    static OVER: RefCell<Option<Over>> = RefCell::default();
}

/// Note an editor that is being drawn.
pub(super) fn show(
    editor: &Entity<EditorState>,
    app: WeakEntity<Workbench>,
    area: Hitbox,
    mouse: Mouse,
    w: &Window,
) -> Rc<Shown> {
    let shown = Rc::new(Shown {
        editor: editor.downgrade(),
        app,
        window: w.window_handle(),
        area,
        drags: mouse.drags,
        stops: mouse.stops,
    });
    SHOWN.with_borrow_mut(|all| {
        all.retain(|one| one.strong_count() > 0);
        all.push(Rc::downgrade(&shown));
    });
    shown
}

/// The workbench of an editor on the screen.
fn app_of(editor: &Entity<EditorState>) -> Option<WeakEntity<Workbench>> {
    SHOWN.with_borrow(|all| {
        let mut all = all.iter().filter_map(Weak::upgrade);
        all.find(|shown| shown.editor == *editor)
            .map(|shown| shown.app.clone())
    })
}

/// The editor at a place of a window.
fn shown_at(at: Point<Pixels>, w: &Window) -> Option<Rc<Shown>> {
    let window = w.window_handle();
    SHOWN.with_borrow(|all| {
        // One that lies over another is drawn later.
        let mut all = all.iter().rev().filter_map(Weak::upgrade);
        all.find(|shown| shown.window == window && shown.area.is_hovered_at(at, w))
    })
}

/// How far to scroll in 32 milliseconds, from the distance to both edges.
fn pull(above: f32, below: f32) -> f32 {
    let near = |distance: f32| (EDGE - distance).clamp(0., EDGE) / 2.;
    near(below) - near(above)
}

/// Find where text of `source` would go from this place of the window.
pub(super) fn seek(
    source: &Entity<EditorState>,
    range: &Range<usize>,
    copies: bool,
    at: Point<Pixels>,
    w: &mut Window,
    cx: &mut App,
) -> Place {
    let (found, at) = match screen::under(at, w, cx) {
        Under::Here => (shown_at(at, w), at),
        Under::There(window, at) => {
            let found = window.update(cx, |_, w, _| shown_at(at, w));
            (found.ok().flatten(), at)
        }
        Under::Nothing => (None, at),
    };
    let Some(found) = found else {
        clear(cx);
        return Place::Beside;
    };
    let Some(editor) = found.editor.upgrade().filter(|editor| editor != source) else {
        clear(cx);
        return Place::Own;
    };
    let app = found.app.upgrade();
    let app = app.filter(|app| found.drags && app.read(cx).takes_dragged(&editor, cx));
    let Some(app) = app else {
        clear(cx);
        return Place::Refused;
    };
    let state = editor.read(cx);
    let to = stops::nearest(state.text(), place(state, at), found.stops);
    let same = app.read(cx).shares_text(source, &editor);
    let to = Some(to).filter(|to| !same || takes(range, *to, copies));
    go_over(&found, &editor, at, to, cx);
    Place::Other
}

fn go_over(
    found: &Shown,
    editor: &Entity<EditorState>,
    at: Point<Pixels>,
    to: Option<usize>,
    cx: &mut App,
) {
    let next = Over {
        editor: editor.downgrade(),
        app: found.app.clone(),
        window: found.window,
        at,
        to,
        #[cfg(any(windows, target_os = "macos"))]
        since: Instant::now(),
    };
    let old = OVER.replace(Some(next));
    let stays = old
        .as_ref()
        .is_some_and(|old| old.editor.entity_id() == editor.entity_id());
    if !stays || old.as_ref().is_some_and(|old| old.to != to) {
        repaint(editor, cx);
    }
    if let Some(old) = old.filter(|_| !stays) {
        old.repaint(cx);
    }
}

/// Text of another program is at this place. Returns whether an editor takes
/// it. The system asks again and again, also while the mouse rests.
#[cfg(any(windows, target_os = "macos"))]
pub(in crate::workbench) fn hover(at: Point<Pixels>, w: &mut Window, cx: &mut App) -> bool {
    let found = shown_at(at, w).and_then(|found| {
        let editor = found.editor.upgrade()?;
        let app = found.app.upgrade()?;
        (app.read(cx).takes_texts(&editor, cx)).then_some((found, editor))
    });
    let Some((found, editor)) = found else {
        clear(cx);
        return false;
    };
    let since = OVER.with_borrow(|over| {
        let over = over.as_ref()?;
        (over.editor.entity_id() == editor.entity_id()).then(|| over.since.elapsed())
    });
    if let Some(since) = since {
        scroll(since.as_secs_f32().min(0.1), cx);
    }
    let state = editor.read(cx);
    let to = stops::nearest(state.text(), place(state, at), found.stops);
    go_over(&found, &editor, at, Some(to), cx);
    true
}

/// Another program lets go of text where it was last.
#[cfg(any(windows, target_os = "macos"))]
pub(in crate::workbench) fn settle(texts: system_drag::Texts, cx: &mut App) -> bool {
    let Some(over) = OVER.take() else {
        return false;
    };
    over.repaint(cx);
    drop::take(texts, over, cx)
}

impl Over {
    fn repaint(&self, cx: &mut App) {
        if let Some(editor) = self.editor.upgrade() {
            repaint(&editor, cx);
        }
    }
}

/// The text is no longer over another editor.
pub(in crate::workbench) fn clear(cx: &mut App) {
    if let Some(over) = OVER.take() {
        over.repaint(cx);
    }
}

/// Where dragged text would go in this editor.
pub(in crate::workbench) fn target_in(editor: &Entity<EditorState>) -> Option<usize> {
    OVER.with_borrow(|over| {
        let over = over.as_ref()?;
        (over.editor.entity_id() == editor.entity_id())
            .then_some(over.to)
            .flatten()
    })
}

/// Scroll the other editor while the mouse is near its upper or lower edge.
pub(super) fn scroll(time: f32, cx: &mut App) {
    let over = OVER.with_borrow(|over| {
        let over = over.as_ref()?;
        Some((over.editor.upgrade()?, over.at))
    });
    let Some((editor, at)) = over else {
        return;
    };
    let view = editor.read(cx).input_bounds();
    let by = pull((at.y - view.top()).into(), (view.bottom() - at.y).into());
    if by != 0. {
        let by = by * (time / 0.032);
        editor.update(cx, |state, cx| state.scroll_by_y_f64(-f64::from(by), cx));
    }
}

/// Let the text go where the mouse is.
pub(super) fn release(
    source: &Entity<EditorState>,
    range: Range<usize>,
    copies: bool,
    cx: &mut App,
) {
    let Some(over) = OVER.take() else {
        return;
    };
    over.repaint(cx);
    let (Some(to), Some(editor)) = (over.to, over.editor.upgrade()) else {
        return;
    };
    let Some(from) = app_of(source) else {
        return;
    };
    drop::deliver(source, range, copies, from, &editor, to, over, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_editor_scrolls_near_its_edges_only() {
        assert_eq!(pull(300., 300.), 0.);
        assert_eq!(pull(24., 300.), 0.);
        assert_eq!(pull(0., 300.), -12.);
        assert_eq!(pull(300., 4.), 10.);
        // A place behind the edge scrolls no faster.
        assert_eq!(pull(300., -50.), 12.);
        // Both edges of a cell with one line are near.
        assert_eq!(pull(10., 10.), 0.);
    }
}
