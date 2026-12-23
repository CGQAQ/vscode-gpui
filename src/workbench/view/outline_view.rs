use super::*;
use crate::workbench::{
    explorer::sections::{ROW, Section},
    outline::{self, Status},
};

impl host::Symbol {
    /// Kinds without a color of their own look like other text.
    fn color(&self, text: u32, cx: &gpui::App) -> u32 {
        let (key, dark, light) = match self.kind {
            4 => ("class", 0xee9d28, 0xd67e00),
            5 => ("method", 0xb180d7, 0x652d90),
            6 => ("property", text, text),
            7 => ("field", 0x75beff, 0x007acc),
            8 => ("constructor", 0xb180d7, 0x652d90),
            9 => ("enumerator", 0xee9d28, 0xd67e00),
            10 => ("interface", 0x75beff, 0x007acc),
            11 => ("function", 0xb180d7, 0x652d90),
            12 => ("variable", 0x75beff, 0x007acc),
            21 => ("enumeratorMember", 0x75beff, 0x007acc),
            23 => ("event", 0xee9d28, 0xd67e00),
            _ => return text,
        };
        theme::tint(cx, &format!("symbolIcon.{key}Foreground"), dark, light)
    }
}

impl Workbench {
    pub(super) fn outline_view(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let section = Section::Outline;
        if !self.sections.shown(section) {
            return None;
        }
        let state = &self.outline;
        let open = self.sections.open(section);
        let ready = open && state.status == Status::Ready;
        let collapsed = state.collapsed();
        let (command, glyph, tip) = if collapsed {
            (
                outline::EXPAND,
                self.product_icons.get("expand-all", icons::expand_all()),
                "Expand All",
            )
        } else {
            (
                outline::COLLAPSE,
                self.product_icons.get("collapse-all", icons::COLLAPSE),
                "Collapse All",
            )
        };
        let rows = self.section_height(section, state.rows.len().max(2));
        let header = self
            .section_header(section, None, &state.focus, Some(rows), cx)
            .when(self.section_tools(section), |s| {
                s.when(ready && !state.tree.is_empty(), |s| {
                    s.child(tool(command, glyph, tip, cx))
                })
                .child(
                    tool_button("outline-more", "Views and More Actions…", cx)
                        .child(icon(
                            self.product_icons.get("ellipsis", icons::ELLIPSIS),
                            16.,
                            theme::palette(cx).text,
                        ))
                        .on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                            app.outline_menu(event.position(), w, cx)
                        })),
                )
            });
        let body = open.then(|| self.outline_body(cx));
        let fill = self.section_fills(section);
        let section = self
            .section_box(section, cx)
            .child(header)
            .when(open && state.find.open, |s| s.child(self.outline_find(cx)))
            .children(body.map(|body| {
                body.min_h_0()
                    .map(|s| if fill { s.flex_1() } else { s.h(px(rows)) })
            }));
        #[cfg(feature = "smoke")]
        let section = section.on_children_prepainted(cx.processor(|app, bounds, _, _| {
            app.outline.bounds = bounds;
        }));
        Some(
            section
                .id("outline")
                .key_context("Outline")
                .on_hover(cx.listener(|app, hovered, _, cx| {
                    app.sections.point(Section::Outline, *hovered);
                    cx.notify();
                }))
                .track_focus(&state.focus),
        )
    }

    fn outline_body(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.outline;
        let file = state.file().map(name).unwrap_or_default();
        let message = match state.status {
            Status::Nothing => Some("The active editor cannot provide outline information.".into()),
            Status::Loading(true) => Some(format!("Loading document symbols for “{file}”…")),
            Status::Loading(false) => Some(String::new()),
            Status::Ready if state.tree.is_empty() => {
                Some(format!("No symbols found in document “{file}”"))
            }
            Status::Ready if state.rows.is_empty() && state.find.open => {
                Some("No symbols match.".into())
            }
            Status::Ready => None,
        };
        if let Some(message) = message {
            return col().child(
                div()
                    .px(px(22.))
                    .py(px(3.))
                    .text_size(px(12.))
                    .text_color(rgb(theme::palette(cx).dim))
                    .child(message),
            );
        }
        col().child(
            uniform_list(
                "outline-rows",
                state.rows.len(),
                cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                    range.filter_map(|row| app.outline_row(row, cx)).collect()
                }),
            )
            .size_full()
            .track_scroll(&state.scroll),
        )
    }

    fn outline_find(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let find = &self.outline.find;
        let toggle = |id, glyph, tip, on: bool, cx: &mut Context<Self>| {
            tool(id, glyph, tip, cx).when(on, |s| s.bg(rgb(colors.selected)))
        };
        row()
            .flex_shrink_0()
            .px(px(8.))
            .pb(px(3.))
            .gap(px(2.))
            .child(div().flex_1().min_w_0().child(Input::new(&find.input)))
            .child(toggle(
                outline::FIND_MODE,
                self.product_icons.get("list-filter", icons::list_filter()),
                "Filter",
                self.outline.memory.filter_on_type,
                cx,
            ))
            .child(toggle(
                outline::FIND_MATCH,
                self.product_icons
                    .get("search-fuzzy", icons::search_fuzzy()),
                "Fuzzy Match",
                find.fuzzy,
                cx,
            ))
            .child(tool(
                outline::CLOSE_FIND,
                self.product_icons.get("close", icons::CLOSE),
                "Close",
                cx,
            ))
    }

    fn outline_row(&self, index: usize, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let state = &self.outline;
        let found = state.rows.get(index)?;
        let options = state.options()?;
        let item = state.tree.item(found.item);
        let symbol = &item.symbol;
        let colors = theme::palette(cx);
        let revision = state.revision;
        let problem = item.trouble.map(|trouble| {
            let color = if trouble.error {
                theme::tint(cx, "list.errorForeground", 0xf88070, 0xb01011)
            } else {
                theme::tint(cx, "list.warningForeground", 0xcca700, 0x855f00)
            };
            (trouble.count, color)
        });
        let text = problem
            .filter(|_| options.colors)
            .map_or(colors.sidebar_text, |(_, color)| color);
        let chevron = found.open.map(|open| {
            let glyph = if open {
                self.product_icons.get("chevron-down", icons::CHEVRON_DOWN)
            } else {
                self.product_icons
                    .get("chevron-right", icons::CHEVRON_RIGHT)
            };
            div()
                .id("chevron")
                .child(icon(glyph, 16., colors.sidebar_text))
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    cx.stop_propagation();
                    w.focus(&app.outline.focus, cx);
                    app.turn_symbol(revision, index, event.modifiers().alt, cx);
                }))
        });
        let badge = problem.filter(|_| options.badges).map(|(count, color)| {
            let text = match count {
                0 => "•".to_owned(),
                1..10 => count.to_string(),
                _ => "9+".into(),
            };
            label(text).flex_shrink_0().text_color(rgb(color))
        });
        let title = format!("{} ({})", symbol.name, symbol.kind_label().to_lowercase());
        let problems = match problem {
            Some((0, _)) => Some("Contains elements with problems".to_owned()),
            Some((1, _)) => Some("1 problem in this element".into()),
            Some((count, _)) => Some(format!("{count} problems in this element")),
            None => None,
        };
        let tip = match problems.filter(|_| options.badges) {
            Some(problems) => format!("{title}\n{problems}"),
            None => title,
        };
        Some(
            list_row(index, state.selected() == Some(index), colors)
                .h(px(ROW))
                .pl(px(10. + 12. * found.depth as f32))
                .text_color(rgb(text))
                .map(|s| match chevron {
                    Some(chevron) => s.child(chevron),
                    None => s.child(div().w(px(16.)).flex_shrink_0()),
                })
                .when(options.icons, |s| {
                    let glyph = symbol.glyph().unwrap_or(icons::INFO);
                    s.child(icon(glyph, 16., symbol.color(colors.sidebar_text, cx)))
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(symbol.deprecated, |s| s.line_through())
                        .child(marked(&symbol.name, &found.hits, colors.link)),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .children(symbol.detail.clone()),
                )
                .children(badge)
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    let side = event.modifiers().secondary(cx) || event.modifiers().alt;
                    let whole = event.click_count() == 2;
                    app.open_symbol((revision, index), whole, side, w, cx);
                })),
        )
    }
}

/// The text with the characters at these places set apart.
fn marked(text: &str, hits: &[usize], color: u32) -> gpui::StyledText {
    let style = gpui::HighlightStyle {
        color: Some(rgb(color).into()),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let runs: Vec<_> = text
        .char_indices()
        .enumerate()
        .filter(|(index, _)| hits.contains(index))
        .map(|(_, (at, c))| (at..at + c.len_utf8(), style))
        .collect();
    gpui::StyledText::new(SharedString::from(text.to_owned())).with_highlights(runs)
}
