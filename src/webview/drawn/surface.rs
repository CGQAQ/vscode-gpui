//! The place of a page in a window: it shows the last picture, and passes on
//! what people do there.
use super::{
    super::keys::{self as shortcuts, Kept, Way},
    Page, keys,
};
use gpui::{
    AnyWindowHandle, Bounds, Context, Corners, CursorStyle, ElementInputHandler,
    EntityInputHandler, FocusHandle, Hitbox, HitboxBehavior, KeyUpEvent, Keystroke, Modifiers,
    ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    NavigationDirection, Pixels, Point, RenderImage, ScrollDelta, ScrollEvent, SharedString,
    UTF16Selection, Window, accesskit::Role, canvas, div, point, prelude::*, px, size,
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ops::Range,
    rc::{Rc, Weak},
    sync::Arc,
    time::Instant,
};

/// So far moves one line of a wheel.
const LINE: f32 = 40.;

pub(super) struct Surface {
    page: Weak<Page>,
    pub focus: FocusHandle,
    kept: Rc<Cell<Kept>>,
    /// Keys that the page has first, until it says whether it used them.
    offered: VecDeque<Offered>,
    picture: Option<Arc<RenderImage>>,
    trouble: Option<SharedString>,
    cursor: CursorStyle,
    /// Where text goes, if the page takes any.
    caret: Option<Bounds<Pixels>>,
    /// What an input method has written so far.
    marked: String,
    /// The buttons that are down, as bits.
    pressed: u32,
    over: bool,
    /// What someone drags in the page, and whether it knows.
    dragged: Option<(Value, bool)>,
    held: Option<String>,
    modifiers: Modifiers,
    mounted: RefCell<std::rc::Weak<Mounted>>,
    _keys: gpui::Subscription,
}

struct Offered {
    key: Keystroke,
    /// The page has this number for it.
    code: u64,
    since: Instant,
    window: AnyWindowHandle,
}

/// It goes away when the page is not drawn anymore. Two frames share it while
/// the page moves to another place.
struct Mounted(Weak<Page>);

impl Drop for Mounted {
    fn drop(&mut self) {
        if let Some(page) = self.0.upgrade() {
            page.show(false);
        }
    }
}

fn button(button: MouseButton) -> Option<(&'static str, u32)> {
    match button {
        MouseButton::Left => Some(("left", 1)),
        MouseButton::Right => Some(("right", 2)),
        MouseButton::Middle => Some(("middle", 4)),
        MouseButton::Navigate(_) => None,
    }
}

/// The cursors that a page can wish for, by the names of CSS.
fn cursor(name: &str) -> CursorStyle {
    match name {
        "pointer" => CursorStyle::PointingHand,
        "text" => CursorStyle::IBeam,
        "vertical-text" => CursorStyle::IBeamCursorForVerticalLayout,
        "crosshair" | "cell" => CursorStyle::Crosshair,
        "grab" => CursorStyle::OpenHand,
        "grabbing" | "move" | "all-scroll" => CursorStyle::ClosedHand,
        "not-allowed" | "no-drop" => CursorStyle::OperationNotAllowed,
        "alias" => CursorStyle::DragLink,
        "copy" => CursorStyle::DragCopy,
        "context-menu" => CursorStyle::ContextualMenu,
        "col-resize" => CursorStyle::ResizeColumn,
        "row-resize" => CursorStyle::ResizeRow,
        "w-resize" => CursorStyle::ResizeLeft,
        "e-resize" => CursorStyle::ResizeRight,
        "ew-resize" => CursorStyle::ResizeLeftRight,
        "n-resize" => CursorStyle::ResizeUp,
        "s-resize" => CursorStyle::ResizeDown,
        "ns-resize" => CursorStyle::ResizeUpDown,
        "nw-resize" | "se-resize" | "nwse-resize" => CursorStyle::ResizeUpLeftDownRight,
        "ne-resize" | "sw-resize" | "nesw-resize" => CursorStyle::ResizeUpRightDownLeft,
        _ => CursorStyle::Arrow,
    }
}

impl Surface {
    pub fn new(page: &Rc<Page>, kept: Rc<Cell<Kept>>, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        shortcuts::place(&focus, &kept);
        let (this, own) = (cx.weak_entity(), focus.clone());
        // This comes before all shortcuts, so a page can have some of them.
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if !own.is_focused(window) || shortcuts::is_left() {
                return;
            }
            let Some(this) = this.upgrade() else {
                return;
            };
            let kept = this.read(cx).kept.get();
            let key = &event.keystroke;
            if key.is_modifier_key() {
                return;
            }
            let way = kept.way(key, shortcuts::was_in_chord(window, cx));
            if way == Way::Workbench {
                return;
            }
            let at_once = way == Way::Offered && shortcuts::is_at_once();
            if !at_once {
                cx.stop_propagation();
            }
            this.update(cx, |this, cx| {
                if way == Way::Offered && !at_once {
                    this.offer(key, window.window_handle(), cx);
                }
                this.key_down(key);
            });
        });
        Self {
            page: Rc::downgrade(page),
            focus,
            kept,
            offered: VecDeque::new(),
            picture: None,
            trouble: None,
            cursor: CursorStyle::Arrow,
            caret: None,
            marked: String::new(),
            pressed: 0,
            over: false,
            dragged: None,
            held: None,
            modifiers: Modifiers::default(),
            mounted: RefCell::default(),
            _keys: keys,
        }
    }

    fn tell(&self, method: &'static str, params: Value) {
        if let Some(page) = self.page.upgrade() {
            page.tell(method, params);
        }
    }

    pub fn show(&mut self, picture: Arc<RenderImage>, cx: &mut Context<Self>) {
        self.trouble = None;
        if let Some(old) = self.picture.replace(picture) {
            cx.drop_image(old, None);
        }
        cx.notify();
    }

    pub fn fail(&mut self, trouble: String, cx: &mut Context<Self>) {
        self.set_still(true);
        self.trouble = Some(trouble.into());
        if let Some(old) = self.picture.take() {
            cx.drop_image(old, None);
        }
        cx.notify();
    }

    /// The colors come from the place around, as the page has none.
    fn trouble(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let trouble = self.trouble.clone()?;
        let again = div()
            .id("page-again")
            .role(Role::Button)
            .aria_label("Try Again")
            .underline()
            .cursor_pointer()
            .child("Try Again")
            .on_click(cx.listener(|this, _, _, cx| {
                this.trouble = None;
                cx.notify();
                if let Some(page) = this.page.upgrade() {
                    cx.defer(move |cx| page.again(cx));
                }
            }));
        let text = div().absolute().inset_0().occlude().p_4().flex().flex_col();
        Some(text.items_start().gap_2().child(trouble).child(again))
    }

    #[cfg(feature = "smoke")]
    pub fn looks(&self) -> (CursorStyle, Option<String>) {
        let trouble = self.trouble.as_ref().map(ToString::to_string);
        (self.cursor, trouble)
    }

    pub fn told(&mut self, told: &Value, cx: &mut Context<Self>) {
        match told["type"].as_str() {
            Some("key") => {
                let code = told["key"].as_u64().unwrap_or_default();
                if let Some(at) = self.offered.iter().position(|key| key.code == code) {
                    let used = shortcuts::is_used(told, self.kept.get().tab);
                    self.settle(at, used, cx);
                }
            }
            Some("cursor") => {
                let wanted = cursor(told["cursor"].as_str().unwrap_or_default());
                if self.cursor != wanted {
                    self.cursor = wanted;
                    cx.notify();
                }
            }
            Some("caret") => {
                let zoom = self.page.upgrade().map_or(1., |page| page.zoom.get());
                let number = |key: &str| {
                    let number = told[key].as_f64().unwrap_or_default();
                    px((number * zoom) as f32)
                };
                self.caret = (told["edits"] == true).then(|| {
                    Bounds::new(
                        point(number("x"), number("y")),
                        size(px(1.), number("height")),
                    )
                });
            }
            _ => {}
        }
    }

    pub fn drag(&mut self, data: Value) {
        if self.pressed != 0 {
            self.dragged = Some((data, false));
        }
    }

    /// Pages may open others only for someone who uses them.
    fn use_now(&self, behind: bool) {
        let page = self.page.upgrade();
        if let Some(tab) = page.as_ref().and_then(|page| page.tab()) {
            tab.use_now(behind);
        }
    }

    /// Where the browser has a place of the page.
    fn place(&self, at: Point<Pixels>) -> [f64; 2] {
        let ratio = self.page.upgrade().map_or(1., |page| page.ratio());
        [at.x, at.y].map(|side| f64::from(f32::from(side)) * ratio)
    }

    fn key_down(&mut self, key: &Keystroke) {
        let modifiers = key.modifiers;
        self.use_now(modifiers.control && !modifiers.shift);
        let again = self.held.as_ref() == Some(&key.key);
        self.held = Some(key.key.clone());
        self.tell("Input.dispatchKeyEvent", keys::down(key, again));
    }

    fn key_up(&mut self, key: &Keystroke) {
        if self.held.take_if(|held| *held == key.key).is_some() {
            self.tell("Input.dispatchKeyEvent", keys::up(key));
        }
    }

    /// Whether anything in the page could use a key.
    pub fn set_still(&self, still: bool) {
        let kept = self.kept.get();
        self.kept.set(Kept { still, ..kept });
    }

    /// The page has this key now. Later the workbench can have it.
    fn offer(&mut self, key: &Keystroke, window: AnyWindowHandle, cx: &mut Context<Self>) {
        let since = Instant::now();
        self.offered.push_back(Offered {
            key: key.clone(),
            code: keys::code(key),
            since,
            window,
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(shortcuts::PATIENCE).await;
            let _ = this.update(cx, |this, cx| {
                while this.offered.front().is_some_and(|key| key.since <= since) {
                    this.settle(0, false, cx);
                }
            });
        })
        .detach();
    }

    /// The page has said what it did with one of its keys.
    fn settle(&mut self, at: usize, used: bool, cx: &mut Context<Self>) {
        let Some(Offered { key, window, .. }) = self.offered.remove(at).filter(|_| !used) else {
            return;
        };
        let focus = self.focus.clone();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                if focus.is_focused(window) {
                    shortcuts::pass(key, window, cx);
                }
            });
        });
    }

    /// Ctrl and the like can be shortcuts of a page by themselves.
    fn hold(&mut self, now: Modifiers) {
        let before = std::mem::replace(&mut self.modifiers, now);
        for (name, was, is) in [
            ("shift", before.shift, now.shift),
            ("control", before.control, now.control),
            ("alt", before.alt, now.alt),
            ("platform", before.platform, now.platform),
        ] {
            if was != is {
                let key = Keystroke {
                    modifiers: now,
                    key: name.into(),
                    key_char: None,
                };
                let event = match is {
                    true => keys::down(&key, false),
                    false => keys::up(&key),
                };
                self.tell("Input.dispatchKeyEvent", event);
            }
        }
    }

    fn mouse(&self, kind: &str, at: Point<Pixels>, modifiers: Modifiers, more: Value) {
        let [x, y] = self.place(at);
        let mut event = json!({"type": kind, "x": x, "y": y,
            "modifiers": keys::bits(modifiers), "buttons": self.pressed});
        if let (Value::Object(event), Value::Object(more)) = (&mut event, more) {
            event.extend(more);
        }
        self.tell("Input.dispatchMouseEvent", event);
    }

    fn press(&mut self, event: &MouseDownEvent, at: Point<Pixels>) {
        let Some((name, bit)) = button(event.button) else {
            return;
        };
        let modifiers = event.modifiers;
        self.use_now(bit == 4 || modifiers.control && !modifiers.shift);
        self.point(bit, at);
        self.pressed |= bit;
        let more = json!({"button": name, "clickCount": event.click_count});
        self.mouse("mousePressed", at, event.modifiers, more);
    }

    /// Menus come where the right button goes down or up.
    fn point(&self, bit: u32, at: Point<Pixels>) {
        if let Some(page) = self.page.upgrade().filter(|_| bit == 2) {
            page.pressed.set(Some((Instant::now(), at)));
        }
    }

    fn release(&mut self, event: &MouseUpEvent, at: Point<Pixels>) {
        let Some((name, bit)) = button(event.button).filter(|(_, bit)| self.pressed & bit != 0)
        else {
            return;
        };
        if let Some((data, _)) = self.dragged.take_if(|_| bit == 1) {
            self.drag_event("drop", at, event.modifiers, &data);
        }
        self.pressed &= !bit;
        self.point(bit, at);
        let more = json!({"button": name, "clickCount": event.click_count.max(1)});
        self.mouse("mouseReleased", at, event.modifiers, more);
    }

    fn move_to(&mut self, event: &MouseMoveEvent, at: Point<Pixels>, over: bool) {
        // The button went up in another window.
        if event.pressed_button.is_none() && self.pressed != 0 {
            self.pressed = 0;
            self.dragged = None;
        }
        if let Some((data, known)) = self.dragged.take() {
            if !known {
                self.drag_event("dragEnter", at, event.modifiers, &data);
            }
            self.drag_event("dragOver", at, event.modifiers, &data);
            self.dragged = Some((data, true));
            return;
        }
        if over || self.pressed != 0 {
            let name = event
                .pressed_button
                .and_then(button)
                .map_or("none", |button| button.0);
            self.mouse("mouseMoved", at, event.modifiers, json!({"button": name}));
        } else if self.over {
            let outside = point(px(-1.), px(-1.));
            self.mouse(
                "mouseMoved",
                outside,
                event.modifiers,
                json!({"button": "none"}),
            );
        }
        self.over = over;
    }

    fn drag_event(&self, kind: &str, at: Point<Pixels>, modifiers: Modifiers, data: &Value) {
        let [x, y] = self.place(at);
        let event = json!({"type": kind, "x": x, "y": y,
            "modifiers": keys::bits(modifiers), "data": data});
        self.tell("Input.dispatchDragEvent", event);
    }

    fn scroll(&self, event: &ScrollEvent, at: Point<Pixels>) {
        let by = match event.delta {
            ScrollDelta::Pixels(by) => by.map(f32::from),
            ScrollDelta::Lines(by) => by.map(|lines| lines * LINE),
        };
        let ratio = self.page.upgrade().map_or(1., |page| page.ratio());
        let part = |by: f32| -f64::from(by) * ratio;
        let more = json!({"deltaX": part(by.x), "deltaY": part(by.y)});
        self.mouse("mouseWheel", at, event.modifiers, more);
    }

    fn mount(&self, page: &Rc<Page>, id: gpui::EntityId, window: &mut Window) {
        window.with_global_id(("drawn-page", id).into(), |id, window| {
            window.with_element_state(id, |before: Option<Rc<Mounted>>, _| {
                let mounted = before
                    .or_else(|| self.mounted.borrow().upgrade())
                    .unwrap_or_else(|| {
                        let mounted = Rc::new(Mounted(Rc::downgrade(page)));
                        self.mounted.replace(Rc::downgrade(&mounted));
                        mounted
                    });
                ((), mounted)
            });
        });
    }

    fn paint(
        &mut self,
        bounds: Bounds<Pixels>,
        hitbox: Hitbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.page.upgrade() else {
            return;
        };
        self.mount(&page, cx.entity_id(), window);
        let whole = |length: Pixels| f32::from(length).round().max(1.) as u32;
        page.rescale(window.scale_factor(), crate::webview::zoom(window));
        page.resize((whole(bounds.size.width), whole(bounds.size.height)));
        page.corner.set(bounds.origin);
        page.show(true);
        // The windows of checks are rarely in front.
        let front = window.is_window_active() || cfg!(feature = "smoke");
        page.focus(self.focus.is_focused(window) && front);
        if let Some(picture) = &self.picture {
            let scale = page.scale.get();
            let own = picture.size(0).map(|length| px(length.0 as f32 / scale));
            let at = Bounds::new(bounds.origin, own);
            if let Err(error) =
                window.paint_image(bounds, at, Corners::default(), picture.clone(), 0, false)
            {
                eprintln!("Cannot show the picture of a page: {error}");
            }
        }
        window.set_cursor_style(self.cursor, &hitbox);
        let input = ElementInputHandler::new(bounds, cx.entity());
        window.handle_input(&self.focus, input, cx);
        self.listen(bounds, &hitbox, window, cx);
    }

    fn listen(
        &self,
        bounds: Bounds<Pixels>,
        hitbox: &Hitbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity();
        let inside = move |at: Point<Pixels>| at - bounds.origin;
        window.on_mouse_event({
            let (this, hitbox) = (this.clone(), hitbox.clone());
            move |event: &MouseDownEvent, phase, window, cx| {
                if !phase.bubble() || !hitbox.is_hovered(window) {
                    return;
                }
                if let MouseButton::Navigate(way) = event.button {
                    // Browsers have two buttons of the mouse for their history.
                    let page = this.read(cx).page.upgrade();
                    if let Some(page) = page.filter(|page| page.tab().is_some()) {
                        cx.stop_propagation();
                        page.go(way == NavigationDirection::Back);
                    }
                } else {
                    let focus = this.read(cx).focus.clone();
                    window.focus(&focus, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                    this.update(cx, |this, _| this.press(event, inside(event.position)));
                }
            }
        });
        window.on_mouse_event({
            let this = this.clone();
            move |event: &MouseUpEvent, phase, _, cx| {
                if phase.bubble() {
                    this.update(cx, |this, _| this.release(event, inside(event.position)));
                }
            }
        });
        window.on_mouse_event({
            let (this, hitbox) = (this.clone(), hitbox.clone());
            move |event: &MouseMoveEvent, phase, window, cx| {
                if phase.bubble() {
                    let over = hitbox.is_hovered(window);
                    let at = inside(event.position);
                    this.update(cx, |this, _| this.move_to(event, at, over));
                }
            }
        });
        window.on_mouse_event({
            let (this, hitbox) = (this.clone(), hitbox.clone());
            move |event: &ScrollEvent, phase, window, cx| {
                if phase.bubble() && hitbox.should_handle_scroll(window) {
                    cx.stop_propagation();
                    this.read(cx).scroll(event, inside(event.position));
                }
            }
        });
        window.on_key_event({
            let this = this.clone();
            move |event: &KeyUpEvent, phase, _, cx| {
                if phase.bubble() {
                    this.update(cx, |this, _| this.key_up(&event.keystroke));
                }
            }
        });
        let focus = self.focus.clone();
        window.on_modifiers_changed(move |event: &ModifiersChangedEvent, window, cx| {
            if focus.is_focused(window) {
                this.update(cx, |this, _| this.hold(event.modifiers));
            }
        });
    }
}

impl Render for Surface {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |bounds, hitbox, window, cx| {
                        this.update(cx, |this, cx| this.paint(bounds, hitbox, window, cx));
                    },
                )
                .size_full(),
            )
            .children(self.trouble(cx))
    }
}

/// Input methods write into the page. It has its own text, which they can't
/// read.
impl EntityInputHandler for Surface {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.marked.encode_utf16().count();
        self.caret.map(|_| UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let end = self.marked.encode_utf16().count();
        (end > 0).then_some(0..end)
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        let text = std::mem::take(&mut self.marked);
        if !text.is_empty() {
            self.tell("Input.insertText", json!({"text": text}));
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.marked.clear();
        self.tell("Input.insertText", json!({"text": text}));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        text.clone_into(&mut self.marked);
        let end = text.encode_utf16().count();
        let selected = selected.unwrap_or(end..end);
        let text = json!({"text": text, "selectionStart": selected.start,
            "selectionEnd": selected.end});
        self.tell("Input.imeSetComposition", text);
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let caret = self.caret?;
        Some(Bounds::new(bounds.origin + caret.origin, caret.size))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn cursors_have_the_names_of_css() {
        for (name, style) in [
            ("pointer", CursorStyle::PointingHand),
            ("text", CursorStyle::IBeam),
            ("default", CursorStyle::Arrow),
            ("col-resize", CursorStyle::ResizeColumn),
            ("", CursorStyle::Arrow),
        ] {
            assert_eq!(cursor(name), style, "{name}");
        }
        assert_eq!(button(MouseButton::Right), Some(("right", 2)));
        assert_eq!(
            button(MouseButton::Navigate(gpui::NavigationDirection::Back)),
            None
        );
    }
}
