//! A whole group is dragged by the empty part of its tab bar, or by its title
//! if that shows one editor only. Files and groups can also leave the window.
use super::drop_area::Dragged;
use super::file_drop::{FileDrag, Files};
use super::tab_drag::{copies_tab, is_inside};
use super::*;
use editor_layout::Direction;
use gpui::DragMoveEvent;

#[derive(Clone)]
pub(in crate::workbench) struct GroupDrag {
    owner: gpui::EntityId,
    /// The numbers of groups change while others close.
    group: u64,
    title: SharedString,
}

/// What is dragged and not above the window that it comes from.
pub(in crate::workbench) enum Outside {
    Group(GroupDrag),
    Files(Files),
}

impl GroupDrag {
    pub fn index(&self, app: &Workbench, owner: gpui::EntityId) -> Option<usize> {
        app.groups
            .with_id(self.group)
            .filter(|_| owner == self.owner)
    }

    pub fn is(&self, group: u64) -> bool {
        self.group == group
    }

    /// Whether the editors stay where they are too. A group without any that
    /// can be copied always moves.
    pub fn copies(&self, app: &Workbench, modifiers: gpui::Modifiers) -> bool {
        let group = app.groups.with_id(self.group);
        let mut tabs = group
            .map_or(&[][..], |group| app.groups.indices(group))
            .iter();
        copies_tab(modifiers, 0, 1, tabs.any(|&ix| app.can_duplicate(ix)))
    }
}

impl Render for GroupDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        div()
            .max_w(px(240.))
            .truncate()
            .text_size(px(12.))
            .px(px(10.))
            .py(px(4.))
            .rounded(px(3.))
            .raised(colors)
            .bg(rgb(colors.tab))
            .text_color(rgb(colors.tab_text))
            .border_1()
            .border_color(theme::line(cx, "tab.dragAndDropBorder"))
            .child(self.title.clone())
    }
}

/// The name of the active editor, and how many go with it.
fn title(name: String, count: usize) -> String {
    match count {
        0 | 1 => name,
        count => format!("{name} (+{})", count - 1),
    }
}

impl Workbench {
    /// What moves the group when it is dragged.
    pub(super) fn drag_group(
        &self,
        place: Stateful<Div>,
        group: usize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        // The one above the others belongs there.
        if self.groups.is_above(group) {
            return place;
        }
        let shown = self.groups.selected(group);
        let name = shown.map_or_else(|| say("Editor").to_owned(), |ix| self.tab_name(ix));
        let count = match self.tab_mode() {
            "multiple" => self.groups.indices(group).len(),
            _ => 1,
        };
        let drag = GroupDrag {
            owner: cx.entity_id(),
            group: self.groups.id(group),
            title: title(name, count).into(),
        };
        place.on_drag(drag, |item, offset, w, cx| {
            let name = cx.new(|_| item.clone());
            cx.new(|_| carry::Ghost::new(name, offset, w))
        })
    }

    /// Drop a group on another one, or beside one.
    pub(super) fn drop_group(
        &mut self,
        drag: &GroupDrag,
        target: usize,
        side: Option<Direction>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(source) = drag.index(self, cx.entity_id()) {
            let copies = drag.copies(self, w.modifiers());
            self.place_group(source, target, side, copies, w, cx);
        }
    }

    pub(in crate::workbench) fn place_group(
        &mut self,
        source: usize,
        target: usize,
        side: Option<Direction>,
        copies: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let groups = &mut self.groups;
        // Only a copy goes beside its own group.
        if target >= groups.len() || source == target && !(copies && side.is_some()) {
            return;
        }
        self.resizing = None;
        let id = groups.id(source);
        let near = groups.window_of(source) == groups.window_of(target);
        if let Some(side) = side.filter(|_| near && !copies && !groups.is_above(target)) {
            groups.select_group(source);
            groups.move_focused_group(target, side);
            return self.focus_group_at(self.groups.focused(), w, cx);
        }
        let place = match side {
            Some(_) => self.group_beside(target, side),
            None => (target, groups.indices(target).len()),
        };
        if let Some(source) = self.groups.with_id(id) {
            self.join_groups(source, place, copies, w, cx);
        }
    }

    /// Notice when a group or files leave the window, and where they are
    /// dropped then. The pointer belongs to this window until the button is up.
    pub(super) fn watch_dragged_others(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        root.on_drag_move(cx.listener(|app, event: &DragMoveEvent<GroupDrag>, w, cx| {
            let drag = event.drag(cx);
            let ours = drag.index(app, cx.entity_id()).is_some();
            let outside = ours.then(|| Outside::Group(drag.clone()));
            app.move_outside(&event.event, outside, Dragged::Group, w, cx);
        }))
        .on_drag_move(cx.listener(|app, event: &DragMoveEvent<FileDrag>, w, cx| {
            let drag = event.drag(cx);
            let ours = drag.owner == cx.entity_id();
            let outside = ours.then(|| Outside::Files(drag.files()));
            app.move_outside(&event.event, outside, Dragged::Files, w, cx);
            // On macOS, GPUI takes them out.
            let files = || system_drag::on_disk(event.drag(cx).paths());
            system_drag::leave(event.event.position, w, cx, files);
        }))
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|app, event: &gpui::MouseUpEvent, w, cx| {
                let Some(drag) = app.drag_outside.take() else {
                    return;
                };
                if !cx.has_active_drag() || is_inside(event.position, w) {
                    return;
                }
                match drag {
                    Outside::Group(drag) => {
                        if let Some(group) = drag.index(app, cx.entity_id()) {
                            let copies = drag.copies(app, event.modifiers);
                            app.drop_group_outside(group, copies, event.position, w, cx);
                        }
                    }
                    Outside::Files(files) => app.drop_files_outside(files, w, cx),
                }
            }),
        )
    }

    fn move_outside(
        &mut self,
        mouse: &gpui::MouseMoveEvent,
        drag: Option<Outside>,
        what: Dragged,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drag_outside = drag.filter(|_| !is_inside(mouse.position, w));
        if self.drag_outside.is_some() {
            self.drag_over_others(mouse.position, mouse.modifiers, what, w, cx);
        } else if self.marks_elsewhere(w) {
            self.mark_drop(None, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::title;

    #[test]
    fn the_title_counts_the_other_editors() {
        assert_eq!(title("a.rs".into(), 1), "a.rs");
        assert_eq!(title("a.rs".into(), 4), "a.rs (+3)");
        assert_eq!(title("Editor".into(), 0), "Editor");
    }
}
