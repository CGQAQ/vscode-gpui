//! What the views around the files in Explorer have in common: a header that
//! closes them, and an edge that sizes them.
use super::*;
use crate::workbench::explorer::sections::{Drag, HEADER, ROW, Section};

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
        let edge = rows
            .filter(|_| !collapsed)
            .map(|rows| gpui::deferred(self.section_edge(section, rows, cx)));
        row()
            .relative()
            .h(px(HEADER))
            .flex_shrink_0()
            .pl(px(3.))
            .pr(px(6.))
            .gap(px(3.))
            .child(
                row()
                    .id("section-heading")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(3.))
                    .cursor_pointer()
                    .child(icon(arrow, 16., colors.sidebar_text))
                    .child(label(section.title().to_uppercase()).map(|s| {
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
                    .on_click(cx.listener(move |app, _, w, cx| {
                        let collapsed = app.sections.collapsed(section);
                        app.sections.collapse(section, !collapsed);
                        w.focus(&focus, cx);
                        cx.notify();
                    })),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.sections_menu(event.position, w, cx);
                }),
            )
            .children(edge)
    }

    /// The height of the rows of a section with `count` of them.
    pub(super) fn section_height(&self, section: Section, count: usize) -> f32 {
        let usual = count.min(ROWS) as f32 * ROW;
        self.sections.height(section).unwrap_or(usual)
    }

    fn section_edge(&self, section: Section, rows: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        div()
            .id(("section-edge", section as usize))
            .absolute()
            .top(px(-2.))
            .left_0()
            .right_0()
            .h(px(5.))
            .cursor_row_resize()
            .hover(|s| s.bg(rgb(colors.accent)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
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
            .find(|section| self.sections.open(*section));
        !self.files_open() && first == Some(section)
    }

    pub(super) fn files_open(&self) -> bool {
        self.expanded || self.workspace.project.is_empty()
    }

    /// The outside of a section below the files.
    pub(super) fn section_box(&self, section: Section, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let open = self.sections.open(section);
        col()
            .border_t_1()
            .border_color(rgb(colors.border))
            .min_h(px(if open { HEADER + 2. * ROW } else { HEADER }))
            .when(!open, |s| s.flex_shrink_0())
            .when(self.section_fills(section), |s| s.flex_1())
    }
}
