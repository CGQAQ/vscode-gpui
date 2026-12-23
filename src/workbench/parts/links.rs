//! Buttons and links that Tab reaches, and where menus open without a mouse.
use super::*;
use gpui::{Div, Pixels, Point, ScrollHandle, Stateful};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

#[derive(Default)]
pub(in crate::workbench) struct Links {
    all: RefCell<HashMap<SharedString, FocusHandle>>,
    /// The one with the keyboard. A click with the mouse needs no frame.
    at: Option<FocusHandle>,
    /// The one that just got the keyboard. It may be out of sight.
    reached: Option<SharedString>,
    scrolls: RefCell<HashMap<String, ScrollHandle>>,
    /// The lower left corner of what has the keyboard. Menus open there.
    corner: Rc<Cell<Point<Pixels>>>,
    lost: Option<gpui::Subscription>,
}

impl Links {
    pub fn focus(&self, id: SharedString, cx: &App) -> FocusHandle {
        let mut all = self.all.borrow_mut();
        let focus = all.entry(id);
        focus
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// Where the lines of an empty view are.
    pub fn scroll(&self, view: &str) -> ScrollHandle {
        let mut scrolls = self.scrolls.borrow_mut();
        scrolls.entry(view.to_owned()).or_default().clone()
    }

    /// Whether the keyboard has just come to this line, or to a link in it.
    pub fn enters(&self, line: &str) -> bool {
        let rest = self.reached.as_ref().and_then(|id| id.strip_prefix(line));
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    }

    /// Put this in what has the keyboard.
    pub fn mark(&self) -> gpui::AnyElement {
        let corner = self.corner.clone();
        gpui::canvas(
            move |bounds, _, _| corner.set(bounds.bottom_left()),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }
}

impl Workbench {
    pub(in crate::workbench) fn sync_links(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let links = &mut self.parts.links;
        let at = w.focused(cx).filter(|_| w.last_input_was_keyboard());
        let new = at.as_ref().filter(|at| links.at.as_ref() != Some(at));
        let all = links.all.get_mut().iter();
        links.reached = new.and_then(|at| {
            let mut all = all.filter(|(_, focus)| *focus == at);
            all.next().map(|(id, _)| id.clone())
        });
        links.at = at;
        if links.lost.is_some() {
            return;
        }
        links.lost = Some(cx.on_focus_lost(w, |app, w, cx| {
            // A button is gone after someone used it, for example because its
            // view has content now. The view keeps the keyboard.
            let ours = (app.parts.links.all.borrow().values()).any(|focus| focus.is_focused(w));
            if ours && let Some(focus) = w.focus_lost_restore_target(cx) {
                w.focus(&focus, cx);
            }
        }));
    }

    /// Let Tab reach something that already reacts to a click. Enter and Space
    /// then do the same.
    pub(in crate::workbench) fn reachable(
        &self,
        id: impl Into<SharedString>,
        item: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        let focus = self.parts.links.focus(id.into(), cx);
        let shown = self.parts.links.at.as_ref() == Some(&focus);
        item.track_focus(&focus).when(shown, |item| {
            let color = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
            // Around it, because many buttons have the same color.
            (item.relative())
                .child(bar::outline(color).inset(gpui::px(-3.)))
                .child(self.parts.links.mark())
        })
    }

    /// Whether a link has the keyboard. It may be longer than one row.
    pub(in crate::workbench) fn reached(&self, id: &SharedString) -> bool {
        let all = self.parts.links.all.borrow();
        self.parts.links.at.is_some() && all.get(id) == self.parts.links.at.as_ref()
    }

    /// Where a menu opens: at the pointer, or at what has the keyboard.
    pub(in crate::workbench) fn menu_point(&self, w: &Window) -> Point<Pixels> {
        match w.last_input_was_keyboard() {
            true => self.parts.links.corner.get(),
            false => w.mouse_position(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_knows_its_links() {
        let reached = Some("empty-view-box-1-3".into());
        let links = Links {
            reached,
            ..Default::default()
        };
        assert!(links.enters("empty-view-box-1") && links.enters("empty-view-box-1-3"));
        assert!(!links.enters("empty-view-box-2") && !links.enters("empty-view-box-1-"));
        assert!(!Links::default().enters("empty-view-box-1"));
    }
}
