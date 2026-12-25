mod line;
use super::*;
use crate::workbench::{
    locale::Textarea,
    repl::{self, Key, Line, Look, Tone},
};
use gpui::{HighlightStyle, MouseMoveEvent, StyledText};
use gpui_kit::component::Sizable;

fn symbol(kind: &str) -> char {
    match kind {
        "function" | "method" | "constructor" => '\u{ea8c}',
        "variable" => '\u{ea88}',
        "field" => '\u{eb5f}',
        "class" | "interface" => '\u{eb5b}',
        "module" => '\u{eb61}',
        "property" => '\u{ea8b}',
        "keyword" => '\u{eb62}',
        "history" => '\u{ea82}',
        _ => '\u{ea93}',
    }
}

/// The room left of the text, and what the arrow of a group takes from it.
const EDGE: f32 = 18.;
const ARROW: f32 = 14.;

fn line_menu(can_paste: bool) -> NativeMenu {
    let copy = NativeMenu::new()
        .menu("Copy", Box::new(Cmd("debug.replCopy")))
        .menu("Copy All", Box::new(Cmd("debug.copyConsole")));
    let copy = if can_paste {
        copy.menu("Paste", Box::new(Cmd("debug.replPaste")))
    } else {
        copy
    };
    copy.separator()
        .menu("Collapse All", Box::new(Cmd("debug.collapseRepl")))
        .menu("Clear Console", Box::new(Cmd("debug.clearConsole")))
        .menu("Focus Find", Box::new(Cmd(repl::FIND)))
}

impl Workbench {
    fn console_row(
        &self,
        (key, line, is_chosen): (Key, &Line, bool),
        wraps: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let (id, inside) = key;
        let value = line.inside(inside);
        let depth = line.depth + value.as_ref().map_or(0, |value| value.depth());
        let open = match &value {
            Some(value) => value.item.expands().then_some(value.is_open),
            None => line.is_open(),
        };
        let first = inside == 0;
        let typed = line.tone == Tone::Typed;
        let said = match &value {
            Some(value) => value.item.said(),
            None => line.said().into_owned(),
        };
        let words = match &value {
            None => self.console_text(id, line, cx),
            Some(value) => {
                let [name, kind, text] = self.value_text(value.item, None, colors.panel, cx);
                let shows_kind = value.item.kind.is_some() && self.shows_types();
                let parts = row().gap(px(4.)).child(name);
                let parts = parts.when(shows_kind, |s| s.child(kind)).child(text);
                parts.into_any_element()
            }
        };
        let content = row()
            .id(gpui::ElementId::NamedInteger(
                "console-line".into(),
                id << 16 | inside as u64,
            ))
            .role(Role::ListItem)
            .when(self.reading.asked(), |s| s.says(said))
            .when_some(open, |s, open| s.aria_expanded(open))
            .relative()
            .w_full()
            .items_start()
            .gap(px(5.))
            .pl(px(
                EDGE + self.indent_of(depth) - f32::from(open.is_some() || typed) * ARROW
            ))
            .pr(px(EDGE))
            .when(is_chosen, |s| s.chosen(colors))
            .when(typed, |s| s.child(self.typed_icon(cx).ml(px(-5.))))
            .when_some(open, |s, open| {
                let glyph = if open {
                    icons::CHEVRON_DOWN
                } else {
                    icons::CHEVRON_RIGHT
                };
                s.child(div().flex_shrink_0().ml(px(-5.)).pt(px(1.)).child(icon(
                    glyph,
                    14.,
                    colors.text,
                )))
                .cursor_pointer()
                .on_click(cx.listener(
                    move |app, event: &gpui::ClickEvent, _, cx| {
                        let keys = event.modifiers();
                        if event.click_count() == 1 && !keys.shift && !keys.secondary(cx) {
                            app.toggle_console_row(key, cx);
                        }
                    },
                ))
            })
            .when(first && line.count > 1, |s| {
                s.child(count_badge(line.count as u64, colors).mt(px(1.)))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!wraps, |s| s.whitespace_nowrap())
                    .child(words),
            )
            .children(
                (line.place.as_ref().filter(|_| first)).map(|place| self.line_place(place, cx)),
            )
            .children(self.row_guides(EDGE - ARROW - 7., depth, cx));
        content
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    app.choose_console_line(key, event.modifiers.shift, w, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |app, event: &MouseMoveEvent, w, cx| {
                // A divider that is dragged can pass over the lines too.
                if event.dragging() && !cx.has_active_drag() && app.repl.lines_focus.is_focused(w) {
                    app.choose_console_line(key, true, w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    if !app.repl.rows().is_some_and(|rows| rows.is_chosen(key)) {
                        app.choose_console_line(key, false, w, cx);
                    }
                    let menu = line_menu(app.repl.enabled());
                    menu_key::show("console", menu, event.position, w, cx);
                }),
            )
    }

    fn console_lines(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let text = self.settings.debug_font(cx);
        let wraps = self.settings.get("debug.console.wordWrap", "") != false;
        let mut rows = self.repl.rows()?;
        // Without wrapping, the lines are as wide as the longest one.
        let width = (!wraps).then(|| {
            let fonts = cx.text_system();
            let letter = fonts.ch_advance(fonts.resolve_font(&text.font), px(text.size));
            let letter = letter.unwrap_or(px(text.size));
            let lines = rows.keys().filter(|(_, inside)| *inside == 0);
            let lines = lines.filter_map(|(id, _)| self.repl.line(id));
            let widths = lines.map(|l| {
                let place = l.place.as_ref().map_or(0, |_| 24);
                letter * (l.columns + place) as f32 + px(self.indent_of(l.depth))
            });
            // The rest is for the edges and the number of a line that repeats.
            widths.fold(px(0.), gpui::Pixels::max) + px(2. * EDGE + 48.)
        });
        rows.set_look(Look { text, wraps });
        let list = gpui::list(
            rows.list.clone(),
            cx.processor(move |app, index: usize, _, cx| {
                app.repl.row(index).map_or_else(
                    || div().into_any_element(),
                    |row| app.console_row(row, wraps, cx).into_any_element(),
                )
            }),
        )
        .size_full();
        let frame = div()
            .id("debug-console")
            .group(tree_lines::GROUP)
            .named(Role::Group, "Debug Console")
            .track_focus(&self.repl.lines_focus)
            .flex_1()
            .min_h_0()
            .restrict_scroll_to_axis();
        Some(match width {
            Some(width) => frame
                .overflow_x_scroll()
                .child(div().h_full().min_w_full().w(width).child(list)),
            None => frame.child(list),
        })
    }

    /// The field that looks for text in the lines.
    fn console_find(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let found = self.repl.found();
        let note = found.map(|found| match found {
            (_, 0) => "No results".to_owned(),
            (Some(at), count) => format!("{} of {count}", at + 1),
            (None, count) => format!("? of {count}"),
        });
        let button = |id, glyph: char, tip, cx: &mut Context<Self>| {
            tool_button(id, tip, cx)
                .children(icons::codicon(glyph).map(|svg| icon(&svg, 16., colors.text)))
        };
        row()
            .flex_shrink_0()
            .gap(px(3.))
            .px(px(12.))
            .pb(px(4.))
            .text_size(px(12.))
            .child(
                div()
                    .w(px(220.))
                    .min_w(px(60.))
                    .child(Input::new(&self.repl.find_field).field(colors).xsmall()),
            )
            .child(
                div()
                    .min_w(px(66.))
                    .text_color(rgb(colors.dim))
                    .children(note),
            )
            .child(self.tool_row("console-find", "Find", cx, |cx| {
                let previous = button(
                    "console-find-previous",
                    '\u{eaa1}',
                    "Previous Match (Shift+Enter)",
                    cx,
                )
                .on_click(cx.listener(|app, _, _, cx| app.step_console_find(true, cx)));
                let next = button("console-find-next", '\u{ea9a}', "Next Match (Enter)", cx)
                    .on_click(cx.listener(|app, _, _, cx| app.step_console_find(false, cx)));
                let close = button("console-find-close", '\u{ea76}', "Close (Escape)", cx)
                    .on_click(cx.listener(|app, _, w, cx| app.close_console_find(w, cx)));
                let buttons = [previous, next, close];
                (row().gap(px(3.))).children(buttons.map(|button| self.in_header(button, cx)))
            }))
    }

    /// The filter in the header of the panel, and how much it lets through.
    pub(super) fn console_filter(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.repl.rows()?;
        let colors = theme::palette(cx);
        let counts = self.repl.filter_counts();
        Some(
            row()
                .min_w_0()
                .gap(px(6.))
                .children(counts.map(|(shown, all)| {
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child(format!("Showing {shown} of {all}"))
                }))
                .child(
                    div().w(px(240.)).min_w(px(60.)).child(
                        Input::new(&self.repl.filter_field)
                            .field(colors)
                            .cleanable(true)
                            .xsmall(),
                    ),
                ),
        )
    }

    pub(super) fn debug_console(&self, height: f32, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let mut panel = col()
            .size_full()
            .when(self.repl.is_finding, |s| s.child(self.console_find(cx)))
            .child(self.console_lines(cx).map_or_else(
                || div().flex_1().into_any_element(),
                IntoElement::into_any_element,
            ));
        panel = self.settings.debug_font(cx).style(panel);
        if !self.repl.enabled() {
            return panel;
        }
        if let Some(menu) = self.repl.menu.as_ref().filter(|m| !m.items.is_empty()) {
            let id = menu.id;
            let popup = div()
                .id("console-completions")
                .occlude()
                .overflow_y_scroll()
                .track_scroll(&menu.scroll)
                .ml(px(30.))
                .mr(px(12.))
                .max_w(px(430.))
                .max_h(px((height - 70.).clamp(24., 150.)))
                .border_1()
                .border_color(rgb(colors.input_border))
                .rounded(px(4.))
                .bg(rgb(colors.picker))
                .text_color(rgb(colors.text))
                .shadow_lg()
                .children(menu.items.iter().enumerate().map(|(ix, item)| {
                    let selected = ix == menu.selected;
                    row()
                        .id(("console-item", ix))
                        .role(Role::ListBoxOption)
                        .says(roles::words([&item.label, &item.detail]))
                        .aria_selected(selected)
                        .w_full()
                        .h(px(23.))
                        .px(px(6.))
                        .gap(px(6.))
                        .cursor_pointer()
                        .when(selected, |s| {
                            s.bg(rgb(colors.active))
                                .outlined(colors)
                                .text_color(rgb(colors.active_text))
                        })
                        .when(!selected, |s| s.hover(|s| s.hovered(colors)))
                        .when_some(icons::codicon(symbol(&item.kind)), |s, svg| {
                            s.child(icon(
                                &svg,
                                15.,
                                if selected {
                                    colors.active_text
                                } else {
                                    colors.link
                                },
                            ))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(item.label.clone()),
                        )
                        .child(
                            div()
                                .max_w(relative(0.6))
                                .truncate()
                                .text_color(rgb(if selected {
                                    colors.active_text
                                } else {
                                    colors.dim
                                }))
                                .child(item.detail.clone()),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |app, _, w, cx| {
                                w.prevent_default();
                                cx.stop_propagation();
                                app.choose_console_item(id, ix, w, cx);
                            }),
                        )
                }));
            panel = panel.child(popup);
        }
        panel.child(
            row()
                .flex_shrink_0()
                .gap(px(6.))
                .px(px(12.))
                .py(px(3.))
                .border_t_1()
                .border_color(rgb(colors.border))
                .child(icon(icons::CHEVRON_RIGHT, 14., colors.link))
                .child(
                    div().flex_1().min_w_0().child(
                        Textarea::new(&self.repl.input)
                            .appearance(false)
                            .bordered(false),
                    ),
                ),
        )
    }
}
