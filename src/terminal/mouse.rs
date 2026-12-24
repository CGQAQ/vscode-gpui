//! Selecting with the mouse, and what its other buttons do.
use super::{
    buffer::{Line, Spot},
    options::RightClick,
    *,
};
use gpui::{MouseUpEvent, canvas, point};
use std::time::{Duration, Instant};

/// What a click selects, and what the selection grows by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Unit {
    #[default]
    Letter,
    Word,
    Line,
}

#[derive(Default)]
pub(super) struct Mouse {
    /// The letter, word or line where the selection began. It stays there for
    /// a click with Shift.
    from: Option<Range<Spot>>,
    unit: Unit,
    /// The selection is a rectangle.
    block: bool,
    held: bool,
    pressed: Option<Instant>,
    /// Lines to scroll while the mouse is above or below the terminal.
    pull: i64,
    at: Point<Pixels>,
    pulling: Option<gpui::Task<()>>,
}

impl Mouse {
    pub fn forget(&mut self) {
        *self = Self::default();
    }
}

/// A click with Alt that is shorter than this moves the cursor.
const CLICK: Duration = Duration::from_millis(500);

/// How far to scroll, by the distance from the edge in pixels.
fn pull(y: f32, height: f32) -> i64 {
    let past = if y < 0. { y } else { (y - height).max(0.) };
    if past == 0. {
        return 0;
    }
    let part = past.clamp(-50., 50.) / 50.;
    part.signum() as i64 + (part * 14.).round() as i64
}

/// The arrow keys that bring the cursor to a cell.
fn steps(
    (row, col): Position,
    to: Position,
    cols: u16,
    full_screen: bool,
    application_cursor: bool,
) -> String {
    let arrow = |letter: char, times: i64| {
        let kind = if application_cursor { 'O' } else { '[' };
        format!("\x1b{kind}{letter}").repeat(times.unsigned_abs() as usize)
    };
    let sideways = |cells: i64| arrow(if cells < 0 { 'D' } else { 'C' }, cells);
    let (row, col) = (i64::from(row), i64::from(col));
    let (to_row, to_col) = (i64::from(to.0), i64::from(to.1));
    if full_screen {
        // Up and down would walk through the history of a shell.
        let rows = to_row - row;
        return arrow(if rows < 0 { 'A' } else { 'B' }, rows) + &sideways(to_col - col);
    }
    sideways((to_row - row) * i64::from(cols) + to_col - col)
}

impl Terminal {
    pub(super) fn selecting(&self) -> bool {
        self.mouse.held
    }

    /// The cell under the mouse. A selection goes from edge to edge instead.
    fn cell_at(&self, point: Point<Pixels>) -> Position {
        let local = point - self.bounds.origin;
        let size = self.size();
        let row = ((local.y / self.look.cell.height) as u16).min(size.rows - 1);
        let col = ((local.x / self.look.cell.width) as u16).min(size.cols - 1);
        (row, col)
    }

    fn unit_at(&self, point: Point<Pixels>, unit: Unit) -> Range<Spot> {
        let (row, col) = self.cell_at(point);
        let mut buffer = self.buffer();
        let line = buffer.view() + Line::from(row);
        let word = match unit {
            Unit::Letter => None,
            Unit::Word => buffer.word((line, col), &self.options.separators),
            Unit::Line => Some(buffer.whole_line(line)),
        };
        drop(buffer);
        word.unwrap_or_else(|| {
            let at = self.spot(point);
            at..at
        })
    }

    pub(super) fn press(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_suggestions(cx);
        if self.activate_link(event, cx) {
            return;
        }
        self.hover_links(None, cx);
        window.focus(&self.focus, cx);
        self.mouse.held = true;
        self.mouse.pressed = Some(Instant::now());
        if event.modifiers.shift && self.mouse.from.is_some() {
            return self.extend(event.position, cx);
        }
        self.mouse.unit = match event.click_count {
            0 | 1 => Unit::Letter,
            2 => Unit::Word,
            _ => Unit::Line,
        };
        self.mouse.block = event.modifiers.alt
            && self.mouse.unit == Unit::Letter
            && !self.options.option_selects_lines;
        self.mouse.from = Some(self.unit_at(event.position, self.mouse.unit));
        self.extend(event.position, cx);
    }

    fn extend(&mut self, point: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(from) = self.mouse.from.clone() else {
            return;
        };
        let to = self.unit_at(point, self.mouse.unit);
        let mut buffer = self.buffer();
        if self.mouse.block {
            buffer.select_block(from.start, to.start);
        } else {
            buffer.select(from.start.min(to.start)..from.end.max(to.end));
        }
        drop(buffer);
        cx.notify();
    }

    pub(super) fn drag(&mut self, point: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.mouse.held {
            return;
        }
        self.mouse.at = point;
        let top = point.y - self.place.origin.y;
        self.mouse.pull = pull(f32::from(top), f32::from(self.place.size.height));
        self.extend(point, cx);
        if self.mouse.pull == 0 {
            self.mouse.pulling = None;
        } else if self.mouse.pulling.is_none() {
            self.mouse.pulling = Some(cx.spawn(async move |this, cx| {
                loop {
                    let timer = cx.background_executor().timer(Duration::from_millis(50));
                    timer.await;
                    let going = this.update(cx, |this, cx| {
                        let lines = this.mouse.pull;
                        if this.mouse.held && !this.full_screen() {
                            this.scroll_by(lines, cx);
                            this.extend(this.mouse.at, cx);
                        }
                        this.mouse.held
                    });
                    if !matches!(going, Ok(true)) {
                        return;
                    }
                }
            }));
        }
    }

    pub(super) fn release(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.mouse.held) {
            return;
        }
        self.mouse.pulling = None;
        let quick = self
            .mouse
            .pressed
            .take()
            .is_some_and(|at| at.elapsed() < CLICK);
        let text = self.selected_text();
        let small = text.as_ref().is_none_or(|text| text.chars().count() <= 1);
        if quick && small && event.modifiers.alt && self.options.alt_click_moves {
            self.move_cursor(event.position, cx);
        } else if self.options.copy_on_selection {
            self.copy_selection(cx);
        }
    }

    fn move_cursor(&mut self, point: Point<Pixels>, cx: &mut Context<Self>) {
        let to = self.cell_at(point);
        let buffer = self.buffer();
        let screen = buffer.screen();
        if screen.scrollback() > 0 {
            return;
        }
        let keys = steps(
            screen.cursor_position(),
            to,
            screen.size().1,
            screen.alternate_screen(),
            screen.application_cursor(),
        );
        drop(buffer);
        if keys.is_empty() {
            self.clear_selection(cx);
        } else {
            self.send(keys, cx);
        }
    }

    pub(super) fn middle_click(
        &mut self,
        _: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let clipboard = self.options.middle_click_pastes;
        if clipboard {
            self.paste_clipboard(window, cx);
        }
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if !clipboard {
            self.paste_primary(window, cx);
        }
    }

    pub(super) fn right_click(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        self.dismiss_suggestions(cx);
        let menu = Wish::Menu(event.position);
        if event.modifiers.shift {
            return cx.emit(menu);
        }
        match self.options.right_click {
            RightClick::CopyPaste if self.has_selection() => {
                self.copy_selection(cx);
                self.clear_selection(cx);
            }
            RightClick::CopyPaste | RightClick::Paste => self.paste_clipboard(window, cx),
            RightClick::SelectWord => {
                self.select_word(event.position, cx);
                cx.emit(menu);
            }
            RightClick::Menu => cx.emit(menu),
            RightClick::Nothing => {}
        }
    }

    /// The Menu key opens the menu at the cursor.
    pub fn show_menu(&mut self, cx: &mut Context<Self>) {
        self.dismiss_suggestions(cx);
        let (row, col) = self.buffer().screen().cursor_position();
        let cell = self.look.cell;
        let local = point(
            cell.width * f32::from(col),
            cell.height * (f32::from(row) + 1.),
        );
        cx.emit(Wish::Menu(self.bounds.origin + local));
    }

    /// The menu is about the word, unless the click was in the selection.
    fn select_word(&mut self, point: Point<Pixels>, cx: &mut Context<Self>) {
        let (row, col) = self.cell_at(point);
        if self.buffer().picked().contains(row, col) {
            return;
        }
        let word = self.unit_at(point, Unit::Word);
        let mut buffer = self.buffer();
        if buffer.text(word.clone()).trim().is_empty() {
            return;
        }
        buffer.select(word.clone());
        drop(buffer);
        self.mouse.from = Some(word);
        if self.options.copy_on_selection {
            self.copy_selection(cx);
        }
        cx.notify();
    }

    /// The mouse can leave the terminal while its button is down.
    pub(super) fn follow_mouse(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let this = cx.weak_entity();
        self.mouse.held.then(|| {
            let paint = move |_, (), window: &mut Window, _: &mut App| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    // A move without the button is no part of it.
                    if phase.capture() && event.pressed_button == Some(MouseButton::Left) {
                        let _ = this.update(cx, |this, cx| this.drag(event.position, cx));
                    }
                });
            };
            canvas(|_, _, _| {}, paint).absolute().size_0()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolls_faster_farther_from_the_edge() {
        assert_eq!(pull(0., 100.), 0);
        assert_eq!(pull(100., 100.), 0);
        assert_eq!(pull(101., 100.), 1);
        assert_eq!(pull(125., 100.), 8);
        assert_eq!(pull(900., 100.), 15);
        assert_eq!(pull(-1., 100.), -1);
        assert_eq!(pull(-900., 100.), -15);
    }

    #[test]
    fn arrow_keys_lead_to_the_cell_that_was_clicked() {
        let (left, right) = ("\x1b[D", "\x1b[C");
        assert_eq!(steps((1, 4), (1, 6), 10, false, false), right.repeat(2));
        assert_eq!(steps((1, 4), (1, 1), 10, false, false), left.repeat(3));
        assert_eq!(steps((1, 4), (1, 4), 10, false, false), "");
        assert_eq!(steps((1, 4), (0, 9), 10, false, false), left.repeat(5));
        assert_eq!(steps((1, 4), (2, 0), 10, false, false), right.repeat(6));
        assert_eq!(steps((1, 4), (3, 3), 10, true, true), "\x1bOB\x1bOB\x1bOD");
        assert_eq!(steps((1, 4), (0, 4), 10, true, false), "\x1b[A");
    }
}
