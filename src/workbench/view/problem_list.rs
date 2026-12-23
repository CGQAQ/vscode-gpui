use super::*;

impl Workbench {
    pub(super) fn problems_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let panel = &self.problem_view;
        let generation = panel.generation;
        let count = panel.tree.rows.len();
        let mut bar = row()
            .flex_shrink_0()
            .px(px(12.))
            .pb(px(5.))
            .gap(px(4.))
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mr(px(6.))
                    .child(Input::new(&panel.query).cleanable(true)),
            );
        for (index, (id, label, level)) in [
            (problems::ERRORS, "Show Errors", "error"),
            (problems::WARNINGS, "Show Warnings", "warn"),
            (problems::INFO, "Show Information and Hints", "info"),
        ]
        .into_iter()
        .enumerate()
        {
            bar = bar.child(
                tool_button(id, label, cx)
                    .w_auto()
                    .px(px(5.))
                    .gap(px(3.))
                    .when(!panel.filter.hidden[index], |s| s.bg(rgb(colors.selected)))
                    .when(panel.filter.hidden[index], |s| s.opacity(0.5))
                    .child(severity(level))
                    .child(panel.rows.counts[index].to_string())
                    .on_click(cx.listener(move |app, _, w, cx| app.problem_command(id, w, cx))),
            );
        }
        bar = bar.child(
            tool(problems::ACTIVE, icons::FILE, "Show Active File Only", cx).when(
                panel.filter.active_only,
                |s| {
                    s.bg(rgb(colors.selected))
                        .border_1()
                        .border_color(rgb(colors.accent))
                },
            ),
        );
        if count > 0 {
            bar = bar.child(if panel.tree.first_marker.is_some() {
                tool(problems::COLLAPSE, icons::COLLAPSE, "Collapse All", cx)
            } else {
                tool(problems::EXPAND, icons::CHEVRON_DOWN, "Expand All", cx)
            });
        }
        if panel.filter.enabled() {
            bar = bar.child(tool(problems::RESET, icons::CLOSE, "Clear All Filters", cx));
        }
        let mut body = col().size_full().child(bar);
        if count == 0 {
            let message = if self.problems.is_empty() {
                "No problems have been detected in the workspace."
            } else if panel.filter.active_only
                && panel.rows.counts == [0; 3]
                && panel.filter.text.trim().is_empty()
            {
                "No problems have been detected in the current file."
            } else {
                "No problems match the current filters."
            };
            body = body.child(
                row()
                    .px(px(18.))
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(div().min_w_0().truncate().child(message))
                    .when(panel.filter.enabled(), |s| {
                        s.child(
                            div()
                                .id("reset-empty-problems")
                                .text_color(rgb(colors.link))
                                .cursor_pointer()
                                .hover(|s| s.underline())
                                .child("Clear Filters")
                                .on_click(cx.listener(|app, _, w, cx| {
                                    app.problem_command(problems::RESET, w, cx)
                                })),
                        )
                    }),
            );
        } else {
            body = body.child(
                uniform_list(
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
                .track_scroll(&panel.scroll),
            );
        }
        #[cfg(feature = "smoke")]
        let body = body.on_children_prepainted(cx.processor(|app, bounds, _, _| {
            app.problem_view.bounds = bounds;
        }));
        body.id("problems-panel").track_focus(&panel.focus)
    }

    fn problem_row(&self, i: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let panel = &self.problem_view;
        let generation = panel.generation;
        let selected = panel.tree.selected == Some(i);
        let colors = theme::palette(cx);
        let index = match panel.tree.rows[i] {
            problems::Row::Marker { index, .. } => index,
            problems::Row::File {
                first,
                count,
                expanded,
            } => {
                let path = &self.problems[first].path;
                let label = self.workspace.project.relative(path);
                let directory = label
                    .parent()
                    .unwrap_or_else(|| Path::new(""))
                    .to_string_lossy()
                    .into_owned();
                let tooltip = format!("{} · {count}", path.display());
                let glyph = if expanded {
                    icons::CHEVRON_DOWN
                } else {
                    icons::CHEVRON_RIGHT
                };
                return list_row(i, selected, colors)
                    .pl(px(8.))
                    .child(
                        div()
                            .id("chevron")
                            .child(icon(glyph, 16., colors.text))
                            .when(self.waits_to_expand(), |s| {
                                s.on_click(cx.listener(move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    app.open_problem(generation, i, problems::OPEN, w, cx)
                                }))
                            }),
                    )
                    .child(self.file_icons.file(path, document::language(path), cx))
                    .child(div().min_w_0().truncate().child(name(path)))
                    .child(
                        div()
                            .min_w_0()
                            .max_w(relative(0.5))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(rgb(colors.dim))
                            .child(directory),
                    )
                    .child(count_badge(count as u64, colors))
                    .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
                    .on_click(cx.listener(move |app, event, w, cx| {
                        app.click_problem(generation, i, event, w, cx)
                    }));
            }
        };
        let problem = &self.problems[index];
        let line = problem.line + 1;
        let column = problem.character + 1;
        let location = format!("[Ln {line}, Col {column}]");
        let tooltip = format!(
            "{}:{line}:{column}\n{}",
            problem.path.display(),
            problem.message
        );
        list_row(i, selected, colors)
            .pl(px(30.))
            .child(severity(&problem.severity))
            .child(
                div().flex_1().min_w_0().truncate().child(
                    problem
                        .message
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                ),
            )
            .when_some(problem.source.clone(), |s, source| {
                s.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(colors.dim))
                        .max_w(relative(0.2))
                        .truncate()
                        .child(source),
                )
            })
            .child(
                div()
                    .max_w(relative(0.4))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(location),
            )
            .when(selected && self.host.is_some(), |s| {
                s.child(
                    tool_button(("problem-fix", i), "Quick Fix…", cx)
                        .child(icon(icons::lightbulb(), 15., colors.link))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.open_problem(generation, i, problems::FIX, w, cx);
                        })),
                )
            })
            .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
            .on_click(
                cx.listener(move |app, event, w, cx| {
                    app.click_problem(generation, i, event, w, cx)
                }),
            )
    }
}
