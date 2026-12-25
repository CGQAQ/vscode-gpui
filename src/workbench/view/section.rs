//! What the views around the files in Explorer have in common: a header that
//! closes them, and an edge that sizes them.
use super::*;
use crate::workbench::{
    explorer::sections::{Drag, HEADER, ROW, Section},
    parts,
};
use view_locations::Builtin;

/// Views without a height of their own show this many rows at most.
const ROWS: usize = 8;

impl Workbench {
    /// `rows` is the height of the rows, when the upper edge can change it.
    pub(super) fn section_header(
        &self,
        section: Section,
        detail: Option<String>,
        focus: &FocusHandle,
        rows: Option<f32>,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let collapsed = self.sections.collapsed(section);
        let arrow = if collapsed {
            self.product_icons
                .get("chevron-right", icons::CHEVRON_RIGHT)
        } else {
            self.product_icons.get("chevron-down", icons::CHEVRON_DOWN)
        };
        let focus = focus.clone();
        let view = Inner::from(section).view();
        let edge = rows
            .filter(|_| !collapsed)
            .map(|rows| gpui::deferred(self.section_edge(section, rows, cx)));
        header_colors(row(), self.explorer_side(), cx)
            .relative()
            .h(px(HEADER))
            .flex_shrink_0()
            .pl(px(3.))
            .pr(px(6.))
            .gap(px(3.))
            .child({
                let heading = row()
                    .id("section-heading")
                    .named(Role::Button, section.title())
                    .aria_expanded(!collapsed)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(3.))
                    .cursor_pointer()
                    .child(icon(arrow, 16., colors.sidebar_text))
                    .child(label(cards::heading(say(section.title()))).map(|s| {
                        if detail.is_some() {
                            s.flex_shrink_0()
                        } else {
                            s.min_w_0().truncate()
                        }
                    }))
                    .children(detail.map(|detail| {
                        div()
                            .ml(px(5.))
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .child(detail)
                    }))
                    .map(|s| self.carried_view(s, view, cx));
                let shape = parts::Heading {
                    id: view.into(),
                    side: self.explorer_side(),
                    open: !collapsed,
                    list: Some(focus),
                    toggle: move |app: &mut Self, _: &mut Window, _: &mut Context<Self>| {
                        let collapsed = app.sections.collapsed(section);
                        app.sections.collapse(section, !collapsed);
                    },
                };
                self.view_heading(shape, heading, cx)
            })
            .map(|s| self.inner_menu(s, view, cx))
            .children(edge)
    }

    /// The height of the rows of a section with `count` of them.
    pub(super) fn section_height(&self, section: Section, count: usize) -> f32 {
        let usual = count.min(ROWS) as f32 * ROW;
        self.sections.height(section).unwrap_or(usual)
    }

    fn section_edge(&self, section: Section, rows: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        self.sash(("section-edge", section as usize), false, cx)
            .absolute()
            .top(px(-self.sash_size() / 2.))
            .left_0()
            .right_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        app.even_section(section);
                        return cx.notify();
                    }
                    app.resizing = Some(Resize::Section(Drag {
                        section,
                        height: rows,
                        from: f32::from(event.position.y),
                    }));
                }),
            )
    }

    /// Without the files, the first open section below them takes their room.
    pub(super) fn section_fills(&self, section: Section) -> bool {
        let first = [Section::Outline, Section::Timeline]
            .into_iter()
            .find(|section| self.section_here(*section));
        !self.files_open() && first == Some(section)
    }

    /// The bar that Explorer is in.
    pub(super) fn explorer_side(&self) -> Side {
        self.view_locations.builtin_side(Builtin::Explorer)
    }

    pub(super) fn files_open(&self) -> bool {
        self.expanded || self.workspace.project.is_empty()
    }

    /// The outside of a section below the files.
    pub(super) fn section_box(&self, section: Section, cx: &mut Context<Self>) -> Div {
        let open = self.sections.open(section);
        col()
            .border_t_1()
            .border_color(header_line(self.explorer_side(), false, cx))
            .min_h(px(if open { HEADER + 2. * ROW } else { HEADER }))
            .when(!open, |s| s.flex_shrink_0())
            .when(self.section_fills(section), |s| s.flex_1())
    }
}
