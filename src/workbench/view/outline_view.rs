use super::{find_row::marked, *};
use crate::workbench::menus::{
    items::{Fact, flag},
    rows::{RowMenu, tools},
};
use crate::workbench::{
    explorer::sections::{ROW, Section},
    list_commands::List as Rows,
    outline::{self, Status},
};
use crate::{host, workbench::notebook::SectionAction};

/// The buttons and the menu of an entry for a cell.
const ENTRY: &str = "NotebookOutlineActionMenu";

impl host::Symbol {
    /// Kinds without a color of their own look like other text.
    pub(super) fn color(&self, text: u32, cx: &gpui::App) -> u32 {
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
        if !self.inner_shown(section.into()) {
            return None;
        }
        let state = &self.outline;
        let open = self.sections.open(section);
        let rows = self.section_height(section, state.rows.len().max(2));
        let header = self
            .section_header(section, None, &state.focus, Some(rows), cx)
            .when(self.section_tools(section), |s| {
                let bar = self.section_toolbar(Inner::Outline, cx);
                s.child(bar)
            });
        let body = open.then(|| self.outline_body(cx));
        let fill = self.section_fills(section);
        let list = col()
            .min_h_0()
            .when(fill, |s| s.flex_1())
            .children(self.outline_find(cx).filter(|_| open))
            .children(body.map(|body| {
                body.min_h_0()
                    .map(|s| if fill { s.flex_1() } else { s.h(px(rows)) })
            }));
        #[cfg(feature = "smoke")]
        let list = list.on_children_prepainted(cx.processor(|app, bounds, _, _| {
            app.outline.bounds = bounds;
        }));
        // Also there while it is closed, so that it keeps the keyboard.
        let list = list
            .id("outline")
            .rows("Outline", state.rows.len())
            .track_focus(&state.focus);
        let section = self.section_box(section, cx).child(header).child(list);
        #[cfg(feature = "smoke")]
        let section = section.on_children_prepainted(cx.processor(
            |app, bounds: Vec<gpui::Bounds<gpui::Pixels>>, _, _| {
                app.outline.bounds.insert(0, bounds[0]);
            },
        ));
        Some(
            section
                .id("outline-section")
                .key_context("Outline")
                .on_hover(cx.listener(|app, hovered, _, cx| {
                    app.sections.point(Section::Outline, *hovered);
                    cx.notify();
                })),
        )
    }

    pub(super) fn outline_tools(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let bar = self.toolbar(toolbars::VIEW, cx);
        let state = &self.outline;
        let icons = &self.product_icons;
        let (command, glyph, tip) = if state.collapsed() {
            (
                outline::EXPAND,
                icons.get("expand-all", icons::expand_all()),
                "Expand All",
            )
        } else {
            (
                outline::COLLAPSE,
                icons.get("collapse-all", icons::COLLAPSE),
                "Collapse All",
            )
        };
        // The arrow keys go through them in the order that they are made in.
        let filter = state.book().is_some().then(|| {
            let filter = tool_button("outline-filter", "Filter Entries", cx).child(icon(
                icons.get("filter", icons::filter()),
                16.,
                theme::palette(cx).text,
            ));
            self.in_header(filter, cx).on_click(cx.listener(
                |app, event: &gpui::ClickEvent, w, cx| {
                    app.outline_filter_menu(event.position(), w, cx)
                },
            ))
        });
        let ready = state.status == Status::Ready && !state.tree.is_empty();
        let all = ready.then(|| self.head_tool(&bar, command, glyph, tip, cx));
        let more = tool_button("outline-more", "Views and More Actions…", cx)
            .child(icon(
                icons.get("ellipsis", icons::ELLIPSIS),
                16.,
                theme::palette(cx).text,
            ))
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                app.outline_menu(bar.above(), event.position(), w, cx)
            }));
        (filter.into_iter().chain(all.flatten()))
            .chain([self.in_header(more, cx)])
            .collect()
    }

    pub(super) fn outline_find(&self, cx: &mut Context<Self>) -> Option<Div> {
        let find = &self.outline.find;
        let filter = self.outline.memory.filter_on_type;
        let fuzzy = self.finds_fuzzy(find.fuzzy);
        (find.open).then(|| self.find_row(Rows::Outline, &find.input, filter, fuzzy, cx))
    }

    pub(super) fn outline_body(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.outline;
        let file = state.file().map(name).unwrap_or_default();
        let message = match state.status {
            Status::Nothing => {
                Some(say("The active editor cannot provide outline information.").into())
            }
            Status::Loading(true) => Some(format!("Loading document symbols for “{file}”…")),
            Status::Loading(false) => Some(String::new()),
            Status::Ready
                if state.tree.is_empty()
                    || (state.book().is_some() && state.rows.is_empty() && !state.find.open) =>
            {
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
                    .child(gpui::text!(message)),
            );
        }
        let rows = uniform_list(
            "outline-rows",
            state.rows.len(),
            cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|row| app.outline_row(row, cx)).collect()
            }),
        )
        .size_full()
        .track_scroll(&state.scroll);
        col().child(self.dress(Rows::Outline, rows, cx))
    }

    /// The buttons that a row for a cell shows under the mouse.
    fn entry_tools(
        &self,
        symbol: &host::Symbol,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return None;
        };
        let (cell, run, folded) = book.entry_actions(symbol)?;
        let id = book.id.clone();
        let colors = theme::palette(cx);
        let is_heading = folded.is_some();
        let kind = if is_heading { "1" } else { "2" };
        let state = match folded {
            None => "0",
            Some(false) => "1",
            Some(true) => "2",
        };
        let facts: [Fact; 5] = [
            ("notebookCellFoldingState", state.into()),
            ("notebookCellHasChildren", flag(is_heading)),
            ("notebookCellHasHeader", flag(is_heading)),
            ("notebookCellKind", kind.into()),
            ("notebookOutlineElementTarget", "1".into()),
        ];
        let known = self.plain_facts().with(facts.clone());
        let known = tools(ENTRY, &known).into_iter();
        let title = known.map(|tool| tool.title).next().unwrap_or_default();
        let action = SectionAction(id.clone(), cell, run);
        let run = tool_button(("run-entry", index), title, cx)
            .size(px(20.))
            .child(icon(
                self.product_icons.get("notebook-execute", icons::play()),
                15.,
                colors.sidebar_text,
            ))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.section_action(&action, w, cx);
            }));
        let more = is_heading.then(|| {
            tool_button(("more-entry", index), "Views and More Actions…", cx)
                .size(px(20.))
                .child(icon(
                    self.product_icons.get("ellipsis", icons::ELLIPSIS),
                    15.,
                    colors.sidebar_text,
                ))
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    cx.stop_propagation();
                    let id = id.clone();
                    let menu = RowMenu::new(ENTRY).with(facts.clone());
                    let menu = menu.act(move |command| {
                        Some(Box::new(SectionAction(id.clone(), cell, command)))
                    });
                    app.plain_menu(menu).show(event.position(), w, cx);
                }))
        });
        let tools = row().absolute().right_0().top_0().h_full();
        let tools = tools.pl(px(4.)).pr(px(list_bars::ROOM));
        Some(
            tools
                .bg(rgb(colors.hover))
                .child(run)
                .children(more)
                .invisible()
                .group_hover("outline-row", |s| s.visible()),
        )
    }

    pub(super) fn outline_row(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let state = &self.outline;
        let found = state.rows.get(index)?;
        let options = state.options()?;
        let item = state.tree.item(found.item);
        let symbol = &item.symbol;
        let colors = theme::palette(cx);
        let revision = state.revision;
        let is_provider = symbol.is_provider();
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
                    if app.is_pinned(Rows::Outline, index) {
                        return app.fold_pinned(Rows::Outline, index, w, cx);
                    }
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
        let runs = match self.tabs.get(self.active) {
            Some(Tab::Notebook(book)) => book.entry_runs(symbol),
            _ => false,
        };
        let tools = self.entry_tools(symbol, index, cx);
        let title = match is_provider {
            true => symbol.name.clone(),
            false => format!("{} ({})", symbol.name, symbol.kind_label().to_lowercase()),
        };
        let problems = match problem {
            Some((0, _)) => Some("Contains elements with problems".to_owned()),
            Some((1, _)) => Some("1 problem in this element".into()),
            Some((count, _)) => Some(format!("{count} problems in this element")),
            None => None,
        };
        let note = problems.as_deref().unwrap_or_default();
        let spoken = roles::words([&*title, note]);
        let tip = match problems.as_deref().filter(|_| options.badges) {
            Some(problems) => format!("{title}\n{problems}"),
            None => title,
        };
        let row_colors = self.list_colors(&state.focus, cx);
        let hit = theme::color(cx, "list.highlightForeground", colors.sidebar, colors.link);
        Some(
            list_row(index, state.selected() == Some(index), row_colors)
                .group("outline-row")
                .relative()
                .says(spoken)
                .branch(found.depth, found.open)
                .follows(state.selected() == Some(index), self)
                .h(px(ROW))
                .pl(px(10. + self.indent_of(found.depth)))
                .text_color(rgb(text))
                .map(|s| match chevron {
                    Some(chevron) => s.child(chevron),
                    None => s.child(div().w(px(16.)).flex_shrink_0()),
                })
                .when(options.icons && !is_provider, |s| {
                    let glyph = match runs {
                        true => self.product_icons.get("sync", icons::sync()),
                        false => symbol.glyph().unwrap_or(icons::INFO),
                    };
                    s.child(icon(glyph, 16., symbol.color(colors.sidebar_text, cx)))
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(symbol.deprecated, |s| s.line_through())
                        .child(marked(&symbol.name, &found.hits, hit)),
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
                .children(tools)
                .map(|s| match state.file() {
                    Some(path) if path.is_absolute() && state.book().is_none() && !is_provider => {
                        file_drop::symbol(s, path, &symbol.name, symbol.extent(), cx)
                    }
                    _ => s,
                })
                .map(|s| self.tip(s, (Rows::Outline, index), tip, cx))
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    if app.takes_pinned(Rows::Outline, index, event, w, cx) {
                        return;
                    }
                    let side = event.modifiers().secondary(cx) || event.modifiers().alt;
                    let whole = event.click_count() == 2;
                    if app.click_opens(event) {
                        app.open_symbol((revision, index), whole, side, w, cx);
                    } else if app.outline.revision == revision {
                        app.outline.select(index);
                        w.focus(&app.outline.focus, cx);
                        cx.notify();
                    }
                })),
        )
    }
}
