use super::*;
use crate::workbench::list_commands::List;
use gpui::{HighlightStyle, StyledText};
use problems::table::{self, Column};

/// A filter as a button that stays pressed.
struct Toggle {
    id: &'static str,
    title: &'static str,
    name: &'static str,
    glyph: &'static [u8],
    on: bool,
}

impl Workbench {
    pub(super) fn problems_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let panel = &self.problem_view;
        let generation = panel.generation;
        let count = panel.tree.rows.len();
        let mut body = col().size_full().child(self.problem_bar(cx));
        if count == 0 {
            body = body.child(self.no_problems(cx));
        } else {
            if panel.tree.table {
                body = body.child(self.problem_header(cx));
            }
            let rows = uniform_list(
                "problems-results",
                count,
                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                    if app.problem_view.generation != generation {
                        return Vec::new();
                    }
                    range.map(|row| app.problem_row(row, cx)).collect()
                }),
            )
            .flex_1()
            .min_h_0()
            .track_scroll(&panel.scroll)
            .text_color(rgb(colors.text));
            body = body.child(self.dress(List::Problems, rows, cx));
        }
        #[cfg(feature = "smoke")]
        let body = body.on_children_prepainted(cx.processor(|app, bounds, _, _| {
            app.problem_view.bounds = bounds;
        }));
        body.id("problems-panel")
            .rows("Problems", count)
            .track_focus(&panel.focus)
    }

    /// The filter with its buttons, and what changes the list.
    fn problem_bar(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let panel = &self.problem_view;
        // Without room beside the filter, the buttons go below it.
        let line = row()
            .flex_wrap()
            .flex_shrink_0()
            .px(px(12.))
            .pb(px(5.))
            .gap(px(4.))
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(150.))
                    .mr(px(6.))
                    .child(Input::new(&panel.query).field(colors).cleanable(true)),
            )
            .children(panel.filtered().map(|text| {
                div()
                    .flex_shrink_0()
                    .px(px(6.))
                    .rounded(px(8.))
                    .counted(colors)
                    .text_size(px(11.))
                    .child(text)
            }));
        let tools = self.tool_row("problems", "Problems", cx, |cx| self.problem_tools(cx));
        line.child(tools)
    }

    fn problem_tools(&self, cx: &mut Context<Self>) -> Div {
        let panel = &self.problem_view;
        let colors = theme::palette(cx);
        let mut buttons = row().flex_shrink_0().gap(px(4.));
        for (index, (id, label, level)) in [
            (problems::ERRORS, "Show Errors", "error"),
            (problems::WARNINGS, "Show Warnings", "warn"),
            (problems::INFO, "Show Infos", "info"),
        ]
        .into_iter()
        .enumerate()
        {
            let button = tool_button(id, label, cx)
                .w_auto()
                .px(px(5.))
                .gap(px(3.))
                .when(!panel.filter.hidden[index], |s| s.toggled(cx))
                .when(panel.filter.hidden[index], |s| s.opacity(0.5))
                .child(severity(level, cx))
                .child(panel.rows.counts[index].to_string())
                .on_click(cx.listener(move |app, _, w, cx| app.problem_command(id, w, cx)));
            buttons = buttons.child(self.in_header(button, cx));
        }
        for toggle in [
            Toggle {
                id: problems::ACTIVE,
                title: "Show Active File Only",
                name: "file",
                glyph: icons::FILE,
                on: panel.filter.active_only,
            },
            Toggle {
                id: problems::EXCLUDED,
                title: "Hide Excluded Files",
                name: "exclude",
                glyph: icons::drawn('\u{eae5}'),
                on: panel.filter.skip_excluded,
            },
        ] {
            let glyph = self.product_icons.get(toggle.name, toggle.glyph);
            buttons = buttons.child(
                self.fixed_tool(toggle.id, glyph, toggle.title, cx)
                    .when(toggle.on, |s| s.border_1().switched(colors)),
            );
        }
        if panel.filter.enabled() {
            let glyph = self
                .product_icons
                .get("clear-all", icons::drawn('\u{eabf}'));
            buttons =
                buttons.child(self.fixed_tool(problems::RESET, glyph, "Clear All Filters", cx));
        }
        let table = panel.tree.table;
        let (id, title, name, glyph) = match table {
            true => (problems::TREE, "View as Tree", "list-tree", '\u{eb86}'),
            false => (problems::TABLE, "View as Table", "list-flat", '\u{eb84}'),
        };
        let glyph = self.product_icons.get(name, icons::drawn(glyph));
        let bar = self.toolbar(toolbars::VIEW, cx);
        buttons = buttons.children(self.head_tool(&bar, id, glyph, title, cx));
        if !table && !panel.tree.rows.is_empty() {
            let (id, title, name, glyph) = match panel.tree.first_marker {
                Some(_) => (
                    problems::COLLAPSE,
                    "Collapse All",
                    "collapse-all",
                    icons::COLLAPSE,
                ),
                None => (
                    problems::EXPAND,
                    "Expand All",
                    "expand-all",
                    icons::expand_all(),
                ),
            };
            let glyph = self.product_icons.get(name, glyph);
            buttons = buttons.children(self.head_tool(&bar, id, glyph, title, cx));
        }
        buttons.children(self.hidden_button(&bar, "problems-hidden", cx))
    }

    fn no_problems(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let panel = &self.problem_view;
        let message = if self.problems.is_empty() {
            "No problems have been detected in the workspace."
        } else if panel.filter.active_only
            && panel.rows.counts == [0; 3]
            && panel.filter.text.trim().is_empty()
        {
            "No problems have been detected in the current file."
        } else {
            "No results found with provided filter criteria."
        };
        row()
            .px(px(18.))
            .gap(px(8.))
            .text_size(px(12.))
            .text_color(rgb(colors.dim))
            .child(div().min_w_0().truncate().child(gpui::text!(message)))
            .when(panel.filter.enabled(), |s| {
                s.child(
                    div()
                        .id("reset-empty-problems")
                        .text_color(rgb(colors.link))
                        .cursor_pointer()
                        .link("Clear Filters", cx)
                        .child("Clear Filters")
                        .on_click(
                            cx.listener(|app, _, w, cx| {
                                app.problem_command(problems::RESET, w, cx)
                            }),
                        ),
                )
            })
    }

    /// Text with what the filter found in bold.
    fn marked_text(&self, text: &str) -> StyledText {
        self.marked_with(text, problems::filter::Text::in_message)
    }

    /// The same for a file, a source or a code.
    fn marked_name(&self, name: &str) -> StyledText {
        self.marked_with(name, problems::filter::Text::in_name)
    }

    fn marked_with(
        &self,
        text: &str,
        find: impl Fn(&problems::filter::Text, &str) -> Vec<std::ops::Range<usize>>,
    ) -> StyledText {
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let sought = self.problem_view.rows.text.iter();
        let found = sought.flat_map(|sought| find(sought, text));
        let found: Vec<_> = found.map(|range| (range, bold)).collect();
        StyledText::new(text.to_owned()).with_highlights(found)
    }

    /// The code of a problem. It opens the page that explains it.
    fn problem_code(
        &self,
        ix: usize,
        code: &host::ProblemCode,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let text = self.marked_name(&code.value);
        let link = code.target.as_deref();
        let Some(url) = link.and_then(browsers::web_link) else {
            return div().truncate().child(text).into_any_element();
        };
        let tip = url.clone();
        div()
            .id(("problem-code", ix))
            .named(Role::Link, code.value.clone())
            .truncate()
            .underline()
            .text_color(rgb(theme::palette(cx).link))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.open_page(&url, sites::From::Elsewhere, false, w, cx);
            }))
            .child(text)
            .into_any_element()
    }

    pub(super) fn problem_row(&self, i: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let panel = &self.problem_view;
        let generation = panel.generation;
        let colors = self.list_colors(&panel.focus, cx);
        let selected = panel.tree.is_chosen(i);
        let cursor = panel.tree.selected == Some(i);
        let line = list_row(i, selected, colors)
            .when(cursor && (!selected || panel.tree.many()), |s| {
                s.border_1().border_color(gpui::rgba(colors.row_line))
            });
        let line = line.follows(cursor, self);
        let line = self.problem_named(line, &panel.tree.rows[i]);
        let bar = self.row_buttons(
            "problem",
            cursor.then_some(&panel.focus),
            &panel.tree.name(i),
        );
        let (line, tooltip) =
            match panel.tree.rows[i] {
                problems::Row::File {
                    first,
                    count,
                    expanded,
                } => self.problem_file_line(line, i, first, (count, expanded), cx),
                problems::Row::Marker { index, .. } if panel.tree.table => {
                    self.problem_cells(line, i, index, cx)
                }
                problems::Row::Marker {
                    index, open, lines, ..
                } => self.problem_line(line, i, index, (open, lines), cx),
                problems::Row::Line {
                    index, line: at, ..
                } => {
                    let problem = &self.problems[index];
                    let text = problem.message.lines().nth(at).unwrap_or_default();
                    let text = short(text);
                    let line = line
                        .pl(px(49. + self.indent_of(1)))
                        .child(div().min_w_0().truncate().child(self.marked_text(&text)));
                    (line, problem.message.clone())
                }
                problems::Row::Related { index, place, .. } => {
                    let place = &self.problems[index].related[place];
                    let at = position(place.line, place.character);
                    let tooltip = format!(
                        "{} {at}\n{}",
                        crate::remote::label(&place.path),
                        place.message
                    );
                    let line =
                        line.pl(px(48. + self.indent_of(2)))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(rgb(colors.dim))
                                    .child(self.marked_name(&self.text_name(&place.path))),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(rgb(colors.dim))
                                    .child(format!("{at}:")),
                            )
                            .child(div().min_w_0().truncate().child(
                                self.marked_text(&place.message.replace(['\r', '\n'], " ")),
                            ));
                    (line, tooltip)
                }
            };
        let line = bar.close(line, cx);
        self.tip(line, (List::Problems, i), tooltip, cx)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.problem_menu(generation, i, event.position, w, cx);
                }),
            )
            .on_click(cx.listener(move |app, event, w, cx| {
                app.problem_clicked(generation, i, event, w, cx)
            }))
    }

    /// What a screen reader says for a row.
    fn problem_named(&self, line: Stateful<Div>, row: &problems::Row) -> Stateful<Div> {
        match *row {
            problems::Row::File {
                first,
                count,
                expanded,
            } => {
                let path = self.workspace.project.relative(&self.problems[first].path);
                let count = roles::counted(count, "problem");
                line.says(roles::words([&*path.to_string_lossy(), &count]))
                    .branch(0, Some(expanded))
            }
            problems::Row::Marker { index, open, .. } => line
                .says(roles::problem_words(&self.problems[index]))
                .branch(1, open),
            problems::Row::Line {
                index, line: at, ..
            } => {
                let text = self.problems[index].message.lines().nth(at);
                line.says(roles::words(text)).branch(2, None)
            }
            problems::Row::Related { index, place, .. } => {
                let place = &self.problems[index].related[place];
                let at = format!("{}, line {}", name(&place.path), place.line + 1);
                line.says(roles::words([&*place.message, &at]))
                    .branch(2, None)
            }
        }
    }

    fn problem_file_line(
        &self,
        line: Stateful<Div>,
        i: usize,
        first: usize,
        (count, expanded): (usize, bool),
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, String) {
        let generation = self.problem_view.generation;
        let colors = theme::palette(cx);
        let path = &self.problems[first].path;
        let label = self.workspace.project.relative(self.text_file(path));
        let directory = label
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .to_string_lossy()
            .into_owned();
        let line = line
            .pl(px(8.))
            .child(
                div()
                    .id(("problem-file", i))
                    .flex_shrink_0()
                    .child(self.fold_mark(
                        (List::Problems, i),
                        self.problem_arrow(expanded, colors),
                        cx,
                    ))
                    .when(self.waits_to_expand(), |s| {
                        s.on_click(cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            app.toggle_problem(generation, i, false, cx);
                        }))
                    }),
            )
            .child(self.file_icons.file(path, document::language(path), cx))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(self.marked_name(&self.text_name(path))),
            )
            .child(
                div()
                    .min_w_0()
                    .max_w(relative(0.5))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(directory),
            )
            .child(count_badge(count as u64, colors));
        (line, format!("{} · {count}", crate::remote::label(path)))
    }

    fn problem_arrow(&self, open: bool, colors: theme::Palette) -> gpui::Svg {
        let glyph = match open {
            true => self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
            false => (self.product_icons).get("chevron-right", icons::CHEVRON_RIGHT),
        };
        icon(glyph, 16., colors.icon)
    }

    /// The button for quick fixes of the row with the cursor.
    fn problem_fix(&self, i: usize, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let panel = &self.problem_view;
        if panel.tree.selected != Some(i) || self.host.is_none() {
            return None;
        }
        let generation = panel.generation;
        let color = theme::palette(cx).link;
        let glyph = self.product_icons.get("light-bulb", icons::lightbulb());
        let button = tool_button(("problem-fix", i), "Show fixes", cx).size(px(18.));
        let button =
            button
                .child(icon(glyph, 15., color))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.run_on_problem(generation, i, problems::FIX, w, cx);
                }));
        Some(self.in_row("fix", button, cx))
    }

    /// A problem below its file, with everything on its first line.
    fn problem_line(
        &self,
        line: Stateful<Div>,
        i: usize,
        index: usize,
        (open, lines): (Option<bool>, Option<bool>),
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, String) {
        let colors = theme::palette(cx);
        let generation = self.problem_view.generation;
        let problem = &self.problems[index];
        let text = short(problem.message.lines().next().unwrap_or_default());
        let dim = || {
            row()
                .flex_shrink_0()
                .max_w(relative(0.3))
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
        };
        let details = dim()
            .children(
                problem
                    .source
                    .as_deref()
                    .map(|source| div().min_w_0().truncate().child(self.marked_name(source))),
            )
            .children(problem.code.as_ref().map(|code| {
                row()
                    .min_w_0()
                    .child("(")
                    .child(self.problem_code(i, code, cx))
                    .child(")")
            }));
        let twistie = match open {
            Some(open) => div()
                .id(("problem-places", i))
                .size(px(16.))
                .flex_shrink_0()
                .child(self.problem_arrow(open, colors))
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.toggle_problem(generation, i, false, cx);
                })),
            None => div()
                .id(("problem-places", i))
                .size(px(16.))
                .flex_shrink_0(),
        };
        let more = lines.map(|all| {
            let (title, name, glyph) = match all {
                true => ("Show message in single line", "chevron-up", '\u{eab7}'),
                false => ("Show message in multiple lines", "chevron-down", '\u{eab4}'),
            };
            let glyph = self.product_icons.get(name, icons::drawn(glyph));
            let button = tool_button(("problem-lines", i), title, cx)
                .size(px(18.))
                .child(icon(glyph, 14., colors.icon))
                .on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.toggle_problem(generation, i, true, cx);
                }));
            self.in_row("lines", button, cx)
        });
        let line = line
            .pl(px(8. + self.indent_of(1)))
            .child(twistie)
            .child(severity(&problem.severity, cx))
            .child(div().min_w_0().truncate().child(self.marked_text(&text)))
            .child(details)
            .child(dim().child(position(problem.line, problem.character)))
            .children(more)
            .child(spacer())
            .children(self.problem_fix(i, cx));
        (line, problem.message.clone())
    }

    /// The columns take the same share of the header and of each row.
    fn problem_cell(&self, column: Column) -> Div {
        let cell = row().h_full().min_w_0().overflow_hidden().pl(px(10.));
        let share = |cell: Div, share: f32| cell.flex_basis(px(0.)).flex_grow(share);
        if let Some(part) = self.problem_view.widths[column as usize] {
            return cell.w(relative(part));
        }
        match column {
            Column::Severity => cell.w(px(36.)).flex_shrink_0(),
            Column::Code | Column::Source => share(cell, 1.).min_w(px(70.)).max_w(px(300.)),
            Column::Message => share(cell, 4.),
            Column::File => share(cell, 2.),
        }
    }

    fn problem_header(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let sort = self.problem_view.sort;
        let cells = Column::ALL.into_iter().map(|column| {
            let arrow = sort.filter(|sort| sort.by == column).map(|sort| {
                let (name, glyph) = match sort.down {
                    true => ("arrow-down", '\u{ea9a}'),
                    false => ("arrow-up", '\u{eaa1}'),
                };
                let glyph = self.product_icons.get(name, icons::drawn(glyph));
                icon(glyph, 12., colors.icon)
            });
            let tip = match column {
                Column::Severity => "Sort by Severity",
                Column::Code => "Sort by Code",
                Column::Message => "Sort by Message",
                Column::File => "Sort by File",
                Column::Source => "Sort by Source",
            };
            self.problem_cell(column)
                .id(("problem-column", column as usize))
                .named(Role::Button, tip)
                .gap(px(4.))
                .cursor_pointer()
                .hover(|s| s.hovered(colors))
                .font_weight(FontWeight::SEMIBOLD)
                .children((!column.title().is_empty()).then(|| column.title()))
                .children(arrow)
                .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .on_click(cx.listener(move |app, _, _, cx| app.sort_problems(column, cx)))
        });
        row()
            .w_full()
            .h(px(24.))
            .flex_shrink_0()
            .text_size(px(12.))
            .pr(px(8.))
            .children(cells)
    }

    /// A problem as a row of the table.
    fn problem_cells(
        &self,
        line: Stateful<Div>,
        i: usize,
        index: usize,
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, String) {
        let colors = theme::palette(cx);
        let problem = &self.problems[index];
        let text = |text: StyledText| div().min_w_0().truncate().child(text);
        let mut line = line.gap(px(0.)).text_size(px(12.));
        for column in Column::ALL {
            let cell = self.problem_cell(column).gap(px(4.));
            line = line.child(match column {
                Column::Severity => match self.problem_fix(i, cx) {
                    Some(fix) => cell.child(fix),
                    None => cell.child(severity(&problem.severity, cx)),
                },
                Column::Code => match (&problem.source, &problem.code) {
                    (Some(source), Some(code)) if table::coded(problem).is_some() => {
                        cell.child(text(self.marked_name(source))).child(
                            row()
                                .min_w_0()
                                .child("(")
                                .child(self.problem_code(i, code, cx))
                                .child(")"),
                        )
                    }
                    _ => cell.child("-"),
                },
                Column::Message => {
                    let message = problem.message.replace(['\r', '\n'], " ");
                    cell.child(text(self.marked_text(&short(&message))))
                }
                Column::File => {
                    let path = self.text_file(&problem.path);
                    let label = self.workspace.project.relative(path);
                    let label = label.with_file_name(self.text_name(&problem.path));
                    cell.child(text(self.marked_text(&label.to_string_lossy())))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(rgb(colors.dim))
                                .child(position(problem.line, problem.character)),
                        )
                }
                Column::Source => {
                    let source = problem.source.as_deref().unwrap_or_default();
                    cell.child(text(self.marked_name(source)))
                }
            });
        }
        let at = position(problem.line, problem.character);
        let tooltip = format!(
            "{} {at}\n{}",
            crate::remote::label(&problem.path),
            problem.message
        );
        (line, tooltip)
    }
}

fn position(line: usize, character: usize) -> String {
    format!("[Ln {}, Col {}]", line + 1, character + 1)
}

/// A line that is too long to draw ends early.
fn short(text: &str) -> String {
    match text.char_indices().nth(1000) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_owned(),
    }
}
