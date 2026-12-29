use super::*;
use crate::workbench::search_editor as editor;
use gpui::{MouseButton, MouseUpEvent};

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
        let asked = !state.query.read(cx).value().is_empty();
        let status = if state.searching {
            say("Searching…")
        } else if page.cancelled {
            "Search cancelled"
        } else if let Some(error) = &state.error {
            error
        } else if !asked && page.doc.text.is_empty() {
            "Type a query to search the workspace"
        } else {
            ""
        };
        let run = asked && page.doc.text.is_empty() && !state.searching;
        controls = controls.child(
            row()
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
                .gap(px(3.))
                .child(div().min_w_0().line_clamp(3).child(status.to_owned()))
                .children(run.then(|| {
                    div()
                        .id(("run-search", id))
                        .named(Role::Link, "Run Search")
                        .cursor_pointer()
                        .text_color(rgb(colors.link))
                        .hover(|s| s.underline())
                        .child(say("Run Search"))
                        .on_click(cx.listener(move |app, _, w, cx| app.search_and_go(id, w, cx)))
                }))
                .child(div().flex_1())
                .child(
                    tool_button(editor::CONTEXT, "Toggle Context Lines", cx)
                        .w_auto()
                        .px(px(5.))
                        .when(context > 0, |s| s.chosen(colors))
                        .child(if context == 0 {
                            say("Context").to_owned()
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
                        .child(say("Save"))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            if matches!(app.tabs.get(app.active),Some(Tab::Search(page)) if page.id()==id)
                            {
                                app.save_active(false, w, cx);
                            }
                        })),
                ),
        );
        col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(controls)
            .children(self.result_text(page, width, cx))
            .id(("search-editor", id))
            .named(Role::Group, "Search Editor")
            .key_context("SearchEditor")
    }

    fn result_text(
        &self,
        page: &editor::Editor,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let ix = self.text_editor_index(&page.doc.editor)?;
        let (path, doc) = (page.path(), &page.doc);
        let (editor, language) = (&doc.editor, doc.language());
        let text = self
            .source_editor(editor, path, language, Some(doc), false, cx)
            .into_any_element();
        let aside = self.minimap_room(path, language, Some(doc), width);
        let text = self
            .text_area(editor, doc, false, text, cx)
            .pl(px(10.))
            .capture_any_mouse_up(cx.listener(move |_, event: &MouseUpEvent, w, cx| {
                if event.button != MouseButton::Left || event.modifiers != Default::default() {
                    return;
                }
                let (at, count) = (event.position, event.click_count);
                // The editor selects the word first.
                cx.defer_here(w, move |app, w, cx| match count {
                    1 => app.results_clicked(at, w, cx),
                    2 => app.results_double_clicked(at, w, cx),
                    _ => {}
                });
            }))
            .children(self.floating_tools(ix, aside, cx));
        Some(self.with_finder(editor, (width, aside), text, cx))
    }
}
