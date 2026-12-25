//! The folders of a workspace change their order when they are dragged.
use super::file_drop::{FileDrag, Origin};
use super::*;

/// The numbers of the folders in their new order. `target` is the folder where
/// `moved` were dropped, and `after` is its lower half. Without a folder, they
/// go to the end.
fn order(count: usize, moved: &[usize], target: Option<(usize, bool)>) -> Vec<usize> {
    let (moved, mut rest): (Vec<_>, Vec<_>) = (0..count).partition(|ix| moved.contains(ix));
    let at = target.map_or(rest.len(), |(target, after)| {
        let at = target + usize::from(after);
        at - moved.iter().filter(|&&ix| ix < at).count()
    });
    rest.splice(at..at, moved);
    rest
}

fn is_root_drag(drag: &dyn std::any::Any) -> bool {
    let drag = drag.downcast_ref::<FileDrag>();
    drag.is_some_and(|drag| drag.origin == Origin::Roots)
}

impl Workbench {
    /// A folder of the workspace takes others above and below it.
    pub(super) fn root_row(
        &self,
        row: Stateful<Div>,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !cx.has_active_drag() || !self.workspace.project.multi() {
            return row;
        }
        let line = theme::line(cx, "list.dropBetweenBackground");
        row.children([false, true].map(|after| {
            let path = path.to_owned();
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(relative(0.5))
                .map(|s| if after { s.bottom_0() } else { s.top_0() })
                .drag_over::<FileDrag>(move |s, drag, _, _| match drag.origin {
                    Origin::Roots if after => s.border_color(line).border_b_2(),
                    Origin::Roots => s.border_color(line).border_t_2(),
                    _ => s,
                })
                // The row below never hears of a drop that is refused here.
                .on_drop(
                    cx.listener(move |app, drag: &FileDrag, w, cx| match drag.origin {
                        Origin::Roots => app.drop_roots(drag, Some((&path, after)), w, cx),
                        _ => app.move_dropped(drag, &path, w, cx),
                    }),
                )
        }))
    }

    /// Below the rows, they go to the end.
    pub(super) fn takes_roots(
        &self,
        space: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let back = theme::line(cx, "list.dropBackground");
        let list = self.tree_scroll.clone();
        let is_below = move |w: &Window| {
            let state = list.0.borrow();
            let rows = state.last_item_size.map(|size| size.contents.height);
            let top = state.base_handle.bounds().top() + state.base_handle.offset().y;
            w.mouse_position().y > top + rows.unwrap_or_default()
        };
        space
            .can_drop(move |drag, w, _| is_root_drag(drag) && is_below(w))
            .drag_over::<FileDrag>(move |s, _, _, _| s.bg(back))
            .on_drop(cx.listener(|app, drag: &FileDrag, w, cx| {
                app.drop_roots(drag, None, w, cx);
            }))
    }

    fn drop_roots(
        &mut self,
        drag: &FileDrag,
        target: Option<(&Path, bool)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if drag.owner != cx.entity_id() {
            return;
        }
        let folders = &self.workspace.project.folders;
        let place = |path: &Path| folders.iter().position(|folder| folder.path == path);
        let moved: Vec<_> = drag.paths().iter().filter_map(|path| place(path)).collect();
        let target = match target {
            Some((path, after)) => match place(path) {
                // Nothing changes its place beside itself.
                Some(ix) if !moved.contains(&ix) => Some((ix, after)),
                _ => return,
            },
            None => None,
        };
        let next = order(folders.len(), &moved, target);
        if !next.is_sorted() {
            self.order_folders(&next, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::order;

    #[test]
    fn folders_go_before_or_after_the_one_that_they_are_dropped_on() {
        assert_eq!(order(4, &[0], Some((2, false))), [1, 0, 2, 3]);
        assert_eq!(order(4, &[0], Some((2, true))), [1, 2, 0, 3]);
        assert_eq!(order(4, &[3], Some((0, false))), [3, 0, 1, 2]);
        assert_eq!(order(4, &[3], Some((0, true))), [0, 3, 1, 2]);
        assert_eq!(order(4, &[1], None), [0, 2, 3, 1]);
        assert_eq!(order(5, &[0, 3], Some((4, true))), [1, 2, 4, 0, 3]);
        assert_eq!(order(5, &[0, 3], Some((2, false))), [1, 0, 3, 2, 4]);
    }
}
