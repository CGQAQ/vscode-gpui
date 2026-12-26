//! How the cursor looks: as the settings say, unless the program in the
//! terminal asks for something else.
use super::{Position, Terminal};
use gpui::{Context, Task, Window};
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shape {
    Block,
    Line,
    Underline,
    Outline,
    Hidden,
}

impl Shape {
    fn named(name: &Value) -> Option<Self> {
        Some(match name.as_str()? {
            "block" => Self::Block,
            "line" => Self::Line,
            "underline" => Self::Underline,
            "outline" => Self::Outline,
            "none" => Self::Hidden,
            _ => return None,
        })
    }
}

/// What a program asked for with `CSI Ps SP q`.
pub(super) type Wanted = Option<(Shape, bool)>;

pub(super) fn wanted(number: u16) -> Wanted {
    let shape = match number {
        1 | 2 => Shape::Block,
        3 | 4 => Shape::Underline,
        5 | 6 => Shape::Line,
        _ => return None,
    };
    Some((shape, number % 2 == 1))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Style {
    shape: Shape,
    /// While something else has the keyboard.
    inactive: Shape,
    pub width: f32,
    blinks: bool,
}

impl Style {
    pub fn read(get: impl Fn(&str) -> Value) -> Self {
        let shape = Shape::named(&get("cursorStyle"));
        let shape = shape.filter(|shape| !matches!(shape, Shape::Outline | Shape::Hidden));
        Self {
            shape: shape.unwrap_or(Shape::Block),
            inactive: Shape::named(&get("cursorStyleInactive")).unwrap_or(Shape::Outline),
            width: get("cursorWidth").as_f64().unwrap_or(1.).clamp(1., 50.) as f32,
            blinks: get("cursorBlinking") == true,
        }
    }

    /// The shape now, and whether it blinks.
    pub fn now(&self, wanted: Wanted, focused: bool) -> (Shape, bool) {
        if focused {
            wanted.unwrap_or((self.shape, self.blinks))
        } else {
            (self.inactive, false)
        }
    }
}

const BLINK: Duration = Duration::from_millis(600);

/// The cursor is hidden half of the time, but never right after it moved.
#[derive(Default)]
pub(super) struct Blink {
    at: Option<Position>,
    hidden: bool,
    task: Option<Task<()>>,
}

impl Blink {
    /// Called for every frame, with the place of a cursor that blinks.
    fn follow(&mut self, at: Option<Position>, cx: &mut Context<Terminal>) {
        if at == self.at && (at.is_none() || self.task.is_some()) {
            return;
        }
        *self = Self {
            at,
            hidden: false,
            task: at.map(|_| {
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(BLINK).await;
                        let turned = this.update(cx, |this, cx| {
                            this.blink.hidden = !this.blink.hidden;
                            cx.notify();
                        });
                        if turned.is_err() {
                            return;
                        }
                    }
                })
            }),
        };
    }

    /// Show it for a full turn.
    pub fn restart(&mut self) {
        *self = Self::default();
    }
}

impl Terminal {
    #[cfg(feature = "smoke")]
    pub fn blinked(&self) -> bool {
        self.blink.hidden
    }

    /// Where the cursor is drawn now, and how.
    pub(super) fn cursor(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<(Position, Shape)> {
        // The window of the desktop checks is never in front.
        let front = window.is_window_active() || cfg!(feature = "smoke");
        let focused = front && self.focus.is_focused(window);
        let buffer = self.session.parser.lock().unwrap();
        let (screen, wanted) = (buffer.screen(), buffer.callbacks().cursor);
        let (rows, cols) = screen.size();
        let guessed = buffer.guessed_cursor();
        let (row, col) = guessed.unwrap_or(screen.cursor_position());
        let line = usize::from(row) + screen.scrollback();
        let shown = !screen.hide_cursor() && line < usize::from(rows);
        let col = col.min(cols - 1);
        let half = screen.cell(line as u16, col);
        let col = col - u16::from(half.is_some_and(vt100::Cell::is_wide_continuation));
        drop(buffer);
        let at = shown.then_some((line as u16, col));
        let (shape, blinks) = self.look.cursor.now(wanted, focused);
        self.blink.follow(at.filter(|_| blinks), cx);
        at.filter(|_| !self.blink.hidden).map(|at| (at, shape))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn style(settings: Value) -> Style {
        Style::read(|key| settings[key].clone())
    }

    #[test]
    fn programs_change_the_cursor_that_has_the_keyboard() {
        let plain = style(json!({}));
        assert_eq!(plain.now(None, true), (Shape::Block, false));
        assert_eq!(plain.now(None, false), (Shape::Outline, false));
        let own = style(
            json!({ "cursorStyle": "line", "cursorStyleInactive": "none",
            "cursorWidth": 3, "cursorBlinking": true }),
        );
        assert_eq!(own.now(None, true), (Shape::Line, true));
        assert_eq!(own.now(None, false), (Shape::Hidden, false));
        assert_eq!(own.width, 3.);
        assert_eq!(own.now(wanted(4), true), (Shape::Underline, false));
        assert_eq!(own.now(wanted(1), true), (Shape::Block, true));
        assert_eq!(own.now(wanted(5), false), (Shape::Hidden, false));
        assert_eq!(wanted(0), None);
        assert_eq!(wanted(9), None);
    }

    #[test]
    fn wrong_values_count_as_the_defaults() {
        let wrong = json!({ "cursorStyle": "outline", "cursorStyleInactive": "bar",
            "cursorWidth": "2", "cursorBlinking": 1 });
        assert_eq!(style(wrong), style(json!({})));
        assert_eq!(style(json!({ "cursorWidth": -4 })).width, 1.);
    }
}
