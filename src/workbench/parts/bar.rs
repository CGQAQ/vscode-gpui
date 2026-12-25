//! A bar of items that the keyboard can reach one by one.
use super::*;
use gpui::{Div, Role, Stateful, div, px, rgb};
use std::{cell::RefCell, rc::Rc};
#[cfg(feature = "smoke")]
use {
    gpui::{Bounds, Pixels, canvas},
    std::collections::HashMap,
};

pub(in crate::workbench) type Run =
    Rc<dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)>;

/// What a click or Enter does with an item.
pub(in crate::workbench) fn run(
    act: impl Fn(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
) -> Option<Run> {
    Some(Rc::new(act))
}

struct Item {
    order: f64,
    id: SharedString,
    run: Option<Run>,
}

/// Drawing the bar lists its items, so the keys take the same way as the eye.
pub(in crate::workbench) struct Bar {
    pub focus: FocusHandle,
    pub at: Option<SharedString>,
    pub scroll: gpui::ScrollHandle,
    items: RefCell<Vec<Item>>,
    /// Where the items were drawn.
    #[cfg(feature = "smoke")]
    pub places: Rc<RefCell<HashMap<SharedString, Bounds<Pixels>>>>,
}

impl Bar {
    pub(in crate::workbench) fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            at: None,
            scroll: Default::default(),
            items: RefCell::default(),
            #[cfg(feature = "smoke")]
            places: Default::default(),
        }
    }

    /// `room` keeps the frame of an item away from its text.
    pub fn draw(&self, color: u32, room: f32, w: &Window) -> Items<'_> {
        self.items.borrow_mut().clear();
        #[cfg(feature = "smoke")]
        self.places.borrow_mut().clear();
        Items {
            bar: self,
            room,
            ring: self.focus.is_focused(w).then_some(color),
            lit: None,
        }
    }

    fn position(&self) -> Option<usize> {
        let at = self.at.as_ref()?;
        self.items.borrow().iter().position(|item| item.id == *at)
    }

    /// Whether an item has the keyboard, and not just the bar.
    pub fn selected(&self) -> bool {
        self.position().is_some()
    }

    fn select(&mut self, at: Option<usize>) {
        let items = self.items.get_mut();
        self.at = at.and_then(|at| items.get(at)).map(|item| item.id.clone());
    }

    pub(in crate::workbench) fn step(&mut self, step: Step) {
        let count = self.items.get_mut().len();
        let at = self.position();
        self.select(match step {
            Step::Next => turn(at, count, false),
            Step::Previous => turn(at, count, true),
            Step::First => Some(0),
            Step::Last => count.checked_sub(1),
        });
    }

    pub(super) fn action(&self) -> Option<Run> {
        self.items.borrow().get(self.position()?)?.run.clone()
    }

    #[cfg(feature = "smoke")]
    pub fn ids(&self) -> Vec<SharedString> {
        let items = self.items.borrow();
        items.iter().map(|item| item.id.clone()).collect()
    }
}

/// The bar while it is drawn.
pub(in crate::workbench) struct Items<'a> {
    bar: &'a Bar,
    room: f32,
    ring: Option<u32>,
    lit: Option<Lit>,
}

/// An item that does something, below the pointer.
#[derive(Clone, Copy)]
pub(in crate::workbench) struct Lit {
    pub back: u32,
    pub text: u32,
    /// While it is pressed.
    pub down: gpui::Rgba,
}

impl Items<'_> {
    /// How items look below the pointer.
    pub fn lit(self, lit: Lit) -> Self {
        Self {
            lit: Some(lit),
            ..self
        }
    }

    pub fn add(
        &self,
        id: impl Into<SharedString>,
        item: Div,
        run: Option<Run>,
        cx: &mut Context<Workbench>,
    ) -> Stateful<Div> {
        self.add_at(f64::INFINITY, id, item, run, cx)
    }

    /// Items with a higher order come first, whenever they were added. Give
    /// each a name, or a screen reader has nothing to read.
    pub fn add_at(
        &self,
        order: f64,
        id: impl Into<SharedString>,
        item: Div,
        run: Option<Run>,
        cx: &mut Context<Workbench>,
    ) -> Stateful<Div> {
        self.add_lit(order, id, item, run, self.lit, cx)
    }

    /// An item with a look of its own below the pointer.
    pub fn add_lit(
        &self,
        order: f64,
        id: impl Into<SharedString>,
        mut item: Div,
        run: Option<Run>,
        lit: Option<Lit>,
        cx: &mut Context<Workbench>,
    ) -> Stateful<Div> {
        if self.room > 0. && item.style().padding.left.is_none() {
            item = item.px(px(self.room));
        }
        let id = id.into();
        let ring = (self.ring).filter(|_| self.bar.at.as_ref() == Some(&id));
        self.bar.items.borrow_mut().push(Item {
            order,
            id: id.clone(),
            run: run.clone(),
        });
        #[cfg(feature = "smoke")]
        let item = {
            let (id, places) = (id.clone(), self.bar.places.clone());
            let tell = move |bounds, _: &mut Window, _: &mut App| {
                places.borrow_mut().insert(id, bounds);
            };
            let area = canvas(tell, |_, (), _, _| {}).absolute().inset_0();
            item.relative().child(area)
        };
        let role = match run {
            Some(_) => Role::Button,
            // The name of a `Label` would be its value.
            None => Role::Paragraph,
        };
        item.id(id)
            .role(role)
            .when(ring.is_some(), |item| item.aria_active_descendant())
            .when_some(run, |item, run| {
                item.cursor_pointer()
                    .on_click(cx.listener(move |app, _, w, cx| run(app, w, cx)))
                    .when_some(lit, |item, lit| {
                        item.hover(|s| s.bg(rgb(lit.back)).text_color(rgb(lit.text)))
                            .active(|s| s.bg(lit.down))
                    })
            })
            .when_some(ring, |item, color| item.relative().child(outline(color)))
    }

    /// An item with its own click. `run` does the same for Enter. It needs a
    /// role and a name, too.
    pub fn known(
        &self,
        id: impl Into<SharedString>,
        item: Stateful<Div>,
        run: Option<Run>,
    ) -> Stateful<Div> {
        let id = id.into();
        let ring = (self.ring).filter(|_| self.bar.at.as_ref() == Some(&id));
        self.bar.items.borrow_mut().push(Item {
            order: f64::INFINITY,
            id,
            run,
        });
        item.when(ring.is_some(), |item| item.aria_active_descendant())
            .when_some(ring, |item, color| item.relative().child(outline(color)))
    }

    /// Call this after the last item. The frame shows that the bar itself has
    /// the keyboard.
    pub fn finish(self) -> Option<Div> {
        let mut items = self.bar.items.borrow_mut();
        items.sort_by(|a, b| b.order.total_cmp(&a.order));
        let inside = items
            .iter()
            .any(|item| Some(&item.id) == self.bar.at.as_ref());
        self.ring.filter(|_| !inside).map(outline)
    }
}

pub(super) fn outline(color: u32) -> Div {
    div()
        .absolute()
        .inset_0()
        .border_1()
        .border_color(rgb(color))
}

impl Workbench {
    pub(in crate::workbench) fn bar_at(&self, side: Side) -> &Bar {
        match side {
            Side::Primary => &self.parts.activity,
            Side::Secondary => &self.parts.others,
            Side::Panel => &self.parts.tabs,
        }
    }

    fn bar_mut(&mut self, side: Side) -> &mut Bar {
        match side {
            Side::Primary => &mut self.parts.activity,
            Side::Secondary => &mut self.parts.others,
            Side::Panel => &mut self.parts.tabs,
        }
    }

    /// The keyboard starts at the name that is open.
    pub(in crate::workbench) fn sync_bars(&mut self, w: &Window) {
        for side in [Side::Secondary, Side::Panel] {
            if self.bar_at(side).focus.is_focused(w) && !self.bar_at(side).selected() {
                let shown = self.shown_place(side).map(SharedString::from);
                self.bar_mut(side).at = shown;
            }
        }
        let mut sides = Side::ALL.into_iter();
        self.parts.links.bar = sides.find(|side| self.bar_at(*side).focus.is_focused(w));
        // Names without room in the secondary side bar only scroll.
        let bar = &self.parts.others;
        if bar.focus.is_focused(w)
            && let Some(at) = &bar.at
        {
            let mut places = self.bar(Side::Secondary).into_iter();
            if let Some(ix) = places.position(|id| id == **at) {
                self.secondary.tabs.scroll_to_item(ix);
                bar.scroll.scroll_to_item(ix);
            }
        }
    }

    pub(super) fn press(&mut self, run: Run, w: &mut Window, cx: &mut Context<Self>) {
        run(self, w, cx);
        cx.notify();
    }

    pub(in crate::workbench) fn status_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stroke = &event.keystroke;
        if stroke.modifiers.modified() {
            return;
        }
        let key = stroke.key.as_str();
        if matches!(key, "enter" | "space") {
            cx.stop_propagation();
            if let Some(run) = self.status_items_of(w).action() {
                self.press(run, w, cx);
            }
        } else if let Some((id, _)) = STATUS_KEYS.iter().find(|(_, keys)| *keys == key)
            && !self.takes_key(id, stroke, w, cx)
        {
            cx.stop_propagation();
            self.part_command(id, w, cx);
        }
    }

    /// The keys of the icons and names at the top of a part.
    pub(in crate::workbench) fn bar_key(
        &mut self,
        side: Side,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.bar_at(side).focus.is_focused(w) {
            return;
        }
        if menu_key::opens(&event.keystroke) {
            cx.stop_propagation();
            return self.bar_item_menu(side, w, cx);
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let bar = self.bar_mut(side);
        let count = bar.items.get_mut().len();
        let at = bar.position();
        match event.keystroke.key.as_str() {
            "down" | "right" => bar.select(match at {
                Some(at) if at + 1 == count => Some(at),
                at => turn(at, count, false),
            }),
            "up" | "left" => bar.select(match at {
                Some(0) => Some(0),
                at => turn(at, count, true),
            }),
            "home" => bar.step(Step::First),
            "end" => bar.step(Step::Last),
            "escape" => self.focus_editor(w, cx),
            "enter" | "space" => {
                if let Some(run) = bar.action() {
                    self.press(run, w, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}
