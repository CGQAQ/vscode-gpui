//! How editors, lists and terminals scroll: the wheel, animation, and the
//! space around the text and the cursor.
use super::*;
use gpui::{
    App, EntityId, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseUpEvent,
    ParentElement, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, Styled, WeakEntity,
    canvas, div, point, px,
};
use gpui_kit::base::{ScrollbarHandle, input::EditorScrollbarContext};
use gpui_kit::component::input::{RopeExt, WrappingIndent};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Instant,
};
mod bars;
pub(super) use bars::slider;
mod follow;
mod glide;
mod preferences;
pub(super) use bars::over;
pub(super) use preferences::preferences;

const DURATION: f32 = 0.125;

/// What the wheel does in one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Wheel {
    factor: f32,
    /// Another factor while Alt is held.
    fast: f32,
    /// Leave out the smaller of two directions.
    one_axis: bool,
    smooth: bool,
    /// Whether a trackpad goes on after the fingers.
    glides: bool,
}

impl Default for Wheel {
    fn default() -> Self {
        Self {
            factor: 1.,
            fast: 5.,
            one_axis: false,
            smooth: false,
            glides: false,
        }
    }
}

impl Wheel {
    /// A list of comparisons always scrolls in steps, whatever other lists do.
    pub(super) fn in_steps() -> Self {
        Self {
            smooth: true,
            ..Self::default()
        }
    }

    pub(super) fn is_smooth(self, cx: &App) -> bool {
        self.smooth && !cx.reduce_motion()
    }

    /// How to change the distance across and down, if at all.
    fn scale(self, event: &ScrollEvent) -> Option<Point<f32>> {
        let by = self.factor * if event.modifiers.alt { self.fast } else { 1. };
        let delta = event.delta.pixel_delta(px(1.));
        let (across, down) = (f32::from(delta.x).abs(), f32::from(delta.y).abs());
        let mut scale = point(by, by);
        if self.one_axis && across > 0. && down > 0. {
            if down >= across {
                scale.x = 0.;
            } else {
                scale.y = 0.;
            }
        }
        (scale != point(1., 1.)).then_some(scale)
    }
}

fn scaled(delta: ScrollDelta, by: Point<f32>) -> ScrollDelta {
    match delta {
        ScrollDelta::Pixels(d) => ScrollDelta::Pixels(point(d.x * by.x, d.y * by.y)),
        ScrollDelta::Lines(d) => ScrollDelta::Lines(point(d.x * by.x, d.y * by.y)),
    }
}

/// How much of a movement is done after some time. It slows down at the end.
pub(super) fn progress(since: Instant) -> f32 {
    let time = (since.elapsed().as_secs_f32() / DURATION).min(1.);
    1. - (1. - time).powi(3)
}

/// A turn of the wheel that is spread over several frames.
struct Turn {
    event: ScrollEvent,
    lines: Point<f32>,
    done: f32,
    since: Instant,
}

/// An editor on its way to another place.
struct Reach {
    editor: WeakEntity<EditorState>,
    from: Point<f64>,
    to: Point<f64>,
    /// Where the last frame left it.
    last: f64,
    since: Instant,
    /// A command has just begun it.
    fresh: bool,
}

impl Reach {
    /// Whether nothing else has scrolled the editor since the last frame.
    fn is_on_its_way(&self, now: f64) -> bool {
        (now - self.last).abs() <= 1.
    }
}

#[derive(Default)]
struct State {
    /// What applies to the event that is being handled.
    wheel: Cell<Wheel>,
    replaying: Cell<bool>,
    turn: RefCell<Option<Turn>>,
    glide: glide::Store,
    reach: RefCell<Option<Reach>>,
    /// What editors showed in the last frame of their window.
    seen: RefCell<HashMap<EntityId, follow::Seen>>,
    /// The editor in which the mouse button is down.
    pressed: Cell<Option<EntityId>>,
    /// Editors with lines that are too long for them.
    wide: RefCell<HashSet<EntityId>>,
    /// Editors that show their cursor as soon as they know their size.
    arrivals: RefCell<HashSet<EntityId>>,
    /// Whether editors wrap lines, and whether the next rows are flat.
    wraps: RefCell<HashMap<EntityId, (bool, bool)>>,
    /// The scroll bar of an editor that is narrower than its place.
    apart: RefCell<Option<EditorScrollbarContext>>,
}

/// The scrolling of one window. GPUI scrolls by the distance in an event, so
/// take each event, change its distance and send it again. This works for
/// everything that scrolls, however it is built.
#[derive(Clone, Default)]
pub(super) struct Motion(Rc<State>);

type Act = dyn Fn(&Motion, &ScrollEvent, &mut Window, &mut App);

impl Motion {
    fn listen(&self, act: Rc<Act>) -> impl IntoElement + use<> {
        let motion = self.clone();
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                let (act, motion) = (act.clone(), motion.clone());
                w.on_mouse_event(move |event: &ScrollEvent, phase, w, cx| {
                    if phase.capture() && !motion.0.replaying.get() {
                        act(&motion, event, w, cx);
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// Place this first in the window. `wheel` is for places without an area.
    pub(super) fn start(&self, wheel: Wheel) -> impl IntoElement + use<> {
        let motion = self.clone();
        let begin = canvas(move |_, w, _| motion.begin_frame(w), |_, _, _, _| ());
        let listen = self.listen(Rc::new(move |motion, _, _, _| motion.0.wheel.set(wheel)));
        let listen = listen.into_any_element();
        div()
            .absolute()
            .size_0()
            .child(begin.absolute().size_0())
            .child(listen)
    }

    /// Place this last in the window.
    pub(super) fn finish(&self) -> impl IntoElement + use<> {
        self.listen(Rc::new(Self::turn))
    }

    /// Place this over something that scrolls in its own way.
    pub(super) fn area(&self, wheel: Wheel) -> impl IntoElement + use<> {
        let motion = self.clone();
        canvas(
            |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, area, w, _| {
                w.on_mouse_event(move |_: &ScrollEvent, phase, w, _| {
                    if phase.capture() && area.should_handle_scroll(w) {
                        motion.0.wheel.set(wheel);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn turn(&self, event: &ScrollEvent, w: &mut Window, cx: &mut App) {
        self.0.reach.take();
        self.stop_glide();
        let wheel = self.0.wheel.get();
        let scale = wheel.scale(event);
        // A trackpad sends small steps by itself.
        let smooth = matches!(event.delta, ScrollDelta::Lines(_)) && wheel.is_smooth(cx);
        let mut event = event.clone();
        event.delta = scaled(event.delta, scale.unwrap_or(point(1., 1.)));
        if wheel.glides && !cx.reduce_motion() {
            self.glide(&event, w);
        }
        if scale.is_none() && !smooth {
            return;
        }
        cx.stop_propagation();
        let motion = self.clone();
        if !smooth {
            w.defer(cx, move |w, cx| motion.replay(event, w, cx));
            return;
        }
        let ScrollDelta::Lines(mut lines) = event.delta else {
            return;
        };
        let rest = self.0.turn.take();
        let idle = rest.is_none();
        if let Some(turn) = rest {
            lines += turn.lines * (1. - turn.done);
        }
        self.0.turn.replace(Some(Turn {
            event,
            lines,
            done: 0.,
            since: Instant::now(),
        }));
        if idle {
            w.on_next_frame(move |w, cx| motion.step(w, cx));
        }
    }

    fn step(self, w: &mut Window, cx: &mut App) {
        let Some(mut turn) = self.0.turn.take() else {
            return;
        };
        let done = progress(turn.since);
        let mut event = turn.event.clone();
        event.delta = ScrollDelta::Lines(turn.lines * (done - turn.done));
        turn.done = done;
        if done < 1. {
            self.0.turn.replace(Some(turn));
        }
        self.replay(event, w, cx);
        if done < 1. {
            w.on_next_frame(move |w, cx| self.step(w, cx));
        }
    }

    fn replay(&self, event: ScrollEvent, w: &mut Window, cx: &mut App) {
        self.0.replaying.set(true);
        w.dispatch_event(PlatformInput::Scroll(event), cx);
        self.0.replaying.set(false);
    }

    /// The component has no way to ask for this. A new editor wraps and
    /// indents the next rows like the first.
    fn wrap(
        &self,
        state: &mut EditorState,
        space: Space,
        w: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        let now = (space.wraps, space.flat);
        let before = self.0.wraps.borrow_mut().insert(cx.entity_id(), now);
        let before = before.unwrap_or((true, false));
        if now.0 != before.0 {
            state.set_soft_wrap(now.0, w, cx);
        }
        if now.1 != before.1 {
            let indent = if now.1 {
                WrappingIndent::None
            } else {
                WrappingIndent::Same
            };
            state.set_wrapping_indent(indent, w, cx);
        }
    }

    /// Whether an editor has a line that is longer than its rows.
    pub(super) fn is_wide(&self, editor: &Entity<EditorState>) -> bool {
        self.0.wide.borrow().contains(&editor.entity_id())
    }

    /// What the wheel has begun is over.
    pub(super) fn stop_turn(&self) {
        self.0.turn.take();
    }

    /// Where an editor is scrolling to, as its offset.
    pub(super) fn target(&self, editor: &Entity<EditorState>, now: f64) -> Option<f64> {
        let reach = self.0.reach.borrow();
        let reach = reach.as_ref()?;
        (reach.editor.entity_id() == editor.entity_id() && reach.is_on_its_way(-now))
            .then_some(-reach.to.y)
    }

    /// Scroll an editor to an offset over several frames.
    pub(super) fn reach(&self, editor: &Entity<EditorState>, to: f64, w: &Window, cx: &App) {
        let state = editor.read(cx);
        let across = -f64::from(state.scroll_offset().x);
        let from = point(across, -state.scroll_y_f64());
        self.set_out(editor, from, point(across, -to), w);
        if let Some(reach) = &mut *self.0.reach.borrow_mut() {
            reach.fresh = true;
        }
    }

    /// Both places are distances from the first letter.
    fn set_out(&self, editor: &Entity<EditorState>, from: Point<f64>, to: Point<f64>, w: &Window) {
        let idle = self.0.reach.borrow().is_none();
        self.0.reach.replace(Some(Reach {
            editor: editor.downgrade(),
            from,
            to,
            last: from.y,
            since: Instant::now(),
            fresh: false,
        }));
        if idle {
            let motion = self.clone();
            w.on_next_frame(move |w, cx| motion.approach(w, cx));
        }
    }

    fn approach(self, w: &mut Window, cx: &mut App) {
        let Some(mut reach) = self.0.reach.take() else {
            return;
        };
        let done = f64::from(progress(reach.since));
        let on_way = |from: f64, to: f64| from + (to - from) * done;
        let at = point(
            on_way(reach.from.x, reach.to.x),
            on_way(reach.from.y, reach.to.y),
        );
        let moved = reach.editor.update(cx, |state, cx| {
            let own = reach.is_on_its_way(-state.scroll_y_f64());
            if own {
                follow::put(state, at, cx);
            }
            own
        });
        if moved.unwrap_or(false) && done < 1. {
            reach.last = at.y;
            self.0.reach.replace(Some(reach));
            w.on_next_frame(move |w, cx| self.approach(w, cx));
        }
    }
}

/// The space around the text of an editor, its scroll bars, and what happens
/// to lines that are too long for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Space {
    /// Whether the last line can move up to the top.
    beyond: bool,
    /// Rows to keep between the cursor and the edge.
    around: usize,
    /// The same without room for headers.
    pub(super) lines: usize,
    /// Whether that also applies to clicks.
    pub(super) always: bool,
    pub(super) top: f32,
    pub(super) bottom: f32,
    /// The empty rows after the last line, if something else decides that.
    after: Option<usize>,
    bars: bars::Bars,
    wraps: bool,
    /// Where lines wrap, if not at the edge of the editor.
    pub(super) column: Option<usize>,
    /// The next rows of a line begin at the left edge.
    flat: bool,
}

impl Space {
    /// A choice for one file is stronger than the setting.
    pub(super) fn wrapping(self, choice: Option<bool>) -> Self {
        Self {
            wraps: choice.unwrap_or(self.wraps),
            column: self.column.filter(|_| choice.is_none()),
            ..self
        }
    }

    /// The page around the editor scrolls, and not the editor.
    pub(super) fn as_high_as_the_text(self) -> Self {
        Self {
            beyond: false,
            ..self
        }
    }

    /// The page around a cell of a notebook scrolls, and its box has the space.
    pub(super) fn in_cell(self) -> Self {
        Self {
            top: 0.,
            bottom: 0.,
            bars: self.bars.without_ruler(),
            ..self.as_high_as_the_text()
        }
    }

    pub(super) fn wraps(self) -> bool {
        self.wraps
    }

    /// The list around the text scrolls, and its files have only space.
    pub(super) fn listed(self) -> Self {
        Self {
            beyond: false,
            bars: self.bars.hidden(),
            ..self
        }
    }

    /// For lines beside those of a list, which has the scroll bar. It also has
    /// some empty rows after them.
    pub(super) fn beside(self, wraps: bool, after: usize) -> Self {
        Self {
            around: 0,
            top: 0.,
            after: Some(after),
            bars: self.bars.hidden(),
            wraps,
            column: None,
            flat: false,
            ..self
        }
    }

    pub(super) fn bar_width(self) -> f32 {
        self.bars.width()
    }

    /// The same, unless there never is a bar.
    pub(super) fn edge(self) -> f32 {
        self.bars.edge()
    }

    /// Empty rows after the last line. `wide` says that a line is too long.
    pub(super) fn rows(self, area: f32, line: f32, wide: bool) -> usize {
        if let Some(after) = self.after {
            after
        } else if self.beyond {
            ((area / line) as usize).saturating_sub(1)
        } else {
            // What it was before lines began to wrap doesn't count.
            let bar = if wide && !self.wraps {
                self.bars.reserved()
            } else {
                0.
            };
            ((self.bottom + bar) / line).ceil() as usize
        }
    }
}

/// The row in which an offset is shown, with wrapped and folded lines.
pub(super) fn row(state: &EditorState, offset: usize) -> usize {
    let map = state.display_map();
    if map.wrap_row_count() > 0 {
        map.offset_to_display_row(offset, false)
    } else {
        state.text().offset_to_point(offset).row
    }
}

/// The first row to show so that some rows around another one are visible.
fn first_row(top: f64, height: f64, row: usize, around: usize) -> f64 {
    let around = (around as f64).min((height - 1.) / 2.).max(0.);
    let (row, most) = (row as f64, row as f64 - around);
    let least = (row + 1. + around - height).min(most);
    top.clamp(least.max(0.), most.max(0.))
}

/// Show the row of the cursor. This also works before a new text is laid out.
fn reveal(state: &mut EditorState, around: usize, cx: &mut Context<EditorState>) {
    reveal_row(
        state,
        |top, height, row| first_row(top, height, row, around),
        cx,
    );
}

/// Show the row of the cursor in the middle, unless it is visible.
pub(super) fn center(state: &mut EditorState, cx: &mut Context<EditorState>) {
    center_with(state, 0, cx);
}

/// The same with some rows below it, for a view that is there. True if the
/// text has to move.
fn center_with(state: &mut EditorState, below: usize, cx: &mut Context<EditorState>) -> bool {
    let first = |top, height, row| middle(top, height, row, below);
    reveal_row(state, first, cx)
}

fn middle(top: f64, height: f64, row: usize, below: usize) -> f64 {
    let (row, rows) = (row as f64, (below + 1) as f64);
    if row >= top && row + rows <= top + height {
        top
    } else {
        // What has no room is at the end.
        (row - ((height - rows) / 2.).max(0.)).max(0.)
    }
}

pub(super) fn nearest(state: &mut EditorState, cx: &mut Context<EditorState>) {
    reveal(state, 0, cx);
}

fn reveal_row(
    state: &mut EditorState,
    first: impl Fn(f64, f64, usize) -> f64,
    cx: &mut Context<EditorState>,
) -> bool {
    let Some(line) = state.line_height().filter(|line| *line > px(0.)) else {
        return false;
    };
    let line = f64::from(f32::from(line));
    let height = f64::from(f32::from(state.input_bounds().size.height)) / line;
    let top = -state.scroll_y_f64() / line;
    let next = first(top, height, row(state, state.cursor()));
    if next != top {
        state.set_scroll_y_f64(-next * line, cx);
    }
    next != top
}

/// Place this in front of an editor, in the same container. It runs before
/// the editor is laid out.
pub(super) fn prepare(
    state: &Entity<EditorState>,
    space: Space,
    line: f32,
    width: Option<Pixels>,
    motion: &Motion,
) -> impl IntoElement + use<> {
    let id = state.entity_id();
    let (editor, first) = (state.clone(), motion.clone());
    let (state, motion) = (state.clone(), motion.clone());
    canvas(
        move |bounds, w, cx| {
            let height = f32::from(bounds.size.height) - space.top;
            let wide = first.0.wide.borrow().contains(&id);
            let rows = space.rows(height, line, wide);
            let bars = bars::renderer(&editor, space.bars, width.is_some(), &first);
            editor.update(cx, |state, cx| {
                if let Some(width) = width {
                    word_wrap::column::widen(state, bounds.size.width, width);
                }
                state.set_scroll_beyond_last_line(Some(rows), w, cx);
                state.set_scrollbar_renderer(Some(bars));
                first.wrap(state, space, w, cx);
            });
            w.insert_hitbox(bounds, HitboxBehavior::Normal)
        },
        move |_, area, w, cx| {
            let pressed = &motion.0.pressed;
            if pressed.get() != Some(id) {
                state.update(cx, |state, cx| {
                    state.set_cursor_surrounding_lines(Some(space.around), w, cx)
                });
            }
            let down = motion.clone();
            let editor = state.clone();
            w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                if !phase.capture() || event.button != MouseButton::Left || !area.is_hovered(w) {
                    return;
                }
                if space.always {
                    // The editor itself leaves the text where it is.
                    let editor = editor.clone();
                    w.defer(cx, move |_, cx| {
                        editor.update(cx, |state, cx| reveal(state, space.around, cx))
                    });
                    return;
                }
                // A click must not move the text under the pointer.
                down.0.pressed.set(Some(id));
                editor.update(cx, |state, cx| {
                    state.set_cursor_surrounding_lines(Some(0), w, cx)
                });
            });
            w.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && motion.0.pressed.get() == Some(id) {
                    motion.0.pressed.set(None);
                    cx.notify(id);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// Place this after an editor that is narrower than its place, and has a
/// width for a column. The scroll bar and its marks are at the edge.
pub(super) fn bar(
    state: &Entity<EditorState>,
    space: Space,
    (width, letter): (Pixels, Pixels),
    motion: &Motion,
) -> impl IntoElement + use<> {
    let (state, motion) = (state.clone(), motion.clone());
    canvas(
        move |_, w, cx| {
            let wanted = |column| word_wrap::column::width(state.read(cx), column, letter);
            if space.column.is_some_and(|column| wanted(column) != width) {
                // The numbers beside the text became wider.
                w.on_next_frame(|w, _| w.refresh());
            }
            let context = motion.0.apart.take()?;
            let view = context.viewport_bounds();
            let marks = ruler::quads(&state, &context, cx);
            let mut bar = bars::draw(&context, space.bars, &state.downgrade(), &motion, cx);
            bar.prepaint_as_root(view.origin, view.size.into(), w, cx);
            Some((marks, bar))
        },
        |_, drawn, w, cx| {
            if let Some((marks, mut bar)) = drawn {
                marks.into_iter().for_each(|mark| w.paint_quad(mark));
                bar.paint(w, cx);
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

impl settings::Settings {
    fn wheel(&self, path: Option<&Path>, language: &str, group: &str) -> Wheel {
        let get = |name| self.at(path, &format!("{group}.{name}"), language);
        let number = |name| {
            get(name)
                .as_f64()
                .map_or(0., |value| value.clamp(-100., 100.) as f32)
        };
        let usual = Wheel::default();
        let (factor, fast) = (
            number("mouseWheelScrollSensitivity"),
            number("fastScrollSensitivity"),
        );
        Wheel {
            factor: if factor == 0. { usual.factor } else { factor },
            fast: if fast <= 0. { usual.fast } else { fast },
            one_axis: group == "editor" && get("scrollPredominantAxis") != false,
            smooth: get("smoothScrolling") == true,
            glides: group == "editor" && get("inertialScroll") == true,
        }
    }

    pub(super) fn editor_wheel(&self, path: Option<&Path>, language: &str) -> Wheel {
        self.wheel(path, language, "editor")
    }

    pub(super) fn list_wheel(&self) -> Wheel {
        self.wheel(None, "", "workbench.list")
    }

    pub(super) fn terminal_wheel(&self) -> Wheel {
        self.wheel(None, "", "terminal.integrated")
    }

    pub(super) fn space(&self, path: Option<&Path>, language: &str) -> Space {
        let get = |key| self.at(path, key, language);
        let rows = |key, usual| get(key).as_u64().unwrap_or(usual).min(1000) as usize;
        let pixels = |key| {
            get(key)
                .as_f64()
                .map_or(0., |value| value.trunc().clamp(0., 1000.) as f32)
        };
        // Headers that stay at the top would cover the cursor.
        let sticky = if get("editor.stickyScroll.enabled") == false {
            0
        } else {
            rows("editor.stickyScroll.maxLineCount", 5)
        };
        let lines = rows("editor.cursorSurroundingLines", 0);
        Space {
            beyond: get("editor.scrollBeyondLastLine") != false,
            around: lines.max(sticky),
            lines,
            always: get("editor.cursorSurroundingLinesStyle") == "all",
            top: pixels("editor.padding.top"),
            bottom: pixels("editor.padding.bottom"),
            after: None,
            bars: bars::Bars::new(get),
            wraps: self.wraps(path, language),
            column: self.wrap_column(path, language),
            flat: get("editor.wrappingIndent") == "none",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(across: f32, down: f32, alt: bool) -> ScrollEvent {
        ScrollEvent {
            delta: ScrollDelta::Lines(point(across, down)),
            modifiers: gpui::Modifiers {
                alt,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn wheels_have_a_speed_and_one_direction() {
        let mut settings = settings::Settings::default();
        let wheel = settings.editor_wheel(None, "");
        assert_eq!(wheel.scale(&event(0., -3., false)), None);
        assert_eq!(wheel.scale(&event(0., -3., true)), Some(point(5., 5.)));
        assert_eq!(wheel.scale(&event(1., -3., false)), Some(point(0., 1.)));
        assert_eq!(wheel.scale(&event(-3., 1., true)), Some(point(5., 0.)));
        assert_eq!(settings.list_wheel().scale(&event(1., 3., false)), None);

        settings.user = json!({
            "editor.mouseWheelScrollSensitivity": 0.5, "editor.fastScrollSensitivity": -2,
            "editor.scrollPredominantAxis": false, "workbench.list.mouseWheelScrollSensitivity": 0,
            "workbench.list.fastScrollSensitivity": 3, "terminal.integrated.smoothScrolling": true,
            "[rust]": {"editor.mouseWheelScrollSensitivity": -1}
        });
        let wheel = settings.editor_wheel(None, "");
        assert_eq!(wheel.scale(&event(1., 3., true)), Some(point(2.5, 2.5)));
        let reversed = settings.editor_wheel(None, "rust");
        assert_eq!(reversed.scale(&event(0., 1., false)), Some(point(-1., -1.)));
        let list = settings.list_wheel();
        assert_eq!((list.factor, list.fast, list.smooth), (1., 3., false));
        assert!(settings.terminal_wheel().smooth);
        let ScrollDelta::Lines(lines) = scaled(event(2., -4., false).delta, point(0., 0.5)) else {
            panic!()
        };
        assert_eq!(lines, point(0., -2.));
    }

    #[test]
    fn rows_after_the_last_line_fill_the_editor_or_hold_the_bar() {
        let mut settings = settings::Settings::default();
        let space = settings.space(None, "");
        assert_eq!((space.around, space.always, space.top), (5, false, 0.));
        assert_eq!(space.rows(410., 20., false), 19);
        assert_eq!(space.rows(10., 20., false), 0);
        assert_eq!(space.listed().rows(410., 20., true), 0);
        assert_eq!(space.beside(true, 7).rows(410., 20., true), 7);

        settings.user = json!({
            "editor.scrollBeyondLastLine": false, "editor.stickyScroll.enabled": false,
            "editor.cursorSurroundingLines": 3, "editor.cursorSurroundingLinesStyle": "all",
            "editor.padding.top": 12.7, "editor.padding.bottom": -4
        });
        let space = settings.space(None, "");
        assert_eq!((space.around, space.always, space.top), (3, true, 12.));
        assert_eq!(space.rows(400., 20., false), 0);
        assert_eq!(space.rows(400., 20., true), 1);
        settings.user["editor.padding.bottom"] = json!(30);
        assert_eq!(settings.space(None, "").rows(400., 20., false), 2);
        settings.user["editor.scrollbar.ignoreHorizontalScrollbarInContentHeight"] = json!(true);
        settings.user["editor.padding.bottom"] = json!(0);
        assert_eq!(settings.space(None, "").rows(400., 20., true), 0);
    }

    #[test]
    fn rows_around_the_cursor_come_into_view() {
        assert_eq!(first_row(20., 10., 25, 3), 20.);
        assert_eq!(first_row(20., 10., 21, 3), 18.);
        assert_eq!(first_row(20., 10., 28, 3), 22.);
        assert_eq!(first_row(20., 10., 1, 3), 0.);
        assert_eq!(first_row(20., 9., 30, 50), 26.);
        assert_eq!(first_row(3., 0.5, 7, 2), 7.);
    }

    #[test]
    fn movement_ends_after_its_duration() {
        let now = Instant::now();
        assert!(progress(now) < 0.5);
        let earlier = now.checked_sub(Duration::from_millis(200)).unwrap();
        assert_eq!(progress(earlier), 1.);
        let half = now.checked_sub(Duration::from_millis(60)).unwrap();
        assert!((0.8..1.).contains(&progress(half)));
    }
}
