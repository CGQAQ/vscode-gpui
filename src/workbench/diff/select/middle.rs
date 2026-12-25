//! The middle button in a text that is only to be read. As the settings say, it
//! selects columns, follows links or scrolls.
use super::*;
use crate::workbench::{
    Tab,
    view::pointer::{Middle, speed},
};
use gpui::{CursorStyle, KeyDownEvent, MouseButton, MouseDownEvent, Window, fill, rgba, size};

/// The time between two steps of the text.
const STEP: Duration = Duration::from_millis(16);

/// The text scrolls towards the mouse.
#[derive(Clone, Copy)]
pub(super) struct Pull {
    start: Point<Pixels>,
    at: Point<Pixels>,
    /// Whether the mouse went far enough, so that its release is the end.
    moved: bool,
}

/// Where the middle button went down.
pub(in crate::workbench::diff) struct Place {
    pub side: Side,
    /// The place for a cursor.
    pub at: usize,
    /// The start of the letter there.
    pub letter: Option<usize>,
}

impl Workbench {
    pub(in crate::workbench::diff) fn press_middle(
        &mut self,
        version: u64,
        place: Place,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Place { side, at, letter } = place;
        let Some(diff) = self.comparison(version) else {
            return;
        };
        let Some(doc) = diff.text(side) else { return };
        let editor = doc.editor.clone();
        let links = self.links_of(doc);
        let has_link = letter.is_some_and(|at| links.iter().any(|link| link.contains(&at)));
        match self.compared_mouse(diff).middle(has_link, cx) {
            Some(Middle::Scroll) => {
                diff.state.select.pull.set(Some(Pull {
                    start: event.position,
                    at: event.position,
                    moved: false,
                }));
                self.follow_pull(version, cx);
            }
            Some(Middle::Follow) => {
                diff.set_cursor(side, at, cx);
                let opens = letter.is_some_and(|at| self.open_link_at(&editor, at, false, w, cx));
                if !opens {
                    self.go_to_name(at, false, cx);
                }
            }
            Some(_) => {
                let whole = (false, Click::Columns);
                diff.start_selecting((side, at), event, whole, "", cx);
            }
            None => diff.set_cursor(side, at, cx),
        }
        cx.notify();
    }

    /// What the settings say about the mouse in a comparison.
    pub(in crate::workbench::diff) fn compared_mouse(
        &self,
        diff: &DiffEditor,
    ) -> crate::workbench::view::pointer::Mouse {
        let (path, language) = self.comparison_language(&diff.modified);
        let tab = diff.state.options.get().tab;
        self.settings.mouse(path.as_deref(), language, tab)
    }

    /// Scroll until the button is up, or until the next click if the mouse has
    /// not moved.
    fn follow_pull(&self, version: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let before = Instant::now();
                cx.background_executor().timer(STEP).await;
                let goes_on = this.update(cx, |app, cx| {
                    let front = app.tabs.get(app.front_index());
                    let mut shown = front.into_iter().flat_map(Tab::comparisons);
                    let Some(diff) = shown.find(|diff| diff.version == version) else {
                        return false;
                    };
                    let state = diff.state.clone();
                    let Some(mut pull) = state.select.pull.get() else {
                        return false;
                    };
                    let by = speed(pull.at - pull.start);
                    if by != Point::default() {
                        pull.moved = true;
                        state.select.pull.set(Some(pull));
                        // The speed is the distance for 32 milliseconds.
                        let by = by * (before.elapsed().as_secs_f32() / 0.032);
                        app.scroll_comparison(version, by.y.into());
                        // The next frame knows how far this can go.
                        let x = state.horizontal.get() + by.x;
                        state.horizontal.set(x.max(px(0.)));
                        cx.notify();
                    }
                    true
                });
                if !matches!(goes_on, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
}

impl Selecting {
    /// Whether the text scrolls towards the mouse.
    pub fn pulls(&self) -> bool {
        self.pull.get().is_some()
    }

    fn end_pull(&self, owner: &gpui::WeakEntity<Workbench>, cx: &mut App) {
        if self.pull.take().is_some() {
            let _ = owner.update(cx, |_, cx| cx.notify());
        }
    }
}

/// Watch the mouse while it scrolls the text, and show where that began.
pub(super) fn watch(state: &Rc<State>, owner: gpui::WeakEntity<Workbench>, w: &mut Window) {
    let (last, mine) = (state.clone(), owner.clone());
    w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
        if phase.capture() && last.select.pulls() {
            last.select.end_pull(&mine, cx);
            if event.button == MouseButton::Middle {
                w.prevent_default();
                cx.stop_propagation();
            }
        }
    });
    let last = state.clone();
    w.on_mouse_event(move |event: &MouseMoveEvent, phase, _, _| {
        if phase.capture()
            && let Some(pull) = last.select.pull.get()
        {
            let at = event.position;
            last.select.pull.set(Some(Pull { at, ..pull }));
        }
    });
    let (last, mine) = (state.clone(), owner.clone());
    w.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase.capture() && last.select.pull.get().is_some_and(|pull| pull.moved) {
            last.select.end_pull(&mine, cx);
        }
    });
    let last = state.clone();
    w.on_key_event(move |_: &KeyDownEvent, phase, _, cx| {
        if phase.capture() {
            last.select.end_pull(&owner, cx);
        }
    });
}

/// A dot where the button went down.
pub(super) fn paint(state: &State, w: &mut Window, cx: &App) {
    let Some(pull) = state.select.pull.get() else {
        return;
    };
    w.set_window_cursor_style(CursorStyle::ResizeUpDown);
    let colors = theme::palette(cx);
    for (radius, color) in [(3.5, colors.editor), (2.5, colors.editor_text)] {
        let radius = px(radius);
        let corner = pull.start - point(radius, radius);
        let bounds = Bounds::new(corner, size(radius * 2., radius * 2.));
        w.paint_quad(fill(bounds, rgba(color << 8 | 0x80)).corner_radii(radius));
    }
}
