//! Drop a tab or files on an editor. The middle uses that group, and an edge
//! splits it.
use super::file_drop::FileDrag;
use super::tab_drag::TabDrag;
use super::terminal_drag::TerminalDrag;
use super::*;
use crate::workbench::panel_position::Layout;
use editor_layout::Direction::{self, Down, Left, Right, Up};
use gpui::{DragMoveEvent, ExternalPaths};
use std::any::TypeId;

/// The side that a drop at this point splits off. Sideways splits get the
/// larger area where the user prefers them.
fn side(at: [f32; 2], size: [f32; 2], beside: bool) -> Option<Direction> {
    let [x, y] = [at[0] / size[0].max(1.), at[1] / size[1].max(1.)];
    let middle = |part: f32| part > 0.1 && part < 0.9;
    if middle(x) && middle(y) {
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
                .when(files, |s| {
                    s.on_drop(cx.listener(move |app, drag: &FileDrag, w, cx| {
                        app.drop_files(drag.paths(), w, cx);
                    }))
                    .on_drop(cx.listener(
                        move |app, paths: &ExternalPaths, w, cx| {
                            app.drop_files(paths.paths(), w, cx);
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
                    // A copy leaves the editor here as well.
                    let copies = drag.copies(app, event.event.modifiers);
                    let own = drag.source(app, cx.entity_id()).filter(|_| !copies);
                    let ix = drag.index(app, cx.entity_id());
                    if ix.is_some_and(|ix| app.may_go(ix, group)) {
                        app.track_drop(group, event, own, cx);
                    }
                }),
            )
            .on_drag_move(
                cx.listener(move |app, event: &DragMoveEvent<FileDrag>, _, cx| {
                    app.track_drop(group, event, None, cx);
                }),
            )
            .on_drag_move(
                cx.listener(move |app, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                    app.track_drop(group, event, None, cx);
                }),
            )
            .on_drag_move(
                cx.listener(move |app, event: &DragMoveEvent<TerminalDrag>, _, cx| {
                    app.track_drop(group, event, None, cx);
                }),
            )
            .on_drop(cx.listener(move |app, drag: &TabDrag, w, cx| {
                app.drop_on_editor(drag, w, cx);
            }))
            .on_drop(cx.listener(move |app, drag: &TerminalDrag, w, cx| {
                if let Some(Target { group, side }) = app.drop_target.take() {
                    app.resizing = None;
                    app.terminals_on_group(drag, group, side, None, w, cx);
                }
            }))
            .children(mark);
        Some(area)
    }

    /// `own` is the group that loses a dragged tab.
    fn track_drop<T: 'static>(
        &mut self,
        group: usize,
        event: &DragMoveEvent<T>,
        own: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let point = event.event.position;
        let files = [TypeId::of::<TabDrag>(), TypeId::of::<TerminalDrag>()];
        let files = !files.contains(&TypeId::of::<T>());
        let modifiers = event.event.modifiers;
        // So far files only open in the main window.
        let takes = !files || self.groups.window_of(group) == groups::MAIN;
        let next = (takes && event.bounds.contains(&point)).then(|| {
            let offset = point - event.bounds.origin;
            let size = event.bounds.size;
            let side = self.drop_side(
                [offset.x.into(), offset.y.into()],
                [size.width.into(), size.height.into()],
                modifiers,
                files,
            );
            Target { group, side }
        });
        // The only editor of a group has nowhere to go inside it.
        let next = next.filter(|target| {
            !(files && target.side.is_none() && self.shows_text(group))
                && (own != Some(group) || self.groups.indices(group).len() > 1)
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
        files: bool,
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
        let inserts = files && modifiers.shift && self.drops_into_text();
        let splits = splits != flip && !inserts;
        side(at, size, beside).filter(|_| splits)
    }

    /// Where a tab goes at a point of the window that is looked at. That one
    /// gets no events while the pointer belongs to another window.
    pub(in crate::workbench) fn drop_target_at(
        &self,
        ix: usize,
        at: gpui::Point<gpui::Pixels>,
        modifiers: gpui::Modifiers,
        w: &Window,
    ) -> Option<Target> {
        let area = match self.other_extent() {
            Some(extent) => Layout::whole(extent),
            None => self.panel_layout(w),
        };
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
        if !self.may_go(ix, group) {
            return None;
        }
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
                    false,
                )
            })
            .flatten();
        Some(Target { group, side })
    }

    /// A text editor takes files itself, so that Shift can insert them.
    fn shows_text(&self, group: usize) -> bool {
        self.groups
            .selected(group)
            .is_some_and(|ix| matches!(self.tabs[ix], Tab::Doc(_) | Tab::Linked(_)))
    }

    fn drop_on_editor(&mut self, drag: &TabDrag, w: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.drop_target.take() else {
            return;
        };
        let Some(own) = drag.source(self, cx.entity_id()) else {
            return;
        };
        let (mut group, mut slot) = (target.group, self.groups.open_slot(target.group));
        match target.side {
            Some(side) if self.groups.add_empty(group, side) => {
                group += usize::from(side.positive());
                slot = 0;
            }
            _ if own == group => return,
            _ => {}
        }
        self.resizing = None;
        self.drop_tab(drag, group, slot, w, cx);
    }

    fn drop_files(&mut self, paths: &[PathBuf], w: &mut Window, cx: &mut Context<Self>) {
        let files = paths.to_vec();
        if self.in_main(true, w, cx, move |app, w, cx| app.drop_files(&files, w, cx)) {
            return;
        }
        let Some(Target { mut group, side }) = self.drop_target.take() else {
            return;
        };
        if !file_drop::valid_paths(paths) {
            self.message("warn", "Drop up to 64 files with valid local paths.", cx);
            return;
        }
        if self.path_on_editor(group, paths, w, cx) {
            return;
        }
        let files = paths.iter().filter(|path| path.is_file());
        let files = files.cloned().collect::<Vec<_>>();
        if files.is_empty() {
            return;
        }
        self.let_in(files, w, cx, move |app, files, w, cx| {
            if let Some(side) = side
                && app.groups.add_empty(group, side)
            {
                group += usize::from(side.positive());
            }
            let column = group as i32;
            for path in files {
                let placement = host::Placement {
                    column: Some(column),
                    preview: Some(false),
                    ..Default::default()
                };
                app.open_file_as(&path, None, true, placement, w, cx);
            }
        });
    }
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
        let at = |x, y, beside| side([x, y], [900., 600.], beside);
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
        assert_eq!(side([0., 0.], [0., 0.], true), Some(Left));
    }
}
