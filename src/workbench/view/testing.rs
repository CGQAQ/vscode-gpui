use super::*;
use host::testing::Watch;

pub(super) const ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linejoin="round" stroke-linecap="round"><path d="M8 2h8m-6 0v7l-7 11q-1 2 2 2h14q3 0 2-2L14 9V2M7 14h10"/></svg>"#;
pub(super) const RUN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M3 2v12l10-6z"/></svg>"#;
pub(super) const STOP: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="3" y="3" width="10" height="10" rx="1.5"/></svg>"#;

pub(super) const FILTER: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="none" stroke="black" stroke-width="1.2" stroke-linejoin="round" d="M1.5 2h13L10 8v4l-4 2V8z"/></svg>"#;

const WATCH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="none" stroke="black" stroke-width="1.3" d="M13.5 6A6 6 0 1 0 14 9M10 6h4V2"/><path d="M6 5v6l5-3z"/></svg>"#;
const WATCHING: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="none" stroke="black" stroke-width="1.3" d="M13.5 6A6 6 0 1 0 14 9M10 6h4V2"/><rect x="6" y="6" width="4" height="4"/></svg>"#;

impl Workbench {
    pub(super) fn continuous_control(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        if !self.testing.watching {
            return tool(
                "testing.startContinuousRun",
                WATCH,
                "Start Continuous Run",
                cx,
            );
        }
        tool_button("testing.stopContinuousRun", "Stop Continuous Run", cx)
            .child(icon(WATCHING, 16., theme::palette(cx).link))
            .on_click(
                cx.listener(|app, _, w, cx| app.command(&Cmd("testing.stopContinuousRun"), w, cx)),
            )
    }

    pub(super) fn testing_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let body = col().flex_1().min_h_0().text_size(px(13.));
        let historical = self.testing.historical.as_ref();
        if self.testing.items.is_empty()
            && historical.is_none()
            && !self.filters_tests()
            && self.coverage.files.is_empty()
        {
            let text = "No tests discovered. Open a project with a testing extension enabled.";
            let own = [
                Item::own("", 5., &[(text, "")]),
                Item::own("", 10., &[("Show Extensions", "extensions")]),
            ];
            return body.children(self.empty_view("workbench.view.testing", &own, cx));
        }
        let empty = self.testing.items.is_empty() && historical.is_none() && self.filters_tests();
        let body = body
            .child(self.test_filter_bar(cx))
            .when(empty, |body| body.child(self.no_match(cx)));
        body.when_some(historical, |body, past| {
            let id = past.id.clone();
            body.child(
                col()
                    .gap(px(4.))
                    .px(px(10.))
                    .pb(px(8.))
                    .border_b_1()
                    .border_color(rgb(colors.border))
                    .child(
                        row()
                            .gap(px(5.))
                            .child(
                                tool_button("live-results", "Back to Live Results", cx)
                                    .child(icon(icons::ARROW_LEFT, 16., colors.text))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.test_action("live", None, cx)
                                    })),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(past.title.clone()),
                            )
                            .when(!self.testing.running, |row| {
                                row.child(
                                    tool_button("rerun-historical", "Rerun These Tests", cx)
                                        .child(icon(RUN, 16., colors.added))
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            app.test_action("rerun", Some(&id), cx)
                                        })),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(colors.dim))
                            .child(past.time.clone()),
                    )
                    .child(div().text_size(px(12.)).child(past.summary.clone())),
            )
        })
        .when(!self.testing.items.is_empty(), |body| {
            body.child(
                uniform_list(
                    "testing-tree",
                    self.testing.items.len(),
                    cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                        range.map(|ix| app.test_row(ix, cx)).collect()
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
        })
        .when(!self.coverage.files.is_empty(), |body| {
            body.child(self.coverage_view(cx))
        })
    }

    fn test_filter_bar(&self, cx: &mut Context<Self>) -> Div {
        use crate::workbench::test_filter::{FUZZY, TERMS, Toggle};
        use gpui_kit::component::native_menu::NativeMenu;
        let colors = theme::palette(cx);
        row()
            .flex_shrink_0()
            .px(px(10.))
            .pb(px(5.))
            .gap(px(4.))
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.test_filter.query).cleanable(true)),
            )
            .child(
                tool_button("test-filters", "More Filters...", cx)
                    .child(icon(FILTER, 16., colors.text))
                    .on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                        let mut menu = NativeMenu::new();
                        for (term, label) in TERMS {
                            let on = app.has_filter_term(term);
                            menu = menu.menu_with_check(label, on, Box::new(Toggle(term)));
                        }
                        menu.separator()
                            .menu_with_check(
                                FUZZY,
                                app.has_filter_term(FUZZY),
                                Box::new(Toggle(FUZZY)),
                            )
                            .show(event.position(), w, cx);
                    })),
            )
    }

    /// Shown when the filter leaves no test.
    fn no_match(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let file = self.filters_active_file();
        col()
            .px(px(14.))
            .gap(px(8.))
            .text_color(rgb(colors.dim))
            .child(if file {
                "No tests were found in this file."
            } else {
                "No tests match the filter."
            })
            .when(file, |s| {
                s.child(
                    button_base("show-workspace-tests", "Show Workspace Tests", cx).on_click(
                        cx.listener(|app, _, w, cx| app.toggle_test_filter("@doc", w, cx)),
                    ),
                )
            })
    }

    fn coverage_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        col()
            .h(relative(0.30))
            .min_h_0()
            .border_t_1()
            .border_color(rgb(colors.border))
            .child(
                row()
                    .h(px(28.))
                    .px(px(9.))
                    .flex_shrink_0()
                    .child(label("TEST COVERAGE"))
                    .child(spacer())
                    .when(self.coverage.can_filter(), |row| {
                        row.child(tool(
                            coverage::FILTER,
                            FILTER,
                            "Filter Coverage by Test",
                            cx,
                        ))
                    })
                    .child(tool(
                        coverage::PREVIOUS,
                        icons::ARROW_LEFT,
                        "Previous Uncovered Line",
                        cx,
                    ))
                    .child(tool(
                        coverage::NEXT,
                        icons::ARROW_RIGHT,
                        "Next Uncovered Line",
                        cx,
                    ))
                    .child(tool(
                        coverage::CLOSE,
                        icons::CLOSE,
                        "Close Test Coverage",
                        cx,
                    )),
            )
            .when_some(self.coverage.filtered_test(), |body, test| {
                let title = format!("Showing coverage for {} · {}", test.label, test.description);
                body.child(
                    row()
                        .h(px(24.))
                        .px(px(9.))
                        .flex_shrink_0()
                        .gap(px(5.))
                        .child(
                            div()
                                .id("coverage-selected-test")
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .text_color(rgb(colors.link))
                                .cursor_pointer()
                                .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                                .child(test.label.clone())
                                .on_click(cx.listener(|app, _, w, cx| {
                                    app.command(&Cmd(coverage::FILTER), w, cx)
                                })),
                        )
                        .child(tool(
                            coverage::CLEAR_FILTER,
                            icons::CLOSE,
                            "Show All Tests",
                            cx,
                        )),
                )
            })
            .when(self.coverage.rows.is_empty(), |body| {
                body.child(
                    div()
                        .px(px(10.))
                        .text_color(rgb(colors.dim))
                        .child("No matching files."),
                )
            })
            .when_some(self.coverage.message.clone(), |body, msg| {
                body.child(
                    div()
                        .px(px(10.))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(rgb(colors.dim))
                        .child(msg),
                )
            })
            .child(
                uniform_list(
                    "test-coverage",
                    self.coverage.rows.len(),
                    cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|i| app.coverage_row(app.coverage.rows[i], cx))
                            .collect()
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
    }

    fn coverage_row(&self, ix: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let file = &self.coverage.files[ix].file;
        let id = file.id.clone();
        // Aggregate counts belong to the run, never to an individual test.
        let filter = self.coverage.filtered_test();
        let title = if let Some(test) = filter {
            format!("{} · {}", file.path.display(), test.label)
        } else {
            format!(
                "{} · {} of {} statements covered",
                file.path.display(),
                file.covered,
                file.total
            )
        };
        row()
            .id(("test-coverage-file", ix))
            .h(px(24.))
            .w_full()
            .px(px(10.))
            .gap(px(6.))
            .cursor_pointer()
            .when(self.coverage.selected(&id), |row| {
                row.bg(rgb(colors.selected))
            })
            .hover(move |s| s.bg(rgb(colors.hover)))
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .child(div().min_w_0().truncate().child(name(&file.path)))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .truncate()
                    .child(file.task.clone()),
            )
            .child(spacer())
            .when(filter.is_none(), |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .child(format!("{}/{}", file.covered, file.total)),
                )
            })
            .on_click(cx.listener(move |app, _, w, cx| app.open_coverage(&id, w, cx)))
    }

    fn test_row(&self, ix: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let item = &self.testing.items[ix];
        let (mark, tint) = match item.state.as_str() {
            "passed" => ("✓", colors.added),
            "failed" | "errored" => ("✕", 0xe8675e),
            "running" => ("●", colors.link),
            "queued" => ("…", colors.dim),
            "skipped" => ("⊘", colors.dim),
            _ if !item.error.is_empty() => ("!", 0xe8675e),
            _ => ("○", colors.dim),
        };
        let id = item.id.clone();
        let broken = matches!(item.state.as_str(), "failed" | "errored");
        let toggle = item.expandable;
        let path = item.path.clone();
        let pos = Pos {
            line: item.line,
            character: item.column,
        };
        let title = if item.error.is_empty() {
            format!("{} — {}", item.label, item.state)
        } else {
            item.error.clone()
        };
        row()
            .id(("test", ix))
            .group("test-row")
            .w_full()
            .h(px(24.))
            .pl(px(4. + item.depth as f32 * 12.))
            .pr(px(6.))
            .gap(px(4.))
            .hover(|s| s.bg(rgb(colors.hover)))
            .cursor_pointer()
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .on_click(cx.listener(move |app, _, window, cx| {
                if toggle {
                    app.test_action("toggle", Some(&id), cx);
                } else if broken && app.peek_test(&id, window, cx) {
                    // What went wrong is of more use than the source.
                } else if let Some(path) = &path {
                    app.open_file(path, Some(pos), window, cx);
                }
            }))
            .child(div().w(px(14.)).flex_shrink_0().when(toggle, |s| {
                s.child(icon(
                    if item.expanded {
                        icons::CHEVRON_DOWN
                    } else {
                        icons::CHEVRON_RIGHT
                    },
                    14.,
                    colors.sidebar_text,
                ))
            }))
            .child(div().text_color(rgb(tint)).child(mark))
            .child(div().truncate().child(item.label.clone()))
            .when_some(item.description.clone(), |s, description| {
                s.child(
                    div()
                        .truncate()
                        .text_color(rgb(colors.dim))
                        .child(description),
                )
            })
            .child(spacer())
            .when_some(item.duration, |s, duration| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child(format!("{duration} ms")),
                )
            })
            .when_some(item.watch, |s, watch| {
                let id = item.id.clone();
                let (tip, glyph, tint) = match watch {
                    Watch::Active => ("Stop Continuous Run", WATCHING, colors.link),
                    Watch::Inherited => ("Continuous Run enabled by parent", WATCH, colors.dim),
                    Watch::Available => (
                        "Start Continuous Run (Shift-click to choose profiles)",
                        WATCH,
                        colors.text,
                    ),
                };
                s.child(
                    tool_button(("watch-test", ix), tip, cx)
                        .size(px(20.))
                        .child(icon(glyph, 15., tint))
                        .when(watch != Watch::Active, |s| {
                            s.invisible().group_hover("test-row", |s| s.visible())
                        })
                        .when(watch != Watch::Inherited, |s| {
                            s.on_click(cx.listener(move |app, event: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let op = if watch == Watch::Active {
                                    "unwatch"
                                } else if event.modifiers().shift {
                                    "watchUsing"
                                } else {
                                    "watch"
                                };
                                app.test_action(op, Some(&id), cx);
                            }))
                        }),
                )
            })
            .when(item.runnable && !self.testing.running, |s| {
                let id = item.id.clone();
                s.child(
                    row()
                        .id(("run-test", ix))
                        .size(px(20.))
                        .flex_shrink_0()
                        .justify_center()
                        .rounded(px(3.))
                        .hover(|s| s.bg(rgb(colors.selected)))
                        .tooltip(|w, cx| Tooltip::new("Run Test").build(w, cx))
                        .child(icon(RUN, 15., colors.added))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            app.test_action("run", Some(&id), cx);
                        })),
                )
            })
    }
}
