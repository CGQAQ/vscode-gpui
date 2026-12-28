//! An editor can be moved while a drag is in progress by an extension.
//! Resolve it by the same identity as the extension host, never a stale index.
use super::terminal_drag::TerminalDrag;
use super::*;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone)]
pub(in crate::workbench) struct TabDrag {
    owner: gpui::EntityId,
    /// The tab under the pointer.
    id: String,
    /// All tabs that are dragged, from the moment when that begins. What is
    /// chosen can change while a tab opens below the pointer.
    ids: Rc<RefCell<Vec<String>>>,
    title: String,
    /// The window that has the pointer.
    window: Option<gpui::WindowId>,
}

// Like VS Code's tab strip, always move single-instance editors and
// reorder within a group, even if the copy modifier is held.
pub(in crate::workbench) fn copies_tab(
    modifiers: gpui::Modifiers,
    source: usize,
    target: usize,
    can_copy: bool,
) -> bool {
    let copy = if cfg!(target_os = "macos") {
        modifiers.alt
    } else {
        modifiers.control
    };
    copy && can_copy && source != target
}

pub(in crate::workbench) fn is_inside(at: gpui::Point<gpui::Pixels>, w: &Window) -> bool {
    gpui::Bounds::new(Default::default(), w.viewport_size()).contains(&at)
}

impl TabDrag {
    pub(super) fn index(&self, app: &Workbench, owner: gpui::EntityId) -> Option<usize> {
        let mut tabs = app.tabs.iter();
        tabs.position(|tab| owner == self.owner && tab.tab_id() == self.id)
    }

    /// The dragged tabs that are still open. The one under the pointer is the
    /// first.
    pub(super) fn tabs(&self, app: &Workbench, owner: gpui::EntityId) -> Vec<usize> {
        let first = self.index(app, owner);
        let ids = self.ids.borrow();
        let find = |id: &String| app.tabs.iter().position(|tab| tab.tab_id() == *id);
        let others = ids.iter().filter_map(find).filter(|ix| Some(*ix) != first);
        first.into_iter().chain(others).collect()
    }

    /// The group that would lose all of its tabs.
    pub(super) fn empties(
        &self,
        app: &Workbench,
        owner: gpui::EntityId,
        modifiers: gpui::Modifiers,
    ) -> Option<usize> {
        let tabs = self.tabs(app, owner);
        let can_copy = tabs.iter().any(|ix| app.can_duplicate(*ix));
        let group = app.groups.group_of(*tabs.first()?)?;
        let mut all = app.groups.indices(group).iter();
        // A copy leaves the editor there as well.
        let leaves = !copies_tab(modifiers, 0, 1, can_copy);
        (leaves && all.all(|ix| tabs.contains(ix))).then_some(group)
    }
}

impl Render for TabDrag {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        // Other windows don't know where the pointer is.
        if self.window != Some(w.window_handle().window_id()) {
            return div();
        }
        div()
            .max_w(px(240.))
            .truncate()
            .text_size(px(13.))
            .px(px(12.))
            .py(px(6.))
            .rounded(px(3.))
            .raised(colors)
            .bg(rgb(colors.tab))
            .text_color(rgb(colors.tab_text))
            .border_1()
            .border_color(theme::line(cx, "tab.dragAndDropBorder"))
            .child(self.title.clone())
    }
}

impl Workbench {
    /// See a dragged tab leave the window, and where it is dropped then. The
    /// pointer belongs to this window until the button is up.
    pub(super) fn watch_dragged_tab(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        root.on_drag_move(
            cx.listener(|app, event: &gpui::DragMoveEvent<TabDrag>, w, cx| {
                let inside = is_inside(event.event.position, w);
                app.tab_outside = (!inside).then(|| event.drag(cx).clone());
                let ours = event.drag(cx).index(app, cx.entity_id()).is_some();
                if ours && !inside {
                    let mouse = &event.event;
                    app.drag_over_windows(mouse.position, mouse.modifiers, w, cx);
                    // Unless a new window opens there, other programs get the
                    // files.
                    if !app.opens_in_window(mouse.modifiers) {
                        let tabs = event.drag(cx).tabs(app, cx.entity_id());
                        let files = tabs.iter().filter_map(|&ix| app.tabs[ix].path());
                        let files: Vec<_> = files.map(Path::to_owned).collect();
                        system_drag::leave(mouse.position, w, cx, || system_drag::on_disk(&files));
                    }
                } else if app.marks_elsewhere(w) {
                    app.mark_drop(None, cx);
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|app, event: &gpui::MouseUpEvent, w, cx| {
                let Some(drag) = app.tab_outside.take() else {
                    return;
                };
                if !cx.has_active_drag() || is_inside(event.position, w) {
                    return;
                }
                let tabs = drag.tabs(app, cx.entity_id());
                if !tabs.is_empty() {
                    app.drop_between_windows(&tabs, event.position, w, cx);
                }
            }),
        )
        .map(|root| self.watch_dragged_terminal(root, cx))
    }

    /// `along` names the other tabs that go with this one, which it can be
    /// one of.
    pub(super) fn drag_tab_row(
        &self,
        row: Stateful<Div>,
        ix: usize,
        along: fn(&Self, usize) -> Vec<usize>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let drag = TabDrag {
            owner: cx.entity_id(),
            id: self.tabs[ix].tab_id(),
            ids: Default::default(),
            title: self.tab_name(ix),
            window: None,
        };
        let view = cx.weak_entity();
        row.on_drag(drag, move |item, _, w, cx| {
            let ids = view.upgrade().map_or(vec![], |view| {
                let app = view.read(cx);
                let ix = item.index(app, view.entity_id());
                let tabs = ix.map_or(vec![], |ix| along(app, ix)).into_iter();
                tabs.map(|ix| app.tabs[ix].tab_id()).collect()
            });
            let title = match ids.iter().filter(|id| **id != item.id).count() {
                0 => item.title.clone(),
                more => format!("{} + {more}", item.title),
            };
            item.ids.replace(ids);
            let window = Some(w.window_handle().window_id());
            cx.new(|_| TabDrag {
                window,
                title,
                ..item.clone()
            })
        })
    }

    /// A row of Open Editors takes tabs before or after its own. A group
    /// takes them at its start.
    pub(super) fn tab_row_target(
        &self,
        row: Stateful<Div>,
        group: usize,
        slot: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !cx.has_active_drag() || self.open_editors_sorted() {
            return row;
        }
        let mark = theme::line(cx, "list.dropBetweenBackground");
        row.children([false, true].map(|after| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(relative(0.5))
                .map(|s| if after { s.bottom_0() } else { s.top_0() })
                .drag_over::<TabDrag>(move |s, _, _, _| {
                    let s = s.border_color(mark);
                    if after || slot.is_none() {
                        s.border_b_2()
                    } else {
                        s.border_t_2()
                    }
                })
                .on_drop(cx.listener(move |app, drag: &TabDrag, w, cx| {
                    let slot = slot.map_or(0, |slot| slot + usize::from(after));
                    app.drop_tab(drag, group, slot, w, cx);
                }))
        }))
    }

    pub(super) fn draggable_tab(
        &self,
        row: Stateful<Div>,
        ix: usize,
        group: usize,
        slot: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mark = theme::line(cx, "tab.dragAndDropBorder");
        self.drag_tab_row(row, ix, Self::together, cx)
            .when(cx.has_active_drag(), |tab| {
                tab.children([false, true].map(|after| {
                    let mark = move |s: gpui::StyleRefinement| {
                        let s = s.border_color(mark);
                        if after {
                            s.border_r_2()
                        } else {
                            s.border_l_2()
                        }
                    };
                    let slot = slot + usize::from(after);
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .w(relative(0.5))
                        .map(|s| if after { s.right_0() } else { s.left_0() })
                        .drag_over::<TabDrag>(move |s, _, _, _| mark(s))
                        .drag_over::<TerminalDrag>(move |s, _, _, _| mark(s))
                        .on_drop(cx.listener(move |app, drag: &TabDrag, w, cx| {
                            app.drop_tab(drag, group, slot, w, cx);
                        }))
                        .on_drop(cx.listener(move |app, drag: &TerminalDrag, w, cx| {
                            app.terminals_on_group(drag, group, None, Some(slot), w, cx);
                        }))
                }))
            })
    }

    pub(super) fn drop_tab(
        &mut self,
        drag: &TabDrag,
        group: usize,
        slot: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if group >= self.groups.len() || slot > self.groups.indices(group).len() {
            return;
        }
        // Read the modifier on release so it can change during the drag.
        let copies = copies_tab(w.modifiers(), 0, 1, true);
        let tabs = drag.tabs(self, cx.entity_id());
        self.put_tabs(&tabs, copies, group, Some(slot), w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::copies_tab;
    use gpui::Modifiers;

    #[test]
    fn only_the_platform_modifier_copies_between_groups() {
        let option = Modifiers {
            alt: true,
            ..Default::default()
        };
        let control = Modifiers {
            control: true,
            ..Default::default()
        };
        assert_eq!(copies_tab(option, 0, 1, true), cfg!(target_os = "macos"));
        assert_eq!(copies_tab(control, 0, 1, true), !cfg!(target_os = "macos"));
        assert!(!copies_tab(Modifiers::default(), 0, 1, true));
    }

    #[test]
    fn same_group_and_singleton_drops_always_move() {
        let modifiers = Modifiers {
            alt: true,
            control: true,
            ..Default::default()
        };
        assert!(copies_tab(modifiers, 2, 1, true));
        assert!(!copies_tab(modifiers, 2, 2, true));
        assert!(!copies_tab(modifiers, 2, 1, false));
    }
}
