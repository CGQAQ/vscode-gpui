use super::*;
use crate::workbench::search_editor::{self as editor, LINE as LINE_HEIGHT, Row};
use gpui_kit::component::ActiveTheme;

impl Workbench {
    pub(super) fn search_editor_view(
        &self,
        page: &editor::Editor,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let state = &page.search;
        let id = page.id();
        let generation = state.generation;
        let count = state.matches.len();
        let options = page.options();
        let context = options.context;
        let mut tools = row().flex_shrink_0().gap(px(2.)).text_size(px(12.));
        for (command, hint, text, active) in [
            (editor::CASE, "Match Case", "Aa", state.case),
            (editor::WORD, "Match Whole Word", "ab", state.word),
            (editor::REGEX, "Use Regular Expression", ".*", state.regex),
        ] {
            tools = tools.child(
                option_button(command, hint, active, cx)
                    .child(
                        div()
                            .when(command == editor::WORD, |s| s.underline())
                            .child(text),
                    )
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.search_editor_command(command, w, cx)),
                    ),
            );
        }
        let filtered = state.only_open
            || state.ignore_excludes
            || !state.include.read(cx).value().is_empty()
            || !state.exclude.read(cx).value().is_empty();
        tools = tools
            .child(
                tool(
                    editor::FILTERS,
                    icons::ELLIPSIS,
                    "Toggle Search Details",
                    cx,
                )
                .when(filtered || state.filters, |s| s.chosen(colors)),
            )
            .child(if state.searching {
                tool(editor::CANCEL, icons::CLOSE, "Cancel Search (Esc)", cx)
            } else {
                tool(editor::RERUN, icons::REFRESH, "Search Again", cx)
            });
        let query = div()
            .min_w_0()
            .flex_1()
            .child(Input::new(&state.query).field(colors).cleanable(true));
        let mut controls = col()
            .flex_shrink_0()
            .gap(px(5.))
            .px(px(14.))
            .pt(px(10.))
            .pb(px(7.))
            .border_b_1()
            .border_color(rgb(colors.border));
        if width < 400. {
            controls = controls.child(row().child(query)).child(tools);
        } else {
            controls = controls.child(row().gap(px(5.)).child(query).child(tools));
        }
        if state.escaped {
            controls = controls.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .child(r"Use \n for a line break, \t for a tab and \\ for a backslash."),
            );
        }
        if state.filters {
            let include = div()
                .min_w_0()
                .flex_1()
                .child(Input::new(&state.include).field(colors).cleanable(true));
            let exclude = div()
                .min_w_0()
                .flex_1()
                .child(Input::new(&state.exclude).field(colors).cleanable(true));
            controls = if width < 460. {
                controls
                    .child(row().child(include))
                    .child(row().child(exclude))
            } else {
                controls.child(row().gap(px(6.)).child(include).child(exclude))
            };
            let mut flags = row().gap(px(5.)).text_size(px(12.));
            for (id, label, on) in [
                (editor::ONLY_OPEN, "Open Editors Only", state.only_open),
                (
                    editor::IGNORE,
                    "Include Excluded Files",
                    state.ignore_excludes,
                ),
            ] {
                flags = flags.child(
                    option_button(id, label, on, cx)
                        .w_auto()
                        .px(px(5.))
                        .child(label)
                        .on_click(
                            cx.listener(move |app, _, w, cx| app.search_editor_command(id, w, cx)),
                        ),
                );
            }
            controls = controls.child(flags);
        }
        let status = if page.snapshot {
            "Saved results · Search Again to navigate current matches".to_owned()
        } else if page.overflow {
            format!("{count} results · Narrow the search to save or show context")
        } else if state.searching {
            "Searching…".to_owned()
        } else if page.waiting && !state.query.read(cx).value().is_empty() {
            "Press Enter to search".to_owned()
        } else if page.cancelled {
            "Search cancelled".to_owned()
        } else if let Some(error) = &state.error {
            error.clone()
        } else if state.query.read(cx).value().is_empty() {
            "Type a query to search the workspace".to_owned()
        } else if state.truncated {
            format!("Showing the first {count} results")
        } else {
            state.result_summary()
        };
        controls = controls.child(
            row()
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
                .child(div().min_w_0().flex_1().line_clamp(3).child(status))
                .gap(px(3.))
                .when(count != 0 && width >= 690., |s| {
                    s.child(match self.double_click() {
                        editor::Select::Highlight => "Press Enter to open",
                        _ => "Double-click or press Enter to open",
                    })
                })
                .child(
                    tool_button(editor::CONTEXT, "Toggle Context Lines", cx)
                        .w_auto()
                        .px(px(5.))
                        .when(context > 0, |s| s.chosen(colors))
                        .child(if context == 0 {
                            "Context".to_owned()
                        } else {
                            format!("Context {context}")
                        })
                        .on_click(cx.listener(|app, _, w, cx| {
                            app.search_editor_command(editor::CONTEXT, w, cx)
                        })),
                )
                .child(
                    tool_button(
                        editor::LESS,
                        with_keys(
                            "Decrease Context Lines (⌥-)",
                            "Decrease Context Lines (Alt+-)",
                        ),
                        cx,
                    )
                    .child("−")
                    .on_click(
                        cx.listener(|app, _, w, cx| app.search_editor_command(editor::LESS, w, cx)),
                    ),
                )
                .child(
                    tool_button(
                        editor::MORE,
                        with_keys(
                            "Increase Context Lines (⌥=)",
                            "Increase Context Lines (Alt+=)",
                        ),
                        cx,
                    )
                    .child("+")
                    .on_click(
                        cx.listener(|app, _, w, cx| app.search_editor_command(editor::MORE, w, cx)),
                    ),
                )
                .child(
                    tool_button("save-search", "Save Search", cx)
                        .w_auto()
                        .px(px(5.))
                        .child("Save")
                        .on_click(cx.listener(move |app, _, w, cx| {
                            if matches!(app.tabs.get(app.active),Some(Tab::Search(page))
                                if page.id()==id && page.search.generation==generation)
                            {
                                app.save_active(false, w, cx);
                            }
                        })),
                ),
        );
        let list = div().relative().flex().flex_col().flex_1().min_h_0();
        let list = list.children(self.listen_found(id, cx));
        let list = list.child(
            uniform_list(
                ("search-editor-results", generation),
                page.rows.len(),
                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                    let Some(Tab::Search(page)) = app
                        .tabs
                        .iter()
                        .find(|tab| matches!(tab, Tab::Search(page) if page.id() == id))
                    else {
                        return Vec::new();
                    };
                    if page.search.generation != generation {
                        return Vec::new();
                    }
                    app.forget_rows(id);
                    range
                        .filter_map(|i| app.search_editor_row(page, i, cx))
                        .collect()
                }),
            )
            .track_scroll(&page.scroll)
            .flex_1()
            .min_h_0(),
        );
        let section = col().flex_1().min_h_0().min_w_0();
        let section = section.child(controls).child(list);
        #[cfg(feature = "smoke")]
        let section = section.on_children_prepainted(cx.processor(move |app, bounds, _, _| {
            if let Some(page) = app.search_editor_mut(id) {
                page.bounds = bounds;
            }
        }));
        section
            .id(("search-editor", id))
            .named(Role::Group, "Search Results")
            .key_context("SearchEditor")
            .track_focus(&page.focus)
    }

    fn search_editor_row(
        &self,
        page: &editor::Editor,
        i: usize,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let colors = theme::palette(cx);
        let id = page.id();
        let generation = page.search.generation;
        let line = row()
            .w_full()
            .h(px(LINE_HEIGHT))
            .px(px(14.))
            .gap(px(7.))
            .overflow_hidden();
        let marks = self.row_marks(page, i, cx);
        let speaks = marks.as_ref().is_some_and(|marks| marks.speaks);
        // What an extension draws there, or the usual text without it.
        let show = |text: &str, found: Option<_>| Some(marks?.show(text.to_owned(), found, cx));
        let behind = |line: Div, colors: Vec<gpui::Hsla>| {
            let bands = colors.into_iter();
            let bands = bands.map(|color| div().absolute().inset_0().bg(color));
            line.relative().children(bands)
        };
        let element = match *page.rows.get(i)? {
            Row::File { first, count } => {
                let path = &page.search.matches[first].path;
                let display = self.workspace.project.label(path);
                let (bands, name) = match show(&display, None) {
                    Some((bands, code)) => (bands, code),
                    None => (vec![], div().min_w_0().truncate().child(display)),
                };
                behind(line.bg(rgb(colors.line)), bands)
                    .child(self.file_icons.file(path, document::language(path), cx))
                    .child(name.font_weight(FontWeight::SEMIBOLD))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .child(count.to_string()),
                    )
            }
            Row::Snapshot { start, end } => {
                let text = page.snapshot_line(start, end)?;
                let header = !text.starts_with(' ') && text.ends_with(':');
                let text = text.chars().take(1024).collect::<String>();
                let (bands, code) = match show(&text, None) {
                    Some(shown) => shown,
                    None => (vec![], div().min_w_0().truncate().child(text.clone())),
                };
                behind(line, bands)
                    .font_family(cx.theme().mono_font_family.clone())
                    .when(header, |s| {
                        s.bg(rgb(colors.line)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(
                        !header
                            && text.starts_with(' ')
                            && !text
                                .trim_start()
                                .split_once(": ")
                                .is_some_and(|(n, _)| n.parse::<usize>().is_ok()),
                        |s| s.text_color(rgb(colors.dim)),
                    )
                    .child(code)
            }
            Row::Context(index) => {
                let source = page.lines.get(index)?;
                let text = source.text.chars().take(1024).collect::<String>();
                let (bands, code) = match show(&text, None) {
                    Some(shown) => shown,
                    None => (vec![], div().min_w_0().truncate().child(text)),
                };
                behind(line, bands)
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(rgb(if source.matched {
                        colors.editor_text
                    } else {
                        colors.dim
                    }))
                    .child(
                        div()
                            .min_w(px(64.))
                            .text_right()
                            .text_size(px(12.))
                            .text_color(rgb(colors.line_number))
                            .child((source.number + 1).to_string()),
                    )
                    .child(code)
            }
            Row::Hit(index) => {
                let hit = &page.search.matches[index];
                let location = format!("{}:{}", hit.start.line + 1, hit.start.character + 1);
                let tooltip = format!("{}:{location}", hit.path.display());
                let found = (hit.highlight.clone(), search::found(cx));
                let (bands, code) = match show(&hit.text, Some(found)) {
                    Some((bands, code)) => (bands, code.flex_1()),
                    None => {
                        let code = div().min_w_0().flex_1().truncate();
                        (vec![], code.child(search::snippet(hit, cx)))
                    }
                };
                behind(line, bands).child(
                    row()
                        .id(("search-editor-hit", i))
                        .named(
                            Role::ListItem,
                            roles::words([&*hit.text, &format!("line {}", hit.start.line + 1)]),
                        )
                        .aria_position_in_set(i)
                        .aria_selected(page.selected == Some(i))
                        .follows(page.selected == Some(i), self)
                        .size_full()
                        .gap(px(10.))
                        .cursor_pointer()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_color(rgb(colors.editor_text))
                        .when(page.selected == Some(i), |s| s.bg(rgb(colors.selection)))
                        .when(page.selected != Some(i), |s| s.hover(|s| s.hovered(colors)))
                        .child(
                            div()
                                .min_w(px(64.))
                                .text_right()
                                .text_size(px(12.))
                                .text_color(rgb(colors.line_number))
                                .child(location),
                        )
                        .child(code)
                        // It would cover what an extension says there.
                        .when(!speaks, |s| {
                            s.tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
                                .tooltip_show_delay(tip_delay::delay())
                        })
                        .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                            let action = if event.modifiers().secondary(cx) {
                                editor::Select::Beside
                            } else if event.click_count() > 1 {
                                app.double_click()
                            } else {
                                editor::Select::Highlight
                            };
                            app.select_search_result(id, generation, i, action, w, cx);
                        })),
                )
            }
        };
        Some(element)
    }
}
