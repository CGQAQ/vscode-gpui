//! A bar of items that the keyboard can reach one by one.
use super::*;
use gpui::{Div, Stateful, div, px, rgb};
use std::{cell::RefCell, rc::Rc};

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
}

impl Bar {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            at: None,
            scroll: Default::default(),
            items: RefCell::default(),
        }
    }

    /// `room` keeps the frame of an item away from its text.
    pub fn draw(&self, color: u32, room: f32, w: &Window) -> Items<'_> {
        self.items.borrow_mut().clear();
        Items {
            bar: self,
            room,
            ring: self.focus.is_focused(w).then_some(color),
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

    pub(super) fn step(&mut self, step: Step) {
        let count = self.items.get_mut().len();
        let at = self.position();
        self.select(match step {
            Step::Next => turn(at, count, false),
            Step::Previous => turn(at, count, true),
            Step::First => Some(0),
            Step::Last => count.checked_sub(1),
        });
    }

    fn action(&self) -> Option<Run> {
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
}

impl Items<'_> {
    pub fn add(
        &self,
        id: impl Into<SharedString>,
        item: Div,
        run: Option<Run>,
        cx: &mut Context<Workbench>,
    ) -> Stateful<Div> {
        self.add_at(f64::INFINITY, id, item, run, cx)
    }

    /// Items with a higher order come first, whenever they were added.
    pub fn add_at(
        &self,
        order: f64,
        id: impl Into<SharedString>,
        mut item: Div,
        run: Option<Run>,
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
        item.id(id)
            .when_some(run, |item, run| {
                item.cursor_pointer()
                    .on_click(cx.listener(move |app, _, w, cx| run(app, w, cx)))
            })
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

fn outline(color: u32) -> Div {
    div()
        .absolute()
        .inset_0()
        .border_1()
        .border_color(rgb(color))
}

impl Workbench {
    fn press(&mut self, run: Run, w: &mut Window, cx: &mut Context<Self>) {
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
            if let Some(run) = self.parts.status.action() {
                self.press(run, w, cx);
            }
        } else if let Some((id, _)) = STATUS_KEYS.iter().find(|(_, keys)| *keys == key)
            && !self.takes_key(id, stroke, w, cx)
        {
            cx.stop_propagation();
            self.part_command(id, w, cx);
        }
    }

    pub(in crate::workbench) fn activity_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let bar = &mut self.parts.activity;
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
