//! The Process Explorer: a tree with CPU and memory.
use super::*;
use crate::workbench::developer::{
    processes::{Row, megabytes},
    tool::{Kind, Tool},
};
use gpui::{StatefulInteractiveElement as _, uniform_list};

const ROW: f32 = 22.;

/// The name takes what the numbers leave.
fn line(name: impl IntoElement, numbers: [String; 3]) -> Div {
    let number = |text: String| {
        div()
            .w(px(100.))
            .flex_shrink_0()
            .text_right()
            .truncate()
            .child(text)
    };
    row()
        .w_full()
        .h(px(ROW))
        .px(px(14.))
        .gap(px(8.))
        .child(div().flex_1().min_w_0().child(name))
        .children(numbers.map(number))
}

impl Workbench {
    pub(super) fn processes_view(&self, page: &Tool, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let state = &self.developer.processes;
        let rows = self.process_rows(cx);
        let depths = rows.iter().map(|row| row.depth).collect();
        let at = (rows.iter()).position(|row| row.id.to_string() == page.selected);
        let titles = ["CPU (%)", "Memory (MB)", "PID"].map(|title| say(title).to_owned());
        let mut view = col()
            .flex_1()
            .min_h_0()
            .text_color(rgb(colors.editor_text))
            .text_size(px(13.))
            .child(
                line(say("Process Name"), titles)
                    .flex_shrink_0()
                    .my(px(6.))
                    .font_weight(FontWeight::SEMIBOLD),
            );
        if let Some(error) = &state.error {
            let text = format!("Cannot list the processes. {error}");
            view = view.child(div().px(px(14.)).child(text));
        }
        view.child(tree_lines::with_guides(
            uniform_list(
                "processes",
                rows.len(),
                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                    let rows = range.filter_map(|ix| rows.get(ix));
                    rows.filter_map(|row| app.process_row(row, cx)).collect()
                }),
            )
            .track_scroll(&page.scroll)
            .with_decoration(self.bars(&page.scroll))
            .flex_1()
            .min_h_0(),
            self.tree_guides(13., depths, at),
        ))
        .key_context("ProcessExplorer")
    }

    fn process_row(&self, item: &Row, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let colors = theme::palette(cx);
        // The list may be newer than the rows.
        let list = &self.developer.processes.list;
        let process = list.iter().find(|process| process.id == item.id)?;
        let selected = self.tool_page(Kind::Processes)?.selected == item.id.to_string();
        let id = item.id;
        let arrow = div()
            .id(("process-arrow", u64::from(id)))
            .flex_none()
            .w(px(16.))
            .when_some(item.open, |s, open| {
                let glyph = match open {
                    true => (self.product_icons).get("chevron-down", icons::CHEVRON_DOWN),
                    false => (self.product_icons).get("chevron-right", icons::CHEVRON_RIGHT),
                };
                s.child(icon(glyph, 14., colors.editor_text))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.fold_process(id, None, cx);
                    }))
            });
        let name = row()
            .pl(px(self.indent_of(item.depth)))
            .child(arrow)
            .child(div().min_w_0().truncate().child(item.name.clone()));
        let numbers = [
            format!("{:.0}", process.load),
            megabytes(process.memory),
            id.to_string(),
        ];
        let [load, memory, _] = &numbers;
        let spoken = roles::words([
            &*item.name,
            &*format!("{load} percent"),
            &*format!("{memory} megabytes"),
            &*format!("process {id}"),
        ]);
        let tip: SharedString = process.command.clone().into();
        let folds = item.open.is_some();
        Some(
            line(name, numbers)
                .id(("process", u64::from(id)))
                .named(Role::TreeItem, spoken)
                .branch(item.depth, item.open)
                .aria_selected(selected)
                .follows(selected, self)
                .cursor_pointer()
                .when(selected, |s| s.chosen(colors))
                .when(!selected, |s| s.hover(|s| s.hovered(colors)))
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    app.select_tool_row(Kind::Processes, &id.to_string(), w, cx);
                    if folds && event.click_count() == 2 {
                        app.fold_process(id, None, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                        app.tool_menu(Kind::Processes, &id.to_string(), event.position, w, cx);
                    }),
                )
                .into_any_element(),
        )
    }
}
