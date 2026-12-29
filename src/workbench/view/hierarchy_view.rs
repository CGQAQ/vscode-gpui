use super::*;
use crate::workbench::list_commands::List;

pub(super) fn glyph() -> &'static [u8] {
    static GLYPH: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new();
    GLYPH
        .get_or_init(|| icons::codicon('\u{ebb9}'))
        .as_deref()
        .unwrap_or(icons::CODE)
}

impl Workbench {
    pub(super) fn hierarchy_view(&self, cx: &mut Context<Self>) -> (&'static str, Div) {
        let colors = theme::palette(cx);
        let view = self.hierarchy.as_ref().unwrap();
        let page = &view.page;
        let mut body = col().flex_1().min_h_0().text_size(px(13.));
        if let Some(root) = &page.root {
            let directions = if page.calls {
                [
                    ("Incoming", "editor.showIncomingCalls"),
                    ("Outgoing", "editor.showOutgoingCalls"),
                ]
            } else {
                [
                    ("Supertypes", "editor.showSupertypes"),
                    ("Subtypes", "editor.showSubtypes"),
                ]
            };
            let tabs = self.tool_row("hierarchy", page.title(), cx, |cx| {
                row().px(px(12.)).gap(px(12.)).flex_shrink_0().children(
                    directions
                        .into_iter()
                        .enumerate()
                        .map(|(i, (title, command))| {
                            let active = page.reverse == (i == 1);
                            let tab = div()
                                .id(command)
                                .tab(title, active)
                                .py(px(5.))
                                .text_size(px(12.))
                                .text_color(rgb(if active {
                                    colors.sidebar_text
                                } else {
                                    colors.dim
                                }))
                                .border_b_2()
                                .border_color(rgb(if active {
                                    colors.accent
                                } else {
                                    colors.sidebar
                                }))
                                .cursor_pointer()
                                .hover(|s| s.text_color(rgb(colors.bright)))
                                .on_click(cx.listener(move |app, _, w, cx| {
                                    app.command(&Cmd(command), w, cx)
                                }))
                                .child(title);
                            self.in_header(tab, cx)
                        }),
                )
            });
            let root = self.hierarchy_entry(root, None, cx);
            body = body.child(tabs).child(root);
        } else {
            body = body.child(
                div()
                    .px(px(12.))
                    .pb(px(5.))
                    .text_color(rgb(colors.dim))
                    .child(gpui::text!("Choose a symbol")),
            );
        }
        // The buttons of a row come after the list, the ones above before it.
        body = body.child(
            div()
                .id("hierarchy-focus")
                .track_focus(&view.focus)
                .rows(page.title(), page.items.len())
                .reads(self.hierarchy_current())
                .key_context("Hierarchy"),
        );
        if page.items.is_empty() {
            let message = if page.loading {
                say("Loading…")
            } else {
                match (page.calls, page.reverse) {
                    (true, false) => "No incoming calls",
                    (true, true) => "No outgoing calls",
                    (false, false) => "No supertypes",
                    (false, true) => "No subtypes",
                }
            };
            body = body.child(
                div()
                    .px(px(16.))
                    .py(px(6.))
                    .text_color(rgb(colors.dim))
                    .child(gpui::text!(message)),
            );
        } else {
            body = body.child(
                uniform_list(
                    "hierarchy-results",
                    page.items.len(),
                    cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                        let items = &app.hierarchy.as_ref().unwrap().page.items;
                        range
                            .map(|i| app.hierarchy_entry(&items[i], Some(i), cx))
                            .collect()
                    }),
                )
                .track_scroll(&view.scroll)
                .with_decoration(self.bars(&view.scroll))
                .flex_1()
                .min_h_0(),
            );
        }
        (page.title(), body)
    }

    fn hierarchy_current(&self) -> Option<roles::Current> {
        let view = self.hierarchy.as_ref()?;
        let item = view.page.items.get(view.selected)?;
        let path = self.workspace.project.label(&item.path);
        let place = format!("{path}, line {}", item.symbol.start.line + 1);
        Some(roles::Current {
            role: gpui::Role::TreeItem,
            name: roles::words([&*item.symbol.name, &place]),
            index: view.selected,
            depth: 0,
            open: None,
        })
    }

    fn hierarchy_entry(
        &self,
        item: &host::WorkspaceSymbol,
        index: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let view = self.hierarchy.as_ref().unwrap();
        let colors = theme::palette(cx);
        let selected = index == Some(view.selected);
        let child = index.is_some() && view.page.root.is_some();
        let symbol = &item.symbol;
        let location = format!(
            "{}:{}",
            self.workspace.project.label(&item.path),
            symbol.start.line + 1
        );
        let tooltip = format!("{} · {}", symbol.name, location);
        let detail = match &symbol.container {
            Some(detail) => format!("{detail} · {location}"),
            None => location,
        };
        let i = index.map_or(0, |index| index + 1);
        let place = (&item.path, symbol.start.line, &symbol.name);
        let bar = self.row_buttons("hierarchy-row", selected.then_some(&view.focus), &place);
        let line = row()
            .id(("hierarchy-location", i))
            .role(Role::TreeItem)
            .says(roles::words([&*symbol.name, &detail]))
            .aria_selected(selected)
            .w_full()
            .flex_shrink_0()
            .h(px(41.))
            .pl(px(if child { 16. + self.indent_of(1) } else { 10. }))
            .pr(px(list_bars::ROOM))
            .gap(px(6.))
            .cursor_pointer()
            .when(selected, |s| s.chosen(colors))
            .when(!selected, |s| s.hover(|s| s.hovered(colors)))
            .map(|s| match index {
                Some(index) => self.tip(s, (List::Calls, index), tooltip, cx),
                None => s
                    .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay()),
            })
            .on_click(
                cx.listener(move |app, _, w, cx| app.hierarchy_row_action(index, false, w, cx)),
            )
            .child(icon(
                symbol.glyph().unwrap_or(icons::CODE),
                15.,
                colors.link,
            ))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .when(index.is_none(), |s| s.font_weight(FontWeight::SEMIBOLD))
                            .child(symbol.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .child(detail),
                    ),
            )
            .map(|line| match index {
                Some(_) => line,
                // The arrow keys only choose what is below it.
                None => self.whole_line("hierarchy-root".into(), line, cx),
            })
            .when(index.is_some(), |s| {
                let button = tool_button(
                    ("hierarchy-drill", i),
                    "Show hierarchy for this symbol (Right Arrow)",
                    cx,
                )
                .child(icon(icons::CHEVRON_RIGHT, 15., colors.sidebar_text))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.hierarchy_row_action(index, true, w, cx);
                }));
                s.child(self.in_row("drill", button, cx))
            });
        bar.close(line, cx)
    }
}
