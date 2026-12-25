//! The headers of views that open and close, without a mouse. Each one is a
//! stop for Tab, and the arrow keys go from one to the next in the same bar.
use super::*;
use crate::workbench::view_locations::Side;
use gpui::{
    Bounds, ClickEvent, Div, FocusHandle, InteractiveElement, Pixels, Point, Stateful,
    StatefulInteractiveElement,
};
use std::{
    cell::{Cell, RefCell},
    cmp::Ordering,
    rc::Rc,
};

struct Drawn {
    side: Side,
    focus: FocusHandle,
    corner: Rc<Cell<Point<Pixels>>>,
}

/// The headers that were drawn last.
#[derive(Default)]
pub(in crate::workbench) struct Headings(RefCell<Vec<Drawn>>);

impl Headings {
    /// Returns something for the header to have in it, which finds its place.
    pub fn add(&self, side: Side, focus: &FocusHandle) -> impl IntoElement + use<> {
        let corner = Rc::new(Cell::default());
        self.0.borrow_mut().push(Drawn {
            side,
            focus: focus.clone(),
            corner: corner.clone(),
        });
        let find = move |area: Bounds<Pixels>, _: &mut Window, _: &mut App| corner.set(area.origin);
        gpui::canvas(find, |_, _, _, _| {}).absolute().inset_0()
    }

    /// Before a new frame.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    pub fn has_keys(&self, w: &Window) -> bool {
        self.0.borrow().iter().any(|own| own.focus.is_focused(w))
    }

    /// The one before or after the one with the keyboard, in the same bar.
    pub fn beside(&self, down: bool, w: &Window) -> Option<FocusHandle> {
        let all = self.0.borrow();
        let here = all.iter().find(|own| own.focus.is_focused(w))?;
        let place = |own: &Drawn| {
            let corner = own.corner.get();
            (corner.y, corner.x)
        };
        let from = place(here);
        let others = all.iter().filter(|own| own.side == here.side);
        let next = match down {
            true => others
                .filter(|own| place(own) > from)
                .min_by(|a, b| place(a).partial_cmp(&place(b)).unwrap_or(Ordering::Equal)),
            false => others
                .filter(|own| place(own) < from)
                .max_by(|a, b| place(a).partial_cmp(&place(b)).unwrap_or(Ordering::Equal)),
        };
        next.map(|own| own.focus.clone())
    }
}

/// What a header is, and what it does.
pub(in crate::workbench) struct Heading<T> {
    pub id: SharedString,
    pub side: Side,
    pub open: bool,
    /// Gets the keyboard after a click.
    pub list: Option<FocusHandle>,
    pub toggle: T,
}

impl Workbench {
    /// Let the mouse and the keyboard open and close a view with its header.
    pub(in crate::workbench) fn view_heading<T>(
        &self,
        heading: Heading<T>,
        item: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div>
    where
        T: Fn(&mut Self, &mut Window, &mut Context<Self>) + Clone + 'static,
    {
        let Heading {
            id,
            side,
            open,
            list,
            toggle,
        } = heading;
        let focus = self.parts.links.focus(id.clone(), cx);
        let place = self.parts.headings.add(side, &focus);
        let press = toggle.clone();
        let item = item
            .relative()
            .child(place)
            .on_key_down(cx.listener(move |app, event: &KeyDownEvent, w, cx| {
                let key = &event.keystroke;
                // The buttons in a header have keys of their own.
                if !focus.is_focused(w) || key.modifiers.modified() {
                    return;
                }
                match &*key.key {
                    "enter" | "space" => press(app, w, cx),
                    "left" if open => press(app, w, cx),
                    "right" if !open => press(app, w, cx),
                    name @ ("up" | "down") => {
                        if let Some(next) = app.parts.headings.beside(name == "down", w) {
                            w.focus(&next, cx);
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
                // Enter and Space have done their work by then.
                if matches!(event, ClickEvent::Keyboard(_)) {
                    return;
                }
                toggle(app, w, cx);
                if let Some(list) = &list {
                    w.focus(list, cx);
                }
                cx.notify();
            }));
        self.whole_line(id, item, cx)
    }
}
