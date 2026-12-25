//! Clicks where a group shows no editor.
use super::*;
use std::{cell::Cell, rc::Rc};

impl Workbench {
    /// A double click makes a new file there.
    pub(super) fn new_on_space(
        &self,
        space: Stateful<Div>,
        group: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        space.on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
            if event.click_count() == 2 {
                app.new_in_group(group, w, cx);
            }
        }))
    }

    /// The room below the bar of an empty group. A middle click there closes
    /// the group.
    pub(super) fn empty_space(&self, group: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let space = div().id(("empty-rest", group)).w_full().flex_1();
        self.new_on_space(space, group, cx).on_mouse_up(
            MouseButton::Middle,
            cx.listener(move |app, _, w, cx| app.close_empty_group(group, w, cx)),
        )
    }

    /// The start page without a tab stands for an empty group, but its texts
    /// and links don't.
    pub(super) fn around_start(
        &self,
        page: Stateful<Div>,
        content: Div,
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, Div) {
        let taken = Rc::new(Cell::new(gpui::Bounds::default()));
        let known = taken.clone();
        let note = gpui::canvas(move |area, _, _| known.set(area), |_, _, _, _| {});
        let page = page.on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
            if event.click_count() == 2 && !taken.get().contains(&event.position()) {
                app.new_in_group(app.groups.focused(), w, cx);
            }
        }));
        let note = note.absolute().inset_0();
        (page, content.relative().child(note))
    }
}
