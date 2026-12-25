//! Terminals can be dragged from their list and the header of the panel. A
//! pane and a row take terminals, and files too, which type their path.
use super::file_drop::{self, FileDrag, Files};
use super::tab_drag::{TabDrag, is_inside};
use super::*;
use crate::workbench::terminals::{Id, moves::Spot};
use editor_layout::Direction;
use gpui::{DragMoveEvent, ExternalPaths, SharedString, StyleRefinement};

#[derive(Clone)]
pub(in crate::workbench) struct TerminalDrag {
    owner: gpui::EntityId,
    pub ids: Vec<Id>,
    title: SharedString,
}

impl Render for TerminalDrag {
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
            .bg(rgb(colors.panel))
            .text_color(rgb(colors.text))
            .border_1()
            .border_color(theme::line(cx, "contrastActiveBorder"))
            .child(self.title.clone())
    }
}

/// What the tabs of editors bring to a terminal.
enum Brought {
    Terminals(Vec<Id>),
    File(PathBuf),
}

impl Workbench {
    fn brought(&self, drag: &TabDrag, owner: gpui::EntityId) -> Option<Brought> {
        let ix = drag.index(self, owner)?;
        if self.tab_terminal(ix).is_none() {
            // Only the first path counts, as in VS Code.
            return Some(Brought::File(self.tabs[ix].path()?.to_owned()));
        }
        let tabs = self.groups.in_order(&drag.tabs(self, owner));
        let ids = tabs.into_iter().filter_map(|ix| self.tab_terminal(ix));
        Some(Brought::Terminals(ids.collect()))
    }

    pub(in crate::workbench) fn drag_terminals(
        &self,
        row: Stateful<Div>,
        id: Id,
        title: SharedString,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let ids = self.terminals_with(id);
        let title = match ids.len() {
            1 => title,
            count => format!("{count} terminals").into(),
        };
        let drag = TerminalDrag {
            owner: cx.entity_id(),
            ids,
            title,
        };
        row.on_drag(drag, |item, _, _, cx| cx.new(|_| item.clone()))
    }

    /// The handlers of a place that takes terminals.
    fn takes_terminals<E: InteractiveElement>(
        &self,
        place: E,
        spot: Spot,
        back: gpui::Rgba,
        cx: &mut Context<Self>,
    ) -> E {
        let owner = cx.entity_id();
        let view = cx.weak_entity();
        place
            .drag_over::<TerminalDrag>(move |s, drag, _, _| match drag.owner == owner {
                true => s.bg(back),
                false => s,
            })
            .drag_over::<TabDrag>(move |s, drag, _, cx| {
                let brought = view.upgrade();
                let brought = brought.and_then(|view| view.read(cx).brought(drag, owner));
                match brought {
                    Some(Brought::Terminals(_)) => s.bg(back),
                    _ => s,
                }
            })
            .on_drop(cx.listener(move |app, drag: &TerminalDrag, w, cx| {
                if drag.owner == cx.entity_id() {
                    app.terminals_to_spot(&drag.ids, spot, w, cx);
                }
            }))
            .on_drop(cx.listener(move |app, drag: &TabDrag, w, cx| {
                match (app.brought(drag, cx.entity_id()), spot) {
                    (Some(Brought::Terminals(ids)), _) => {
                        app.terminals_to_spot(&ids, spot, w, cx);
                    }
                    (Some(Brought::File(path)), Spot::Beside { id, .. } | Spot::Row(id)) => {
                        app.type_path_in(id, &path, w, cx);
                    }
                    _ => {}
                }
            }))
    }

    /// The handlers of a place that takes files for a terminal.
    fn takes_paths<E: InteractiveElement>(
        &self,
        place: E,
        id: Id,
        back: gpui::Rgba,
        cx: &mut Context<Self>,
    ) -> E {
        let owner = cx.entity_id();
        let view = cx.weak_entity();
        let mark = move |s: StyleRefinement| s.bg(back);
        place
            .drag_over::<FileDrag>(move |s, _, _, _| mark(s))
            .drag_over::<ExternalPaths>(move |s, _, _, _| mark(s))
            .drag_over::<TabDrag>(move |s, drag, _, cx| {
                let brought = view.upgrade();
                let brought = brought.and_then(|view| view.read(cx).brought(drag, owner));
                match brought {
                    Some(Brought::File(_)) => mark(s),
                    _ => s,
                }
            })
            .on_drag_move(|event: &DragMoveEvent<ExternalPaths>, w, cx| {
                file_drop::external_move(event, w, cx);
            })
            .on_drop(cx.listener(move |app, drag: &FileDrag, w, cx| {
                if drag.owner == cx.entity_id() {
                    app.path_on_terminal(id, drag.paths(), w, cx);
                }
            }))
            .on_drop(cx.listener(move |app, drag: &ExternalPaths, w, cx| {
                app.path_on_terminal(id, drag.paths(), w, cx);
            }))
    }

    /// Only the first path counts, as in VS Code.
    fn path_on_terminal(
        &mut self,
        id: Id,
        paths: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = paths.first() {
            self.type_path_in(id, path, w, cx);
        }
    }

    /// Lies over a terminal of the panel as long as something is dragged.
    pub(in crate::workbench) fn terminal_pane_target(
        &self,
        id: Id,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !cx.has_active_drag() {
            return None;
        }
        let back = theme::line(cx, "terminal.dropBackground");
        let stacked = self.stacks_terminals();
        let halves = [false, true].map(|after| {
            let half = div().absolute().map(|s| match (stacked, after) {
                (false, false) => s.left_0().top_0().bottom_0().w(relative(0.5)),
                (false, true) => s.right_0().top_0().bottom_0().w(relative(0.5)),
                (true, false) => s.top_0().left_0().right_0().h(relative(0.5)),
                (true, true) => s.bottom_0().left_0().right_0().h(relative(0.5)),
            });
            self.takes_terminals(half, Spot::Beside { id, after }, back, cx)
        });
        let whole = div().id("terminal-drop").absolute().inset_0().occlude();
        Some(self.takes_paths(whole, id, back, cx).children(halves))
    }

    /// A row of the list takes the same things, and its terminal shows up when
    /// the mouse rests there.
    pub(in crate::workbench) fn terminal_row_target(
        &self,
        row: Stateful<Div>,
        id: Id,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !cx.has_active_drag() {
            return row;
        }
        fn rests<T: 'static>(
            row: Stateful<Div>,
            id: Id,
            cx: &mut Context<Workbench>,
        ) -> Stateful<Div> {
            row.on_drag_move(cx.listener(move |app, event: &DragMoveEvent<T>, _, cx| {
                let here = event.bounds.contains(&event.event.position);
                app.rest_on_terminal(id, here, cx);
            }))
        }
        let back = theme::line(cx, "list.dropBackground");
        let row = self.takes_paths(row, id, back, cx);
        let row = self.takes_terminals(row, Spot::Row(id), back, cx);
        let row = rests::<TerminalDrag>(row, id, cx);
        let row = rests::<TabDrag>(row, id, cx);
        let row = rests::<FileDrag>(row, id, cx);
        rests::<ExternalPaths>(row, id, cx)
    }

    /// The space below the rows of the list, or a panel without terminals.
    pub(in crate::workbench) fn terminal_end_target(
        &self,
        top: f32,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !cx.has_active_drag() {
            return None;
        }
        let back = theme::line(cx, "list.dropBackground");
        let place = div()
            .id("terminal-drop-end")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .top(px(top));
        Some(self.takes_terminals(place, Spot::End, back, cx))
    }

    /// See terminals of the list leave the window, and where they are dropped
    /// then. Only another window takes them.
    pub(super) fn watch_dragged_terminal(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        root.on_drag_move(
            cx.listener(|app, event: &DragMoveEvent<TerminalDrag>, w, cx| {
                let mouse = &event.event;
                let drag = event.drag(cx);
                let leaves = drag.owner == cx.entity_id() && !is_inside(mouse.position, w);
                app.terminals.outside = if leaves { drag.ids.clone() } else { vec![] };
                if leaves {
                    app.drag_over_windows(mouse.position, mouse.modifiers, w, cx);
                } else if app.marks_elsewhere(w) {
                    app.mark_drop(None, cx);
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|app, event: &gpui::MouseUpEvent, w, cx| {
                let ids = std::mem::take(&mut app.terminals.outside);
                if !ids.is_empty() && cx.has_active_drag() && !is_inside(event.position, w) {
                    app.terminals_between_windows(&ids, w, cx);
                }
            }),
        )
    }

    /// Terminals of the panel that fall on editors or their tabs.
    pub(super) fn terminals_on_group(
        &mut self,
        drag: &TerminalDrag,
        group: usize,
        side: Option<Direction>,
        slot: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if drag.owner == cx.entity_id() && group < self.groups.len() {
            self.terminals_to_group(&drag.ids, group, side, slot, w, cx);
        }
    }

    /// Shift types the path of a file in the terminal of an editor. False if
    /// the group shows something else.
    pub(super) fn path_on_editor(
        &mut self,
        group: usize,
        files: &Files,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let shown = self.groups.selected(group);
        let Some(id) = shown.and_then(|ix| self.tab_terminal(ix)) else {
            return false;
        };
        let types = files.keys(w).shift && self.drops_into_text();
        if types {
            self.path_on_terminal(id, &files.paths, w, cx);
        }
        types
    }
}
