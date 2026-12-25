//! Tabs and the space behind them take files and whole groups too.
use super::file_drop::{self, FileDrag, Files, Spot};
use super::group_drag::GroupDrag;
use super::rest::Held;
use super::tab_drag::TabDrag;
use super::terminal_drag::TerminalDrag;
use super::*;
use gpui::{App, ExternalPaths, StyleRefinement};

impl Workbench {
    /// Files and groups go before or after a tab. A tab also shows its editor
    /// if a drag waits there.
    pub(super) fn tab_takes(
        &self,
        tab: Stateful<Div>,
        ix: usize,
        group: usize,
        slot: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !cx.has_active_drag() {
            return tab;
        }
        let halves = [false, true].map(|after| {
            let half = div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(relative(0.5))
                .map(|s| if after { s.right_0() } else { s.left_0() });
            self.strip_takes(half, group, slot + usize::from(after), after, cx)
        });
        self.opens_late(tab.children(halves), Held::Tab(self.tabs[ix].tab_id()), cx)
    }

    /// The space behind the last tab, which has the mark for all drags. The
    /// strip takes them.
    pub(super) fn tabs_end(
        &self,
        space: Stateful<Div>,
        group: usize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let mark = marks(false, cx);
        let id = self.groups.id(group);
        self.drag_group(space, group, cx)
            .drag_over::<TabDrag>(move |s, _, _, _| mark(s))
            .drag_over::<TerminalDrag>(move |s, _, _, _| mark(s))
            .drag_over::<FileDrag>(move |s, _, _, _| mark(s))
            .drag_over::<ExternalPaths>(move |s, _, _, _| mark(s))
            .drag_over::<GroupDrag>(move |s, drag, _, _| match drag.is(id) {
                true => s,
                false => mark(s),
            })
    }

    /// Drops of files and groups at a place in a row of tabs.
    pub(super) fn takes_at<E: InteractiveElement>(
        &self,
        place: E,
        group: usize,
        slot: usize,
        cx: &mut Context<Self>,
    ) -> E {
        place
            .on_drag_move(file_drop::external_move)
            .on_drop(cx.listener(move |app, drag: &FileDrag, w, cx| {
                app.files_on_tabs(drag.files(), group, slot, w, cx);
            }))
            .on_drop(cx.listener(move |app, drag: &ExternalPaths, w, cx| {
                app.files_on_tabs(Files::from_outside(drag.paths()), group, slot, w, cx);
            }))
            .on_drop(cx.listener(move |app, drag: &GroupDrag, w, cx| {
                let copies = drag.copies(app, w.modifiers());
                if let Some(source) = drag.index(app, cx.entity_id()) {
                    app.resizing = None;
                    app.join_groups(source, (group, slot), copies, w, cx);
                }
            }))
    }

    fn strip_takes(
        &self,
        half: Div,
        group: usize,
        slot: usize,
        after: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mark = marks(after, cx);
        let id = self.groups.id(group);
        let half = half
            .drag_over::<FileDrag>(move |s, _, _, _| mark(s))
            .drag_over::<ExternalPaths>(move |s, _, _, _| mark(s))
            .drag_over::<GroupDrag>(move |s, drag, _, _| match drag.is(id) {
                true => s,
                false => mark(s),
            });
        self.takes_at(half, group, slot, cx)
    }

    /// Folders don't open from here, as in VS Code.
    fn files_on_tabs(
        &mut self,
        files: Files,
        group: usize,
        slot: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.cannot_take(&files.paths, cx) && group < self.groups.len() {
            self.open_files(files, Spot::Tabs(group, slot), w, cx);
        }
    }
}

/// A line at one side.
fn marks(after: bool, cx: &App) -> impl Fn(StyleRefinement) -> StyleRefinement + Copy + 'static {
    let line = theme::line(cx, "tab.dragAndDropBorder");
    move |s| {
        let s = s.border_color(line);
        if after {
            s.border_r_2()
        } else {
            s.border_l_2()
        }
    }
}
