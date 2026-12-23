use super::*;
use gpui::{HighlightStyle, StyledText, rgba};

pub(super) fn snippet(hit: &workspace::search::Match, colors: theme::Palette) -> StyledText {
    let mut code = StyledText::new(hit.text.clone());
    if !hit.highlight.is_empty() {
        code = code.with_highlights([(
            hit.highlight.clone(),
            HighlightStyle {
                background_color: Some(rgba(colors.modified << 8 | 0x60).into()),
                ..Default::default()
            },
        )]);
    }
    code
}

impl Workbench {
    pub(super) fn search_results(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let state = &self.search;
        let count = state.matches.len();
        let generation = state.generation;
        let info = if self.workspace.project.is_empty() && count == 0 && state.error.is_none() {
            "No folder is open. Only open files are searched.".into()
        } else if state.searching {
            "Searching…".into()
        } else if state.applying {
            "Replacing…".into()
        } else if let Some(error) = &state.error {
            error.clone()
        } else if state.query.read(cx).value().is_empty() {
            String::new()
        } else if state.truncated {
            format!("First {count} results. Narrow the search to replace all.")
        } else {
            state.result_summary()
        };
        let mut tools = row().mx(px(8.)).gap(px(2.)).text_size(px(12.));
        for (id, title, short, active) in [
            ("search-case", "Match Case", "Aa", state.case),
            ("search-word", "Match Whole Word", "ab", state.word),
            ("search-regex", "Use Regular Expression", ".*", state.regex),
        ] {
            tools = tools.child(
                tool_button(id, title, cx)
                    .when(active, |s| {
                        s.bg(rgb(colors.selected))
                            .border_1()
                            .border_color(rgb(colors.accent))
                    })
                    .child(
                        div()
                            .when(id == "search-word", |s| s.underline())
                            .child(short),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let option = match id {
                            "search-case" => &mut app.search.case,
                            "search-word" => &mut app.search.word,
                            _ => &mut app.search.regex,
                        };
                        *option = !*option;
                        app.run_search(cx);
                    })),
            );
        }
        let filtered = state.ignore_excludes
            || !state.include.read(cx).value().is_empty()
            || !state.exclude.read(cx).value().is_empty();
        tools = tools.child(spacer()).child(
            tool_button("search-filters", "Toggle Search Details", cx)
                .when(filtered || state.filters, |s| s.bg(rgb(colors.selected)))
                .child(icon(icons::ELLIPSIS, 16., colors.text))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.search.filters = !app.search.filters;
                    cx.notify();
                })),
        );
        let mut controls = col().flex_shrink_0().gap(px(4.)).child(
            row()
                .pl(px(2.))
                .pr(px(10.))
                .child(
                    tool_button("search-replace", "Toggle Replace", cx)
                        .child(icon(
                            if state.replacing {
                                icons::CHEVRON_DOWN
                            } else {
                                icons::CHEVRON_RIGHT
                            },
                            16.,
                            colors.text,
                        ))
                        .on_click(cx.listener(|app, _, w, cx| {
                            app.search.replacing = !app.search.replacing;
                            let field = if app.search.replacing {
                                &app.search.replacement
                            } else {
                                &app.search.query
                            };
                            w.focus(&field.focus_handle(cx), cx);
                            app.run_search(cx);
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&state.query).cleanable(true)),
                ),
        );
        if state.replacing {
            controls = controls.child(
                div()
                    .ml(px(25.))
                    .mr(px(10.))
                    .child(Input::new(&state.replacement).cleanable(true)),
            );
            if count > 0 && !state.applying {
                tools = tools.child(
                    row()
                        .id("search-all")
                        .rounded(px(3.))
                        .px(px(6.))
                        .h(px(22.))
                        .cursor_pointer()
                        .bg(rgb(colors.button))
                        .text_color(rgb(colors.button_text))
                        .hover(|s| s.bg(rgb(colors.button_hover)))
                        .child(if state.truncated {
                            "Review…"
                        } else {
                            "Replace All…"
                        })
                        .on_click(cx.listener(move |app, _, w, cx| {
                            if app.search.generation == generation {
                                app.review_replacements(replacement::Scope::Results, w, cx);
                            }
                        })),
                );
            }
        }
        if state.searching {
            tools = tools.child(tool(
                replacement::CANCEL,
                icons::CLOSE,
                "Cancel Search (Esc)",
                cx,
            ));
        }
        controls = controls.child(tools);
        if state.filters {
            controls = controls
                .child(
                    div()
                        .mx(px(10.))
                        .child(Input::new(&state.include).cleanable(true)),
                )
                .child(
                    div()
                        .mx(px(10.))
                        .child(Input::new(&state.exclude).cleanable(true)),
                )
                .child(
                    row()
                        .id("search-use-excludes")
                        .mx(px(10.))
                        .gap(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .child(
                            div()
                                .size(px(15.))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .border_1()
                                .border_color(rgb(colors.dim))
                                .rounded(px(2.))
                                .bg(rgb(colors.input))
                                .when(!state.ignore_excludes, |s| s.child("✓")),
                        )
                        .child(
                            div()
                                .truncate()
                                .child("Use Exclude Settings and Ignore Files"),
                        )
                        .on_click(cx.listener(|app, _, window, cx| {
                            app.command(&Cmd("search.toggleExcludes"), window, cx);
                        })),
                );
        }
        col()
            .key_context("SearchSidebar")
            .flex_1()
            .min_h_0()
            .child(controls)
            .child(
                div()
                    .mx(px(12.))
                    .my(px(6.))
                    .text_size(px(12.))
                    .line_clamp(4)
                    .text_color(rgb(colors.dim))
                    .child(info),
            )
            .child(
                uniform_list(
                    ("search-results", generation as usize),
                    count,
                    cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|ix| {
                                let hit = app.search.matches.get(ix)?;
                                let path = hit.path.clone();
                                let relative = app.workspace.project.relative(&path);
                                let start = hit.start;
                                let end = hit.end;
                                let code = snippet(hit, colors);
                                let mut head = row()
                                    .gap(px(4.))
                                    .child(app.file_icons.file(
                                        &path,
                                        document::language(&path),
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .truncate()
                                            .flex_1()
                                            .min_w_0()
                                            .child(relative.to_string_lossy().into_owned()),
                                    )
                                    .child(
                                        div().text_size(px(11.)).text_color(rgb(colors.dim)).child(
                                            format!("{}:{}", start.line + 1, start.character + 1),
                                        ),
                                    );
                                if hit.replacement.is_some() && !app.search.applying {
                                    if (ix == 0 || app.search.matches[ix - 1].path != path)
                                        && app
                                            .search
                                            .matches
                                            .get(ix + 1)
                                            .is_some_and(|next| next.path == path)
                                    {
                                        head = head.child(
                                            div()
                                                .id(("replace-file", ix))
                                                .text_size(px(11.))
                                                .text_color(rgb(colors.link))
                                                .hover(|s| s.underline())
                                                .child("File…")
                                                .tooltip(|w, cx| {
                                                    Tooltip::new("Review replacements in this file")
                                                        .build(w, cx)
                                                })
                                                .on_click(cx.listener(move |app, _, w, cx| {
                                                    cx.stop_propagation();
                                                    if app.search.generation == generation {
                                                        app.review_replacements(
                                                            replacement::Scope::File(ix),
                                                            w,
                                                            cx,
                                                        );
                                                    }
                                                })),
                                        );
                                    }
                                    head = head.child(
                                        div()
                                            .id(("replace-one", ix))
                                            .text_size(px(11.))
                                            .text_color(rgb(colors.link))
                                            .hover(|s| s.underline())
                                            .child("Replace…")
                                            .on_click(cx.listener(move |app, _, w, cx| {
                                                cx.stop_propagation();
                                                if app.search.generation == generation {
                                                    app.review_replacements(
                                                        replacement::Scope::One(ix),
                                                        w,
                                                        cx,
                                                    );
                                                }
                                            })),
                                    );
                                }
                                Some(
                                    col()
                                        .id(("search-hit", ix))
                                        .w_full()
                                        .h(px(if hit.replacement.is_some() { 68. } else { 48. }))
                                        .px(px(10.))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgb(colors.hover)))
                                        .child(head)
                                        .child(
                                            div()
                                                .ml(px(20.))
                                                .truncate()
                                                .text_size(px(12.))
                                                .child(code),
                                        )
                                        .when_some(hit.replacement.as_ref(), |s, text| {
                                            let preview = if text.is_empty() {
                                                "Delete match".into()
                                            } else {
                                                text.chars()
                                                    .take(128)
                                                    .collect::<String>()
                                                    .replace('\n', "↵")
                                            };
                                            s.child(
                                                div()
                                                    .ml(px(20.))
                                                    .text_color(rgb(colors.added))
                                                    .text_size(px(12.))
                                                    .truncate()
                                                    .child(format!("→ {preview}")),
                                            )
                                        })
                                        .on_click(cx.listener(
                                            move |app, event: &gpui::ClickEvent, w, cx| {
                                                if app.search.generation != generation {
                                                    return;
                                                }
                                                let opened = if event.click_count() == 1 {
                                                    app.preview_file(&path, Some(start), w, cx)
                                                } else {
                                                    app.open_file(&path, Some(start), w, cx)
                                                };
                                                if opened && app.active_path() == Some(&path) {
                                                    app.set_selection(app.active, start, end, cx);
                                                }
                                            },
                                        )),
                                )
                            })
                            .collect()
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
    }
}
