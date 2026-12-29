//! The view that peeks at other places, drawn over rows that the editor
//! leaves empty below a line.
use super::*;
use crate::workbench::list_commands::List;
use gpui::{
    AnyElement, AvailableSpace, HighlightStyle, PathBuilder, Pixels, StyledText, canvas, point,
    rgba, size,
};
use gpui_kit::component::input::{EditorMode, InputModeKind};
use peek::{Drag, Peek, Row};

const ROW: f32 = 23.;
/// The heights of the parts of a view, from the height of a line.
struct Heights {
    /// It points at the name above.
    arrow: f32,
    title: f32,
}

impl Heights {
    fn new(line: f32) -> Self {
        Self {
            arrow: (line / 3.).round(),
            title: (line * 1.2).ceil(),
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn peek_layer(
        &self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let peek = self.peek.as_ref()?;
        let (line, rows) = self.peek_rows(editor, cx)?;
        let at = self.peek_anchor(cx)?;
        let state = editor.read(cx);
        let mut above = self.rows_below(editor, line, cx);
        if EditorMode::has_inline_completion(state)
            && let Some(text) = self.inline.preview(editor.entity_id(), state.cursor())
            && Pos::at(state.text(), state.cursor()).line == line
        {
            above += text.matches('\n').count();
        }
        let height = f32::from(state.line_height()?);
        let heights = Heights::new(height);
        // There is no scroll bar in a cell.
        let bar = if peek.cell.is_some() { 0. } else { 12. };
        let width = f32::from(state.input_bounds().size.width) - bar;
        if width <= 0. {
            return None;
        }
        let widget = self.peek_widget(peek, &heights, width, rows, height, cx);
        let border = border(cx);
        let (reveal, area) = (peek.reveal.clone(), peek.area.clone());
        let editor = editor.clone();
        Some(
            canvas(
                move |_, w, cx| {
                    let state = editor.read(cx);
                    let bounds = state.input_bounds();
                    let h = state.line_height()?;
                    let offset = at.byte(state.text());
                    // The line itself can have left the screen.
                    let top = match state.row_bounds(line) {
                        Some(row) => row.bottom(),
                        None => {
                            let end = Pos {
                                line,
                                character: usize::MAX,
                            };
                            let row = scrolling::row(state, end.byte(state.text())) + 1;
                            bounds.top() + px(state.scroll_y_f64() as f32) + h * row as f32
                        }
                    };
                    let top = top + h * above as f32;
                    let caret = state.range_to_bounds(&(offset..offset));
                    let tip = caret.map(|caret| point(caret.left(), top));
                    if reveal.take() {
                        // The line above and one below stay visible too.
                        let hidden = top + h * (rows + 1) as f32 - bounds.bottom();
                        let room = top - h * (above + 1) as f32 - bounds.top();
                        let by = if room < px(0.) {
                            room
                        } else {
                            hidden.clamp(px(0.), room)
                        };
                        if by != px(0.) {
                            let (editor, to) =
                                (editor.clone(), state.scroll_y_f64() - f64::from(by));
                            w.defer(cx, move |_, cx| {
                                editor.update(cx, |state, cx| state.set_scroll_y_f64(to, cx));
                            });
                        }
                    }
                    let height = h * rows as f32;
                    if top + height <= bounds.top() || top >= bounds.bottom() {
                        area.take();
                        return None;
                    }
                    let mut layer = div()
                        .w(px(width))
                        .h(height)
                        .child(widget)
                        .into_any_element();
                    layer.prepaint_as_root(
                        point(bounds.left(), top),
                        size(px(width), height).map(AvailableSpace::Definite),
                        w,
                        cx,
                    );
                    Some((layer, tip, heights.arrow))
                },
                move |_, shown: Option<(AnyElement, Option<gpui::Point<Pixels>>, f32)>, w, cx| {
                    let Some((mut layer, tip, arrow)) = shown else {
                        return;
                    };
                    layer.paint(w, cx);
                    if let Some(tip) = tip {
                        let mut path = PathBuilder::fill();
                        path.move_to(tip);
                        path.line_to(tip + point(px(arrow), px(arrow)));
                        path.line_to(tip + point(px(-arrow), px(arrow)));
                        path.close();
                        if let Ok(path) = path.build() {
                            w.paint_path(path, rgb(border));
                        }
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }

    fn peek_widget(
        &self,
        peek: &Peek,
        heights: &Heights,
        width: f32,
        rows: usize,
        line: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let border = rgb(border(cx));
        let split = self.peek_layout.split(width);
        let body = if peek.places.list.is_empty() {
            row().size_full().justify_center().child(
                (row().id("peek-empty").named(Role::Group, "No results"))
                    .size_full()
                    .justify_center()
                    .track_focus(&peek.focus)
                    .bg(rgb(result_background(cx)))
                    .child(say("No results")),
            )
        } else {
            row()
                .size_full()
                .items_stretch()
                .child(
                    div()
                        .w(px(split))
                        .h_full()
                        .flex_shrink_0()
                        .child(self.peek_preview(peek, cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(self.peek_list(peek, cx)),
                )
        };
        let (area, measured) = (peek.area.clone(), peek.area.clone());
        div()
            .relative()
            .size_full()
            .pt(px(heights.arrow))
            .text_size(px(13.))
            .child(
                col()
                    .id("peek-view")
                    .occlude()
                    .size_full()
                    .overflow_hidden()
                    .border_t_1()
                    .border_b_1()
                    .border_color(border)
                    // The window does not see a mouse that is over the view.
                    .on_mouse_move(cx.listener(|app, event: &MouseMoveEvent, _, cx| {
                        if let Some(Resize::Peek(drag)) = app.resizing {
                            app.drag_peek(drag, event.position);
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|app, _, _, cx| {
                            if let Some(Resize::Peek(_)) = app.resizing {
                                app.resizing = None;
                                app.keep_peek_layout(cx);
                            }
                        }),
                    )
                    .child(
                        canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| ())
                            .absolute()
                            .size_full(),
                    )
                    .child(self.peek_title(peek, heights.title, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .border_t_1()
                            .border_color(border)
                            .child(body),
                    )
                    .when(!peek.places.list.is_empty(), |s| {
                        s.child(
                            self.sash("peek-split", true, cx)
                                .absolute()
                                .top(px(heights.title + 1.))
                                .bottom_0()
                                .left(px(split - self.sash_size() / 2.))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |app, _, _, cx| {
                                        app.resizing = Some(Resize::Peek(Drag::Middle {
                                            left: area.get().left().into(),
                                            width,
                                        }));
                                        cx.stop_propagation();
                                    }),
                                ),
                        )
                    })
                    .child(
                        self.sash("peek-edge", false, cx)
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .w_full()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |app, event: &gpui::MouseDownEvent, _, cx| {
                                    app.resizing = Some(Resize::Peek(Drag::Bottom {
                                        from: event.position.y.into(),
                                        lines: rows as f32,
                                        line,
                                    }));
                                    cx.stop_propagation();
                                }),
                            ),
                    ),
            )
    }

    fn peek_title(&self, peek: &Peek, height: f32, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let shown = peek.places.list.get(peek.shown);
        let file = shown
            .map(|place| self.text_name(&place.path))
            .unwrap_or_default();
        let folder = shown.and_then(|place| self.text_file(&place.path).parent());
        let folder = folder.map(workspace::full_label);
        let folder = folder.filter(|folder| !folder.is_empty());
        let count = peek.places.list.len();
        let info = theme::ink(
            cx,
            "peekViewTitleDescription.foreground",
            0xccccccb3,
            0x616161ff,
        );
        row()
            .flex_shrink_0()
            .h(px(height))
            .pl(px(20.))
            .pr(px(4.))
            .gap(px(8.))
            .bg(rgb(theme::tint(
                cx,
                "peekViewTitle.background",
                0x252526,
                0xf3f3f3,
            )))
            .child(
                row()
                    .id("peek-title")
                    .named(
                        Role::Button,
                        roles::words([
                            &*file,
                            folder.as_deref().unwrap_or_default(),
                            &*format!("{} ({count})", peek.title),
                        ]),
                    )
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(8.))
                    .cursor_pointer()
                    .on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                        let mods = event.modifiers();
                        app.open_shown_reference(mods.alt || mods.secondary(cx), w, cx);
                    }))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(rgb(theme::tint(
                                cx,
                                "peekViewTitleLabel.foreground",
                                0xffffff,
                                0x000000,
                            )))
                            .child(file),
                    )
                    .children(folder.map(|folder| {
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(rgba(info))
                            .child(folder)
                    }))
                    .when(count > 0, |s| {
                        s.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(12.))
                                .text_color(rgba(info))
                                .child(format!("– {} ({count})", peek.title)),
                        )
                    }),
            )
            .child({
                let close = tool_button("peek-close", "Close", cx)
                    .size(px(height.min(20.)))
                    .child(icon(icons::CLOSE, 14., colors.text))
                    .on_click(cx.listener(|app, _, w, cx| {
                        app.close_peek(w, cx);
                        app.focus_editor(w, cx);
                    }));
                self.in_header(close, cx)
            })
    }

    fn peek_preview(&self, peek: &Peek, cx: &mut Context<Self>) -> Div {
        let background = theme::tint(cx, "peekViewEditor.background", 0x001f33, 0xf2f8fc);
        let area = div().size_full().overflow_hidden().bg(rgb(background));
        let Some(preview) = &peek.preview else {
            return area.child(
                row()
                    .size_full()
                    .justify_center()
                    .child(say("no preview available")),
            );
        };
        let path = Some(preview.path.as_path());
        let language = preview.language.as_str();
        let tab_size = self.settings.tab_size(path, language).tab_size;
        let copying = self.clipboard(path, language, tab_size);
        area.child(
            clipboard::actions(
                div().size_full(),
                cx.weak_entity(),
                &preview.editor,
                &self.pointer,
                copying,
            )
            // The menu of the text around it would act on that text.
            .capture_any_mouse_down(|event, _, cx| {
                if event.button == MouseButton::Right {
                    cx.stop_propagation();
                }
            })
            .capture_any_mouse_up(cx.listener(|_, event: &gpui::MouseUpEvent, w, cx| {
                if event.button == MouseButton::Left && event.click_count == 2 {
                    let side = event.modifiers.alt || event.modifiers.secondary(cx);
                    cx.defer_here(w, move |app, w, cx| app.open_peek_preview(side, w, cx));
                }
            }))
            .child(self.source_editor_content(
                &preview.editor,
                path,
                language,
                None,
                true,
                cx,
            )),
        )
    }

    fn peek_list(&self, peek: &Peek, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = peek.rows().len();
        div()
            .id("peek-list")
            .rows("Places", count)
            .track_focus(&peek.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(result_background(cx)))
            .children(self.search_field(List::References, cx))
            .child(
                gpui::uniform_list(
                    "peek-rows",
                    count,
                    cx.processor(|app, range: std::ops::Range<usize>, w, cx| {
                        let Some(peek) = &app.peek else {
                            return vec![];
                        };
                        let rows = peek.rows();
                        let shown = rows.get(range).unwrap_or_default().to_vec();
                        shown
                            .into_iter()
                            .map(|row| app.peek_row(peek, row, w, cx))
                            .collect()
                    }),
                )
                .track_scroll(&peek.scroll)
                .with_decoration(self.bars(&peek.scroll))
                .w_full()
                .flex_1()
                .min_h_0(),
            )
    }

    fn peek_row(
        &self,
        peek: &Peek,
        item: Row,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let selected = peek.selected == item;
        let focused = peek.focus.is_focused(w);
        let (id, text) = match item {
            Row::File(ix) => (
                ("peek-file", ix),
                theme::tint(cx, "peekViewResult.fileForeground", 0xffffff, 0x1e1e1e),
            ),
            Row::Place(ix) => (
                ("peek-place", ix),
                theme::tint(cx, "peekViewResult.lineForeground", 0xbbbbbb, 0x646465),
            ),
        };
        let chosen = theme::ink(
            cx,
            "peekViewResult.selectionBackground",
            0x3399ff33,
            0x3399ff33,
        );
        let chosen_text = theme::tint(cx, "peekViewResult.selectionForeground", 0xffffff, 0x6c6c6c);
        let (spoken, depth, open) = match item {
            Row::File(ix) => {
                let file = &peek.places.files()[ix];
                let path = &peek.places.list[file.start].path;
                let count = roles::counted(file.len(), "place");
                (
                    roles::words([&name(path), &count]),
                    0,
                    Some(peek.is_open(ix)),
                )
            }
            Row::Place(ix) => {
                let place = &peek.places.list[ix];
                let at = format!("{}, line {}", name(&place.path), place.start.line + 1);
                let text = peek.line(ix).map(|(text, _)| text.to_string());
                (roles::words([&*text.unwrap_or_default(), &at]), 1, None)
            }
        };
        let line = row()
            .id(id)
            .role(Role::TreeItem)
            .says(spoken)
            .branch(depth, open)
            .aria_selected(selected)
            .follows(selected, self)
            .w_full()
            .h(px(ROW))
            .pr(px(list_bars::ROOM))
            .gap(px(6.))
            .overflow_hidden()
            .cursor_pointer()
            .border_1()
            .border_color(gpui::transparent_black())
            .text_color(rgb(if selected { chosen_text } else { text }))
            .when(selected, |s| s.bg(rgba(chosen)).outlined(colors))
            .when(selected && focused, |s| s.border_color(rgb(colors.accent)))
            .when(!selected, |s| s.hover(|s| s.hovered(colors)))
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                let mods = event.modifiers();
                let side = mods.alt || mods.secondary(cx);
                app.peek_row_clicked(item, event.click_count(), side, w, cx);
            }));
        match item {
            Row::File(ix) => {
                let file = peek.places.files()[ix].clone();
                let path = &peek.places.list[file.start].path;
                let glyph = if peek.is_open(ix) {
                    icons::CHEVRON_DOWN
                } else {
                    icons::CHEVRON_RIGHT
                };
                let tip = workspace::full_label(path);
                line.pl(px(4.))
                    .child(icon(glyph, 16., colors.text))
                    .child(self.file_icons.file(path, self.key_language(path), cx))
                    .child((div().min_w_0().truncate()).child(self.found_text(
                        List::References,
                        &self.text_name(path),
                        cx,
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(rgb(colors.dim))
                            .children(self.folder_label(self.text_file(path))),
                    )
                    .child(count_badge(file.len() as u64, colors))
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
            }
            Row::Place(ix) => {
                let indent = if peek.places.files().len() > 1 {
                    30.
                } else {
                    12.
                };
                let found = theme::mark(cx, "peekViewResult.matchHighlightBackground", 0x55);
                let place = &peek.places.list[ix];
                let label = match peek.line(ix) {
                    Some((text, marked)) => {
                        let style = HighlightStyle {
                            background_color: Some(rgba(found).into()),
                            ..Default::default()
                        };
                        let marked = (!marked.is_empty()).then_some((marked, style));
                        let found = self.found_runs(List::References, &text, cx);
                        let runs = gpui::combine_highlights(marked, found).collect::<Vec<_>>();
                        StyledText::new(text).with_highlights(runs)
                    }
                    None => StyledText::new(self.spot_name(&place.path, place.start)),
                };
                line.pl(px(indent))
                    .child(div().min_w_0().truncate().child(label))
            }
        }
    }
}

fn border(cx: &gpui::App) -> u32 {
    let (dark, light) = (0x59a4f9, 0x0063d3);
    let info = theme::tint(cx, "editorInfo.foreground", dark, light);
    theme::tint(cx, "peekView.border", info, info)
}

fn result_background(cx: &gpui::App) -> u32 {
    theme::tint(cx, "peekViewResult.background", 0x252526, 0xf3f3f3)
}
