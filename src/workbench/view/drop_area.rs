//! Drop a tab, a group or files on an editor. The middle uses that group, and
//! an edge splits it.
use super::file_drop::{FileDrag, Files, Spot};
use super::group_drag::GroupDrag;
use super::held_keys::held_keys;
use super::tab_drag::TabDrag;
use super::terminal_drag::TerminalDrag;
use super::*;
use editor_layout::Direction::{self, Down, Left, Right, Up};
use gpui::{DragMoveEvent, ExternalPaths};
use std::any::TypeId;

/// What a drop at an edge does depends on this.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Dragged {
    Tab,
    Group,
    Files,
}

impl Dragged {
    fn of<T: 'static>() -> Self {
        let this = TypeId::of::<T>();
        if this == TypeId::of::<GroupDrag>() {
            Self::Group
        } else if [TypeId::of::<FileDrag>(), TypeId::of::<ExternalPaths>()].contains(&this) {
            Self::Files
        } else {
            Self::Tab
        }
    }

    /// How much of the width and of the height belongs to each edge.
    fn edges(self, beside: bool) -> [f32; 2] {
        match (self, beside) {
            (Self::Group, true) => [0.3, 0.1],
            (Self::Group, false) => [0.1, 0.3],
            _ => [0.1, 0.1],
        }
    }
}

/// The side that a drop at this point splits off. Sideways splits get the
/// larger area where the user prefers them.
fn side(at: [f32; 2], size: [f32; 2], beside: bool, edges: [f32; 2]) -> Option<Direction> {
    let [x, y] = [at[0] / size[0].max(1.), at[1] / size[1].max(1.)];
    let middle = |part: f32, edge: f32| part > edge && part < 1. - edge;
    if middle(x, edges[0]) && middle(y, edges[1]) {
        return None;
    }
    let sideways = if x < 1. / 3. {
        Some(Left)
    } else if x > 2. / 3. {
        Some(Right)
    } else {
        None
    };
    let upright = if y < 1. / 3. {
        Some(Up)
    } else if y > 2. / 3. {
        Some(Down)
    } else {
        None
    };
    if beside {
        sideways.or(Some(if y < 0.5 { Up } else { Down }))
    } else {
        upright.or(Some(if x < 0.5 { Left } else { Right }))
    }
}

/// Where a drag is right now.
#[derive(PartialEq)]
pub(in crate::workbench) struct Target {
    group: usize,
    side: Option<Direction>,
    /// Shift would put files into the text instead.
    inserts: bool,
}

impl Target {
    pub fn group(&self) -> usize {
        self.group
    }

    pub fn side(&self) -> Option<Direction> {
        self.side
    }
}

/// The group at a point of a grid, where that is inside of the group, and how
/// large the group is.
fn group_at(
    layout: &groups::Layout,
    mut at: [f32; 2],
    extent: [f32; 2],
) -> (usize, [f32; 2], [f32; 2]) {
    let groups::Layout::Split {
        stacked, children, ..
    } = layout
    else {
        return (0, at, extent);
    };
    let axis = usize::from(*stacked);
    let first = extent[axis] * layout.split_fraction(extent[axis].max(1.));
    let mut rest = extent;
    if at[axis] < first {
        rest[axis] = first;
        return group_at(&children[0], at, rest);
    }
    rest[axis] -= first;
    at[axis] -= first;
    let (group, at, size) = group_at(&children[1], at, rest);
    (children[0].count() + group, at, size)
}

impl Workbench {
    pub(super) fn drop_area(&self, group: usize, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !cx.has_active_drag() {
            return None;
        }
        let back = theme::line(cx, "editorGroup.dropBackground");
        let edge = theme::line(cx, "contrastActiveBorder");
        let target = self.drop_target.as_ref().filter(|to| to.group == group);
        let mark = target.map(|target| {
            let files = target.side.is_some() || !self.shows_text(group);
            div()
                .id(("drop-mark", group))
                .absolute()
                .bg(back)
                .border_2()
                .border_dashed()
                .border_color(edge)
                .map(|s| match target.side {
                    None => s.inset_0(),
                    Some(Left) => s.top_0().bottom_0().left_0().w(relative(0.5)),
                    Some(Right) => s.top_0().bottom_0().right_0().w(relative(0.5)),
                    Some(Up) => s.left_0().right_0().top_0().h(relative(0.5)),
                    Some(Down) => s.left_0().right_0().bottom_0().h(relative(0.5)),
                })
                .when(target.inserts, |s| s.child(insert_hint(cx)))
                .when(files, |s| {
                    s.on_drop(cx.listener(move |app, drag: &FileDrag, w, cx| {
                        app.drop_files(drag.files(), w, cx);
                    }))
                    .on_drop(cx.listener(
                        move |app, paths: &ExternalPaths, w, cx| {
                            app.drop_files(Files::from_outside(paths.paths()), w, cx);
                        },
                    ))
                })
        });
        let area = div()
            .id(("drop-area", group))
            .absolute()
            .inset_0()
            .on_drag_move(
                cx.listener(move |app, event: &DragMoveEvent<TabDrag>, _, cx| {
                    let drag = event.drag(cx);
                    if drag.index(app, cx.entity_id()).is_some() {
                        let held = event.event.modifiers;
                        let empty = drag.empties(app, cx.entity_id(), held);
                        app.track_drop(group, event, held, empty, cx);
                    }
                }),
            )
            .on_drag_move(
                cx.listener(move |app, event: &DragMoveEvent<GroupDrag>, _, cx| {
                    let drag = event.drag(cx);
                    let held = event.event.modifiers;
                    let copies = drag.copies(app, held);
                    let source = drag.index(app, cx.entity_id());
                    if source.is_some() {
                        app.track_drop(group, event, held, source.filter(|_| !copies), cx);
                    }
                }),
            )
            .on_drop(cx.listener(move |app, drag: &GroupDrag, w, cx| {
                if let Some(Target { group, side, .. }) = app.drop_target.take() {
                    app.drop_group(drag, group, side, w, cx);
                }
            }))
            .on_drag_move(
                cx.listener(move |app, event: &DragMoveEvent<FileDrag>, _, cx| {
                    app.track_drop(group, event, event.event.modifiers, None, cx);
                }),
            )
            .on_drag_move(
                cx.listener(move |app, event: &DragMoveEvent<ExternalPaths>, w, cx| {
                    app.track_drop(group, event, held_keys(w), None, cx);
                }),
            )
            .on_drag_move(
                cx.listener(move |app, event: &DragMoveEvent<TerminalDrag>, _, cx| {
                    app.track_drop(group, event, event.event.modifiers, None, cx);
                }),
            )
            .on_drop(cx.listener(move |app, drag: &TabDrag, w, cx| {
                app.drop_on_editor(drag, w, cx);
            }))
            .on_drop(cx.listener(move |app, drag: &TerminalDrag, w, cx| {
                if let Some(Target { group, side, .. }) = app.drop_target.take() {
                    app.resizing = None;
                    app.terminals_on_group(drag, group, side, None, w, cx);
                }
            }))
            .children(mark);
        Some(area)
    }

    /// `empty` is the group that would lose all of its tabs, or that moves itself.
    fn track_drop<T: 'static>(
        &mut self,
        group: usize,
        event: &DragMoveEvent<T>,
        modifiers: gpui::Modifiers,
        empty: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let point = event.event.position;
        let what = Dragged::of::<T>();
        let next = event.bounds.contains(&point).then(|| {
            let offset = point - event.bounds.origin;
            let size = event.bounds.size;
            let side = self.drop_side(
                [offset.x.into(), offset.y.into()],
                [size.width.into(), size.height.into()],
                modifiers,
                what,
            );
            let inserts = what == Dragged::Files && side.is_none() && self.can_insert(group);
            Target {
                group,
                side,
                inserts,
            }
        });
        // All editors of a group have nowhere to go inside it.
        let next = next.filter(|target| match what {
            Dragged::Files => !(target.inserts && modifiers.shift && self.takes_dropped(group)),
            Dragged::Tab | Dragged::Group => empty != Some(group),
        });
        // Another group may have claimed the pointer already.
        let mine = (self.drop_target.as_ref()).is_some_and(|known| known.group == group);
        if next.is_some() || mine {
            self.mark_drop(next, cx);
        }
    }

    pub(in crate::workbench) fn mark_drop(&mut self, next: Option<Target>, cx: &mut Context<Self>) {
        if self.drop_target != next {
            self.drop_target = next;
            cx.notify();
        }
    }

    /// The side of a group that a drop splits off.
    fn drop_side(
        &self,
        at: [f32; 2],
        size: [f32; 2],
        modifiers: gpui::Modifiers,
        what: Dragged,
    ) -> Option<Direction> {
        let flip = if cfg!(target_os = "macos") {
            modifiers.shift
        } else {
            modifiers.alt
        };
        let splits = self.settings.get("workbench.editor.splitOnDragAndDrop", "") != false;
        let beside = self
            .settings
            .get("workbench.editor.openSideBySideDirection", "")
            != "down";
        // Shift inserts dropped files into the text instead.
        let inserts = what == Dragged::Files && modifiers.shift && self.drops_into_text();
        let splits = splits != flip && !inserts;
        side(at, size, beside, what.edges(beside)).filter(|_| splits)
    }

    /// Whether Shift puts files into what this group shows.
    fn can_insert(&self, group: usize) -> bool {
        let shown = self.groups.selected(group);
        let is_terminal = shown.is_some_and(|ix| self.tab_terminal(ix).is_some());
        self.drops_into_text() && (is_terminal || self.takes_dropped(group))
    }

    /// Where a tab goes at a point of the window that is looked at. That one
    /// gets no events while the pointer belongs to another window.
    pub(in crate::workbench) fn drop_target_at(
        &self,
        at: gpui::Point<gpui::Pixels>,
        modifiers: gpui::Modifiers,
        what: Dragged,
        w: &Window,
    ) -> Option<Target> {
        let area = (self.other_layout()).unwrap_or_else(|| self.panel_layout(w));
        let at = [
            f32::from(at.x) - area.origin[0],
            f32::from(at.y) - area.origin[1],
        ];
        let inside = |axis: usize| (0.0..area.editor[axis]).contains(&at[axis]);
        if !(inside(0) && inside(1)) {
            return None;
        }
        let (group, at, size) = if self.groups.maximized() {
            (self.groups.main(), at, area.editor)
        } else {
            let (group, at, size) = group_at(&self.groups.layout, at, area.editor);
            (self.groups.grid().start + group, at, size)
        };
        let tabs = match self.tab_mode() {
            "none" => 0.,
            _ => self.tab_style().height,
        };
        let side = (at[1] >= tabs)
            .then(|| {
                self.drop_side(
                    [at[0], at[1] - tabs],
                    [size[0], size[1] - tabs],
                    modifiers,
                    what,
                )
            })
            .flatten();
        Some(Target {
            group,
            side,
            inserts: false,
        })
    }

    /// A text editor takes files itself, so that Shift can insert them.
    fn shows_text(&self, group: usize) -> bool {
        self.groups
            .selected(group)
            .is_some_and(|ix| matches!(self.tabs[ix], Tab::Doc(_) | Tab::Linked(_)))
    }

    /// Whether something can be inserted here, also into a cell.
    fn takes_dropped(&self, group: usize) -> bool {
        let shown = self.groups.selected(group);
        self.shows_text(group) || shown.is_some_and(|ix| self.tabs[ix].book().is_some())
    }

    fn drop_on_editor(&mut self, drag: &TabDrag, w: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.drop_target.take() else {
            return;
        };
        let tabs = drag.tabs(self, cx.entity_id());
        let stays = |ix: &usize| self.groups.group_of(*ix) == Some(target.group);
        if tabs.is_empty() || target.side.is_none() && tabs.iter().all(stays) {
            return;
        }
        let (mut group, mut slot) = (target.group, self.groups.open_slot(target.group));
        match target.side {
            Some(side) if self.groups.add_empty(group, side) => {
                group += usize::from(side.positive());
                slot = 0;
            }
            _ => {}
        }
        self.resizing = None;
        self.drop_tab(drag, group, slot, w, cx);
    }

    pub(in crate::workbench) fn drop_files(
        &mut self,
        files: Files,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Target { group, side, .. }) = self.drop_target.take() else {
            return;
        };
        if !self.cannot_take(&files.paths, cx) && !self.path_on_editor(group, &files, w, cx) {
            self.open_files(files, Spot::Beside(group, side), w, cx);
        }
    }
}

/// Stands over an editor that can take files.
fn insert_hint(cx: &gpui::App) -> Div {
    let key = if cfg!(target_os = "macos") {
        "⇧"
    } else {
        "Shift"
    };
    let text = format!("Hold __{key}__ to drop into editor");
    let hint = div()
        .px(px(8.))
        .py(px(6.))
        .rounded(px(3.))
        .bg(theme::line(cx, "editorGroup.dropIntoPromptBackground"))
        .text_color(theme::line(cx, "editorGroup.dropIntoPromptForeground"))
        .border_1()
        .border_color(theme::line(cx, "editorGroup.dropIntoPromptBorder"))
        .text_size(px(13.))
        .child(phrase(&text).replace("__", ""));
    row().size_full().justify_center().child(hint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_in_the_group_that_is_drawn_there() {
        let mut layout = groups::Layout::Leaf;
        layout.divide(0, false);
        layout.divide(1, true);
        let at = |x, y| group_at(&layout, [x, y], [800., 600.]);
        assert_eq!(at(10., 590.), (0, [10., 590.], [400., 600.]));
        assert_eq!(at(410., 20.), (1, [10., 20.], [400., 300.]));
        assert_eq!(at(790., 310.), (2, [390., 10.], [400., 300.]));
    }

    #[test]
    fn only_the_edges_split_and_the_preferred_direction_gets_more_room() {
        let at = |x, y, beside| side([x, y], [900., 600.], beside, Dragged::Tab.edges(beside));
        assert_eq!(at(450., 300., true), None);
        assert_eq!(at(100., 300., true), None);
        assert_eq!(at(80., 300., true), Some(Left));
        assert_eq!(at(880., 300., true), Some(Right));
        // Along the top edge, a third on either side still splits sideways.
        assert_eq!(at(200., 20., true), Some(Left));
        assert_eq!(at(450., 20., true), Some(Up));
        assert_eq!(at(450., 590., true), Some(Down));
        assert_eq!(at(700., 590., true), Some(Right));
        assert_eq!(at(200., 20., false), Some(Up));
        assert_eq!(at(20., 300., false), Some(Left));
        assert_eq!(at(20., 500., false), Some(Down));
        assert_eq!(side([0., 0.], [0., 0.], true, [0.1; 2]), Some(Left));
    }

    #[test]
    fn a_group_splits_from_further_inside() {
        let at = |x, y, beside| side([x, y], [900., 600.], beside, Dragged::Group.edges(beside));
        assert_eq!(at(260., 300., true), Some(Left));
        assert_eq!(at(450., 70., true), None);
        assert_eq!(at(450., 170., false), Some(Up));
        assert_eq!(at(100., 300., false), None);
        assert_eq!(Dragged::of::<GroupDrag>(), Dragged::Group);
        assert_eq!(Dragged::of::<ExternalPaths>(), Dragged::Files);
        assert_eq!(Dragged::of::<TerminalDrag>(), Dragged::Tab);
    }
}
