//! What the mouse does in an editor where VS Code and the component differ:
//! line numbers, selected text to drag, columns, and other keys and buttons.
use super::*;
use cursor_motion::stops;
use editor_commands::edits::Change;
use gpui::{
    App, Bounds, CursorStyle, EntityId, HitboxBehavior, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, WeakEntity, canvas, fill, point,
    rgba, size,
};
use gpui_kit::component::input::{GutterColumn, InputHitArea, RopeExt};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
    time::Instant,
};

mod text_drag;
#[cfg(any(windows, target_os = "macos"))]
pub(in crate::workbench) use text_drag::{clear as forget, hover, settle};
#[cfg(feature = "smoke")]
pub(in crate::workbench) use text_drag::{place_in, target_in};

/// How far the mouse can move before it scrolls.
const REST: f32 = 5.;
/// How far it can move before it drags text.
const SLOP: f32 = 2.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Middle {
    Columns,
    /// Opens a link, and selects columns elsewhere.
    Link,
    /// Does the same as the left button with Ctrl or Cmd.
    Follow,
    Scroll,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Mouse {
    /// Ctrl or Cmd adds a cursor, and Alt follows a link.
    swapped: bool,
    columns: bool,
    drags: bool,
    /// A click on a line number selects the line.
    lines: bool,
    /// A double click beside a bracket or quote selects what is inside.
    blocks: bool,
    middle: Middle,
    /// The middle button pastes what is selected, where the system has that.
    pastes: bool,
    style: Option<CursorStyle>,
    /// The right button opens a menu.
    menu: bool,
    /// Cursors go only to tab stops of this size.
    stops: Option<usize>,
}

impl Mouse {
    /// What the middle button does in a text that is only to be read. Nothing
    /// if it would paste elsewhere.
    pub(in crate::workbench) fn middle(&self, has_link: bool, cx: &App) -> Option<Middle> {
        match self.middle {
            Middle::Link if has_link => Some(Middle::Follow),
            Middle::Follow | Middle::Scroll => Some(self.middle),
            _ if self.pastes && clipboard::selected::exists(cx) => None,
            _ => Some(Middle::Columns),
        }
    }

    pub(in crate::workbench) fn selects_columns(&self) -> bool {
        self.columns
    }
}

impl settings::Settings {
    pub(in crate::workbench) fn mouse(
        &self,
        path: Option<&Path>,
        language: &str,
        tab: usize,
    ) -> Mouse {
        let get = |key| self.at(path, key, language);
        Mouse {
            swapped: self.adds_with_secondary(path, language),
            columns: self.selects_columns(path, language),
            stops: self.tab_stops(path, language, tab),
            drags: get("editor.dragAndDrop") != false,
            lines: get("editor.selectOnLineNumbers") != false,
            blocks: get("editor.doubleClickSelectsBlock") != false,
            middle: match get("editor.mouseMiddleClickAction").as_str() {
                _ if get("editor.scrollOnMiddleClick") == true => Middle::Scroll,
                Some("openLink") => Middle::Link,
                Some("ctrlLeftClick") => Middle::Follow,
                _ => Middle::Columns,
            },
            pastes: get(clipboard::selected::SETTING) != false,
            menu: get("editor.contextmenu") != false,
            style: match get("editor.mouseStyle").as_str() {
                Some("default") => Some(CursorStyle::Arrow),
                Some("copy") => Some(CursorStyle::DragCopy),
                _ => None,
            },
        }
    }
}

enum Gesture {
    /// The component gets these events with another button and other keys.
    Translated {
        button: MouseButton,
        modifiers: Modifiers,
    },
    Lines {
        anchor: Range<usize>,
        /// Selections to keep.
        others: Vec<(Range<usize>, bool)>,
    },
    Text {
        range: Range<usize>,
        start: Point<Pixels>,
        moved: bool,
        /// Where the text would go in this editor.
        to: Option<usize>,
        /// Which editor the mouse is in.
        place: text_drag::Place,
        copies: bool,
        stops: Option<usize>,
    },
    Scroll {
        start: Point<Pixels>,
        moved: bool,
    },
}

struct Held {
    editor: WeakEntity<EditorState>,
    gesture: Gesture,
    /// Where the mouse is.
    at: Point<Pixels>,
    since: Instant,
}

/// What the mouse is doing. There is one for all editors of a window.
#[derive(Clone, Default)]
pub(in crate::workbench) struct Pointer(Rc<State>);

#[derive(Default)]
struct State {
    held: RefCell<Option<Held>>,
    replaying: Cell<bool>,
    columns: RefCell<Columns>,
    /// The component has seen a click here and may be selecting.
    clicked: Cell<Option<EntityId>>,
}

/// Selections that the component made from a box around them.
#[derive(Default)]
enum Columns {
    #[default]
    None,
    /// The button is down in this editor.
    Started(EntityId),
    Made(EntityId, Vec<(Range<usize>, bool)>),
}

type HasLink = Rc<dyn Fn(usize, &App) -> bool>;

/// What the mouse needs to know about the text of an editor.
#[derive(Clone)]
pub(in crate::workbench) struct Text {
    pub owner: WeakEntity<Workbench>,
    pub brackets: Option<Entity<brackets::Brackets>>,
    pub has_link: HasLink,
}

fn repaint(editor: &Entity<EditorState>, cx: &mut App) {
    editor.update(cx, |_, cx| cx.notify());
}

/// A line with its line break.
fn whole_line(editor: &EditorState, line: usize) -> Range<usize> {
    let text = editor.text();
    let end = if line + 1 < text.lines_len() {
        text.line_start_offset(line + 1)
    } else {
        text.len()
    };
    text.line_start_offset(line)..end
}

/// Extends a selection from where it started to a line.
fn lines_to(
    anchor: &Range<usize>,
    anchor_line: usize,
    line: usize,
    whole: Range<usize>,
) -> (Range<usize>, bool) {
    match line.cmp(&anchor_line) {
        std::cmp::Ordering::Less => (whole.start..anchor.end, true),
        std::cmp::Ordering::Equal => (anchor.clone(), false),
        std::cmp::Ordering::Greater => (anchor.start..whole.end.max(anchor.end), false),
    }
}

/// The edit that moves or copies text to another place.
fn transfer(text: String, range: Range<usize>, to: usize, copies: bool) -> Change {
    let length = text.len();
    let insert = (to..to, text);
    if copies {
        return Change {
            edits: vec![insert],
            ranges: vec![(to..to + length, false)],
        };
    }
    let below = to >= range.end;
    let start = if below { to - length } else { to };
    let delete = (range, String::new());
    Change {
        edits: if below {
            vec![delete, insert]
        } else {
            vec![insert, delete]
        },
        ranges: vec![(start..start + length, false)],
    }
}

/// Whether text can go there from this range.
fn takes(range: &Range<usize>, to: usize, copies: bool) -> bool {
    let beside = to == range.start || to == range.end;
    to < range.start || to > range.end || copies && beside
}

impl Pointer {
    /// Whether the current event is one that this sends itself.
    pub(in crate::workbench) fn is_replaying(&self) -> bool {
        self.0.replaying.get()
    }

    fn replay(&self, event: PlatformInput, w: &mut Window, cx: &mut App) {
        let pointer = self.clone();
        w.defer(cx, move |w, cx| {
            pointer.0.replaying.set(true);
            w.dispatch_event(event, cx);
            pointer.0.replaying.set(false);
        });
    }

    fn hold(&self, editor: &Entity<EditorState>, gesture: Gesture, at: Point<Pixels>) {
        self.0.held.replace(Some(Held {
            editor: editor.downgrade(),
            gesture,
            at,
            since: Instant::now(),
        }));
    }

    fn is_held(&self, editor: &Entity<EditorState>) -> bool {
        let held = self.0.held.borrow();
        held.as_ref()
            .is_some_and(|held| held.editor.entity_id() == editor.entity_id())
    }

    /// Stop dragging text or scrolling.
    pub(in crate::workbench) fn cancel(&self, cx: &mut App) -> bool {
        let held =
            self.0.held.borrow_mut().take_if(|held| {
                matches!(held.gesture, Gesture::Text { .. } | Gesture::Scroll { .. })
            });
        let stopped = held.is_some();
        if stopped {
            text_drag::clear(cx);
        }
        if let Some(editor) = held.and_then(|held| held.editor.upgrade()) {
            repaint(&editor, cx);
        }
        stopped
    }

    /// Whether the component must not get this event.
    fn press(
        &self,
        editor: &Entity<EditorState>,
        mouse: Mouse,
        text: &Text,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        let state = editor.read(cx);
        if self.0.replaying.get() || state.is_composing() {
            return false;
        }
        if folding::mouse::press(editor, event, cx) {
            return true;
        }
        let state = editor.read(cx);
        let keys = event.modifiers;
        let (secondary, alt) = (keys.secondary(cx), keys.alt);
        let block = Modifiers {
            alt: true,
            shift: true,
            ..Default::default()
        };
        let hit = state.hit_test(event.position);
        let offset = match hit.map(|hit| hit.area) {
            Some(InputHitArea::Text { offset, .. }) => Some(offset),
            _ => None,
        };
        match event.button {
            MouseButton::Right if !mouse.menu => {
                let selections = state.selections();
                let covers = |at: usize| {
                    selections
                        .iter()
                        .any(|(range, _)| range.start <= at && at <= range.end)
                };
                let caret = offset.filter(|at| !covers(*at));
                let caret = caret.map(|at| stops::nearest(state.text(), at, mouse.stops));
                editor.update(cx, |state, cx| {
                    state.focus(w, cx);
                    if let Some(at) = caret {
                        state.set_selected_range(at..at, cx);
                    }
                });
            }
            MouseButton::Middle => match mouse.middle {
                Middle::Scroll => {
                    let gesture = Gesture::Scroll {
                        start: event.position,
                        moved: false,
                    };
                    self.hold(editor, gesture, event.position);
                    self.follow(w);
                    repaint(editor, cx);
                }
                Middle::Follow => {
                    self.translate(editor, event, Modifiers::secondary_key(cx), w, cx);
                }
                Middle::Link if offset.is_some_and(|at| (text.has_link)(at, cx)) => {
                    self.translate(editor, event, Modifiers::secondary_key(cx), w, cx);
                }
                _ if mouse.pastes && clipboard::selected::exists(cx) => {
                    clipboard::selected::paste_at(editor, offset, w, cx);
                }
                _ => self.translate(editor, event, block, w, cx),
            },
            MouseButton::Left => {
                if let Some(hit) = hit
                    && let InputHitArea::Gutter { column, .. } = hit.area
                    && column == Some(GutterColumn::LineNumbers)
                    && let Some(line) = hit.row
                {
                    let adds = if mouse.swapped { secondary } else { alt };
                    if mouse.lines {
                        self.select_line(editor, line, [keys.shift, adds], event, w, cx);
                    }
                    return true;
                }
                let Some(offset) = offset else {
                    return false;
                };
                if event.click_count > 3 {
                    editor.update(cx, |state, cx| state.select_all(w, cx));
                } else if mouse.swapped && secondary != alt {
                    let keys = if secondary {
                        Modifiers {
                            shift: keys.shift,
                            ..Modifiers::alt()
                        }
                    } else if keys.shift {
                        return false;
                    } else {
                        Modifiers::secondary_key(cx)
                    };
                    self.translate(editor, event, keys, w, cx);
                } else if keys.modified() && !keys.shift || secondary || alt {
                    return false;
                } else if event.click_count == 2 && mouse.blocks && !keys.shift {
                    let brackets = text.brackets.as_ref();
                    let Some(range) = brackets.and_then(|b| b.read(cx).inside(offset)) else {
                        return false;
                    };
                    editor.update(cx, |state, cx| state.set_selected_range(range, cx));
                } else if event.click_count != 1 {
                    return false;
                } else if mouse.columns {
                    self.translate(editor, event, block, w, cx);
                } else if mouse.drags && !keys.shift && state.is_editable() {
                    let Some(range) = dragged(state, offset, event.position) else {
                        return false;
                    };
                    let gesture = Gesture::Text {
                        range,
                        start: event.position,
                        moved: false,
                        to: None,
                        place: Default::default(),
                        copies: false,
                        stops: mouse.stops,
                    };
                    self.hold(editor, gesture, event.position);
                    self.follow(w);
                    editor.update(cx, |state, cx| state.focus(w, cx));
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }

    fn translate(
        &self,
        editor: &Entity<EditorState>,
        event: &MouseDownEvent,
        modifiers: Modifiers,
        w: &mut Window,
        cx: &mut App,
    ) {
        let gesture = Gesture::Translated {
            button: event.button,
            modifiers,
        };
        self.hold(editor, gesture, event.position);
        let event = MouseDownEvent {
            button: MouseButton::Left,
            modifiers,
            ..event.clone()
        };
        self.replay(PlatformInput::MouseDown(event), w, cx);
    }

    fn select_line(
        &self,
        editor: &Entity<EditorState>,
        line: usize,
        [extends, adds]: [bool; 2],
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut App,
    ) {
        editor.update(cx, |state, cx| {
            state.focus(w, cx);
            let mut others = state.selections();
            let (range, reversed) = others.remove(0);
            let anchor = if extends {
                let text = state.text();
                let row = text.offset_to_point(range.start).row;
                let end = text.offset_to_point(range.end);
                if range.start == text.line_start_offset(row)
                    && end.column == 0
                    && !range.is_empty()
                {
                    // Keep the line that the selection started with.
                    whole_line(state, if reversed { end.row - 1 } else { row })
                } else if reversed {
                    range.end..range.end
                } else {
                    range.start..range.start
                }
            } else {
                if adds {
                    others.push((range, reversed));
                }
                whole_line(state, line)
            };
            if !adds {
                others.clear();
            }
            self.hold(
                &cx.entity(),
                Gesture::Lines { anchor, others },
                event.position,
            );
        });
        self.extend(editor, cx);
        self.follow(w);
    }

    /// Find the editor under the mouse while it drags text.
    fn seek(&self, editor: &Entity<EditorState>, w: &mut Window, cx: &mut App) {
        let (range, copies, at) = match &*self.0.held.borrow() {
            Some(Held {
                gesture:
                    Gesture::Text {
                        range,
                        copies,
                        moved: true,
                        ..
                    },
                at,
                ..
            }) => (range.clone(), *copies, *at),
            _ => return,
        };
        let next = text_drag::seek(editor, &range, copies, at, w, cx);
        if next == text_drag::Place::Beside {
            let app: &App = cx;
            system_drag::leave(at, w, app, || {
                let text = editor.read(app).text();
                let range = range.clone();
                (range.end <= text.len())
                    .then(|| system_drag::Load::Text(text.slice(range).to_string()))
            });
        }
        let mut held = self.0.held.borrow_mut();
        if let Some(Gesture::Text { place, to, .. }) = held.as_mut().map(|held| &mut held.gesture)
            && *place != next
        {
            *place = next;
            if next.is_other() {
                *to = None;
            }
            drop(held);
            repaint(editor, cx);
        }
    }

    /// Apply the place of the mouse to what it selects or drags.
    fn extend(&self, editor: &Entity<EditorState>, cx: &mut App) {
        let mut held = self.0.held.borrow_mut();
        let Some(Held { gesture, at, .. }) = held.as_mut() else {
            return;
        };
        let state = editor.read(cx);
        let offset = place(state, *at);
        match gesture {
            Gesture::Lines { anchor, others } => {
                let row = |at| state.text().offset_to_point(at).row;
                let line = row(offset);
                let mut next = vec![lines_to(
                    anchor,
                    row(anchor.start),
                    line,
                    whole_line(state, line),
                )];
                next.append(&mut others.clone());
                drop(held);
                editor.update(cx, |state, cx| {
                    if state.selections() != next {
                        state.set_selections(next, cx);
                    }
                });
            }
            Gesture::Text {
                range,
                to,
                copies,
                moved: true,
                place,
                stops,
                ..
            } if !place.is_other() => {
                let offset = stops::nearest(state.text(), offset, *stops);
                let next = Some(offset).filter(|to| takes(range, *to, *copies));
                if *to != next {
                    *to = next;
                    drop(held);
                    repaint(editor, cx);
                }
            }
            _ => {}
        }
    }

    /// Whether the component must not get this event.
    fn moved(
        &self,
        editor: &Entity<EditorState>,
        swapped: bool,
        event: &MouseMoveEvent,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        if self.0.replaying.get() {
            return false;
        }
        if !self.is_held(editor) {
            // The component underlines links while its own key is down.
            let keys = event.modifiers;
            let secondary = keys.secondary(cx);
            let over = editor.read(cx).input_bounds().contains(&event.position);
            let swaps = swapped && over && secondary != keys.alt && event.pressed_button.is_none();
            if swaps {
                let modifiers = if secondary {
                    Modifiers::alt()
                } else {
                    Modifiers::secondary_key(cx)
                };
                let event = MouseMoveEvent {
                    modifiers,
                    ..event.clone()
                };
                self.replay(PlatformInput::MouseMove(event), w, cx);
            }
            return swaps;
        }
        let mut held = self.0.held.borrow_mut();
        let Some(current) = held.as_mut() else {
            return false;
        };
        if system_drag::is_stale() {
            return true;
        }
        current.at = event.position;
        let (button, modifiers) = match &mut current.gesture {
            Gesture::Scroll { .. } => return true,
            Gesture::Translated { button, modifiers } => (*button, Some(*modifiers)),
            Gesture::Text {
                copies,
                start,
                moved,
                ..
            } => {
                let by = event.position - *start;
                *moved |= f32::from(by.x).hypot(f32::from(by.y)) > SLOP;
                *copies = copying(&event.modifiers);
                (MouseButton::Left, None)
            }
            Gesture::Lines { .. } => (MouseButton::Left, None),
        };
        // The button was released outside the window.
        if event.pressed_button != Some(button) {
            *held = None;
            drop(held);
            text_drag::clear(cx);
            repaint(editor, cx);
            return false;
        }
        drop(held);
        if let Some(modifiers) = modifiers {
            let event = MouseMoveEvent {
                pressed_button: Some(MouseButton::Left),
                modifiers,
                ..event.clone()
            };
            self.replay(PlatformInput::MouseMove(event), w, cx);
        } else {
            self.seek(editor, w, cx);
            self.extend(editor, cx);
        }
        true
    }

    /// Whether the component must not get this event.
    fn released(
        &self,
        editor: &Entity<EditorState>,
        event: &MouseUpEvent,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        if self.0.replaying.get() || !self.is_held(editor) {
            return false;
        }
        let Some(held) = self
            .0
            .held
            .borrow_mut()
            .take_if(|held| match &held.gesture {
                Gesture::Translated { button, .. } => *button == event.button,
                // A click without a movement keeps scrolling until the next one.
                Gesture::Scroll { moved, .. } => *moved,
                _ => event.button == MouseButton::Left,
            })
        else {
            return false;
        };
        match held.gesture {
            Gesture::Translated { modifiers, .. } => {
                let event = MouseUpEvent {
                    button: MouseButton::Left,
                    modifiers,
                    ..event.clone()
                };
                self.replay(PlatformInput::MouseUp(event), w, cx);
            }
            Gesture::Text {
                range,
                moved,
                stops,
                ..
            } => {
                let state = editor.read(cx);
                let to = stops::nearest(state.text(), place(state, event.position), stops);
                let copies = copying(&event.modifiers);
                if !moved {
                    set_caret(editor, to, cx);
                } else {
                    match text_drag::seek(editor, &range, copies, event.position, w, cx) {
                        text_drag::Place::Own => put(editor, range, to, copies, w, cx),
                        text_drag::Place::Other => text_drag::release(editor, range, copies, cx),
                        _ => {}
                    }
                }
            }
            Gesture::Lines { .. } | Gesture::Scroll { .. } => {}
        }
        repaint(editor, cx);
        true
    }

    /// Scroll with the mouse until the gesture ends.
    fn follow(&self, w: &mut Window) {
        let pointer = self.clone();
        w.on_next_frame(move |w, cx| pointer.frame(w, cx));
    }

    fn frame(self, w: &mut Window, cx: &mut App) {
        let mut held = self.0.held.borrow_mut();
        let Some(current) = held.as_mut() else {
            return;
        };
        let Some(editor) = current.editor.upgrade() else {
            *held = None;
            return;
        };
        let time = current.since.elapsed().as_secs_f32();
        current.since = Instant::now();
        let at = current.at;
        let mut other = false;
        let by = match &mut current.gesture {
            Gesture::Translated { .. } => return,
            Gesture::Scroll { start, moved, .. } => {
                let by = speed(at - *start);
                *moved |= by != Point::default();
                by
            }
            Gesture::Text { place, .. } if place.is_other() => {
                other = true;
                Point::default()
            }
            // The text is on its way to another program.
            _ if system_drag::is_out() && !tab_drag::is_inside(at, w) => Point::default(),
            _ => {
                let view = editor.read(cx).input_bounds();
                let over = (at.y - view.bottom()).max(px(0.)) - (view.top() - at.y).max(px(0.));
                point(px(0.), over)
            }
        };
        drop(held);
        if other {
            text_drag::scroll(time, cx);
            self.seek(&editor, w, cx);
        }
        // This is the distance for 32 milliseconds.
        let by = by * (time / 0.032);
        if by != Point::default() {
            editor.update(cx, |state, cx| {
                let mut offset = state.scroll_offset();
                offset.x -= by.x;
                state.set_scroll_offset(offset, cx);
                state.scroll_by_y_f64(-f64::from(f32::from(by.y)), cx);
            });
            self.extend(&editor, cx);
        }
        self.follow(w);
    }
}

fn put(
    editor: &Entity<EditorState>,
    range: Range<usize>,
    to: usize,
    copies: bool,
    w: &mut Window,
    cx: &mut App,
) {
    let state = editor.read(cx);
    if range.end <= state.text().len() && state.is_editable() && takes(&range, to, copies) {
        let text = state.text().slice(range.clone()).to_string();
        editor_commands::apply(editor, transfer(text, range, to, copies), w, cx);
    }
}

/// An ordinary click in a selection.
fn set_caret(editor: &Entity<EditorState>, at: usize, cx: &mut App) {
    let mut next = editor.read(cx).selections();
    for (range, reversed) in &mut next {
        if range.start <= at && at <= range.end {
            (*range, *reversed) = (at..at, false);
        }
    }
    editor.update(cx, |state, cx| state.set_selections(next, cx));
}

fn copying(keys: &Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        keys.alt
    } else {
        keys.control
    }
}

/// Where text goes in the row at a place, also outside the editor.
fn place(editor: &EditorState, at: Point<Pixels>) -> usize {
    let view = editor.input_bounds();
    let bottom = view.bottom() - px(1.);
    let at = point(at.x, at.y.max(view.top()).min(bottom.max(view.top())));
    editor.index_for_mouse_position(at).0
}

/// How far the text scrolls in 32 milliseconds.
pub(in crate::workbench) fn speed(by: Point<Pixels>) -> Point<Pixels> {
    let length = f32::from(by.x).hypot(f32::from(by.y));
    if length <= REST {
        return Point::default();
    }
    by * ((length - REST) / length)
}

/// The selection under the mouse, if there is text under it.
fn dragged(editor: &EditorState, offset: usize, at: Point<Pixels>) -> Option<Range<usize>> {
    let selections = editor.selections();
    let mut under = selections
        .into_iter()
        .map(|(range, _)| range)
        .filter(|range| !range.is_empty() && range.start <= offset && offset <= range.end);
    let range = under.next().filter(|_| under.next().is_none())?;
    let text = editor.text();
    let line = text.offset_to_point(offset).row;
    let bounds = editor.range_to_bounds(&(offset..offset))?;
    let end = text.line_end_offset(line);
    let behind = offset == end && at.x > bounds.left();
    (!behind && at.y < bounds.bottom()).then_some(range)
}

impl Pointer {
    /// Whether the mouse selected columns and nothing has changed since then.
    pub(in crate::workbench) fn made_columns(
        &self,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> bool {
        matches!(&*self.0.columns.borrow(), Columns::Made(id, selections)
            if *id == editor.entity_id() && *selections == editor.read(cx).selections())
    }

    /// Note a button that goes to the component, where Alt selects columns.
    fn watch(&self, editor: &Entity<EditorState>, event: &MouseDownEvent, swapped: bool, cx: &App) {
        if !editor.read(cx).input_bounds().contains(&event.position) {
            return;
        }
        let keys = event.modifiers;
        let is_click = event.click_count == 1 && !(keys.alt && keys.shift);
        let clicked = is_click.then(|| editor.entity_id());
        self.0.clicked.set(clicked);
        let is_box = event.button == MouseButton::Left
            && event.modifiers.alt
            && (self.0.replaying.get() || !swapped);
        *self.0.columns.borrow_mut() = match is_box {
            true => Columns::Started(editor.entity_id()),
            false => Columns::None,
        };
    }

    /// Bring the cursor that the component puts under the mouse to a tab stop.
    fn snap(
        &self,
        editor: &Entity<EditorState>,
        at: Point<Pixels>,
        stops: Option<usize>,
        cx: &mut App,
    ) {
        if stops.is_none() || self.0.clicked.get() != Some(editor.entity_id()) {
            return;
        }
        let editor = editor.clone();
        // The component has not seen the event yet.
        cx.defer(move |cx| {
            let (at, _) = editor.read(cx).index_for_mouse_position(at);
            stops::snap(&editor, at, stops, cx);
        });
    }

    fn selects_columns(&self, editor: &Entity<EditorState>) -> bool {
        matches!(&*self.0.columns.borrow(), Columns::Started(id) if *id == editor.entity_id())
    }

    fn keep_columns(&self, editor: &Entity<EditorState>, w: &mut Window, cx: &mut App) {
        let id = editor.entity_id();
        if !self.selects_columns(editor) {
            return;
        }
        let (this, editor) = (self.clone(), editor.clone());
        // The component has not seen the event yet.
        w.defer(cx, move |_, cx| {
            let selections = editor.read(cx).selections();
            *this.0.columns.borrow_mut() = match selections.len() {
                0 | 1 => Columns::None,
                _ => Columns::Made(id, selections),
            };
        });
    }
}

fn listen(pointer: &Pointer, state: &Entity<EditorState>, mouse: Mouse, w: &mut Window) {
    let Mouse { swapped, stops, .. } = mouse;
    let (this, editor) = (pointer.clone(), state.clone());
    w.on_mouse_event(move |event: &MouseMoveEvent, phase, w, cx| {
        if phase.capture() && this.moved(&editor, swapped, event, w, cx) {
            cx.stop_propagation();
        } else if phase.capture()
            && event.pressed_button == Some(MouseButton::Left)
            && !this.selects_columns(&editor)
        {
            this.snap(&editor, event.position, stops, cx);
        }
    });
    let (this, editor) = (pointer.clone(), state.clone());
    w.on_mouse_event(move |event: &MouseUpEvent, phase, w, cx| {
        if phase.capture() && this.released(&editor, event, w, cx) {
            cx.stop_propagation();
        } else if phase.capture() {
            if !this.selects_columns(&editor) {
                this.snap(&editor, event.position, stops, cx);
            }
            this.keep_columns(&editor, w, cx);
        }
    });
    // Any button ends the scrolling, wherever the mouse is.
    let (this, editor) = (pointer.clone(), state.clone());
    w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
        if phase.capture() && this.is_held(&editor) && this.cancel(cx) {
            w.prevent_default();
            cx.stop_propagation();
        } else if phase.capture() {
            this.watch(&editor, event, swapped, cx);
            this.snap(&editor, event.position, stops, cx);
        }
    });
}

/// Place this in front of the editor, so that it gets each event first.
pub(in crate::workbench) fn before(
    pointer: &Pointer,
    state: &Entity<EditorState>,
    mouse: Mouse,
) -> impl IntoElement + use<> {
    let (pointer, state) = (pointer.clone(), state.clone());
    canvas(
        |_, _, _| (),
        move |_, _, w, _| listen(&pointer, &state, mouse, w),
    )
    .absolute()
    .size_0()
}

/// Keys that end a gesture or change it, for the parent of the editor.
pub(in crate::workbench) fn keys(
    pointer: &Pointer,
    state: &Entity<EditorState>,
    parent: Div,
) -> Div {
    let (this, editor) = (pointer.clone(), state.clone());
    let pointer = pointer.clone();
    parent
        .on_modifiers_changed(move |event, w, cx| {
            this.copies(&editor, copying(&event.modifiers), w, cx);
        })
        .capture_key_down(move |event, _, cx| {
            if pointer.cancel(cx) && event.keystroke.key == "escape" {
                cx.stop_propagation();
            }
        })
}

/// Place this over the editor, and under all that has its own clicks.
pub(in crate::workbench) fn after(
    pointer: &Pointer,
    state: &Entity<EditorState>,
    mouse: Mouse,
    text: Text,
) -> impl IntoElement + use<> {
    let (pointer, state) = (pointer.clone(), state.clone());
    canvas(
        |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, area, w, cx| {
            let editor = state.read(cx);
            let offset = editor.text_origin_offset().unwrap_or_default();
            let view = editor.input_bounds();
            let is_beside = w.mouse_position().x < view.left() + offset;
            if let Some(style) = mouse.style.filter(|_| !is_beside) {
                w.set_cursor_style(style, &area);
            }
            if pointer.is_held(&state) {
                pointer.paint(editor, w, cx);
            } else if let Some(to) = text_drag::target_in(&state) {
                paint_target(editor, to, w, cx);
            }
            let (this, target) = (pointer.clone(), state.clone());
            let shown = text_drag::show(&state, text.owner.clone(), area, mouse, w);
            w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                if phase.bubble()
                    && shown.area.is_hovered(w)
                    && !w.default_prevented()
                    && this.press(&target, mouse, &text, event, w, cx)
                {
                    w.prevent_default();
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// The place where dragged text would go.
fn paint_target(editor: &EditorState, to: usize, w: &mut Window, cx: &App) {
    let Some(bounds) = editor.range_to_bounds(&(to..to)) else {
        return;
    };
    let color = theme::ink(cx, "editorCursor.foreground", 0xaeafadff, 0x000000ff);
    let mut top = bounds.top();
    while top < bounds.bottom() {
        let dot = Bounds::new(point(bounds.left(), top), size(px(2.), px(2.)));
        w.paint_quad(fill(dot, rgba(color)));
        top += px(4.);
    }
}

impl Pointer {
    /// The key for a copy was pressed or released.
    fn copies(&self, editor: &Entity<EditorState>, now: bool, w: &mut Window, cx: &mut App) {
        if !self.is_held(editor) {
            return;
        }
        let mut held = self.0.held.borrow_mut();
        let Some(Gesture::Text { copies, .. }) = held.as_mut().map(|held| &mut held.gesture) else {
            return;
        };
        if *copies != now {
            *copies = now;
            drop(held);
            self.seek(editor, w, cx);
            self.extend(editor, cx);
            repaint(editor, cx);
        }
    }

    fn paint(&self, editor: &EditorState, w: &mut Window, cx: &App) {
        let held = self.0.held.borrow();
        match held.as_ref().map(|held| &held.gesture) {
            Some(Gesture::Text {
                place: text_drag::Place::Refused,
                ..
            }) => w.set_window_cursor_style(CursorStyle::OperationNotAllowed),
            Some(Gesture::Text {
                to, place, copies, ..
            }) if to.is_some() || place.is_other() => {
                w.set_window_cursor_style(if *copies {
                    CursorStyle::DragCopy
                } else {
                    CursorStyle::Arrow
                });
                if let Some(to) = to {
                    paint_target(editor, *to, w, cx);
                }
            }
            Some(Gesture::Scroll { start, .. }) => {
                w.set_window_cursor_style(CursorStyle::ResizeUpDown);
                let colors = theme::palette(cx);
                let circle = |radius: f32, color: u32| {
                    let radius = px(radius);
                    let corner = *start - point(radius, radius);
                    let bounds = Bounds::new(corner, size(radius * 2., radius * 2.));
                    fill(bounds, rgba(color << 8 | 0x80)).corner_radii(radius)
                };
                w.paint_quad(circle(3.5, colors.editor));
                w.paint_quad(circle(2.5, colors.editor_text));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_moves_in_front_of_and_behind_other_text() {
        let run = |range: Range<usize>, to, copies| {
            let text = "one two three";
            let change = transfer(text[range.clone()].into(), range, to, copies);
            let (next, ranges) = change.apply(text);
            let (range, _) = ranges[0].clone();
            (next.clone(), next[range].to_owned())
        };
        assert_eq!(run(4..8, 0, false), ("two one three".into(), "two ".into()));
        assert_eq!(run(0..4, 8, false), ("two one three".into(), "one ".into()));
        assert_eq!(
            run(0..4, 4, true),
            ("one one two three".into(), "one ".into())
        );
        assert!(takes(&(4..8), 3, false) && takes(&(4..8), 9, false));
        assert!(!takes(&(4..8), 4, false) && !takes(&(4..8), 6, true));
        assert!(takes(&(4..8), 4, true) && takes(&(4..8), 8, true));
    }

    #[test]
    fn lines_extend_from_the_first_one() {
        // The third of lines that have ten characters each.
        let line = 20..30;
        let to = |ix: usize| lines_to(&line, 2, ix, ix * 10..ix * 10 + 10);
        assert_eq!(to(2), (20..30, false));
        assert_eq!(to(4), (20..50, false));
        assert_eq!(to(0), (0..30, true));
        // A cursor stays where it is.
        assert_eq!(lines_to(&(25..25), 2, 3, 30..40), (25..40, false));
        assert_eq!(lines_to(&(25..25), 2, 2, 20..30), (25..25, false));
        assert_eq!(lines_to(&(25..25), 2, 1, 10..20), (10..25, true));
    }

    #[test]
    fn small_movements_do_not_scroll() {
        assert_eq!(speed(point(px(3.), px(4.))), Point::default());
        assert_eq!(speed(point(px(0.), px(15.))), point(px(0.), px(10.)));
    }
}
