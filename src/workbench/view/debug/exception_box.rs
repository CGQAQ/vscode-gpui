//! Draws the box for an exception over rows that the editor leaves empty
//! below its line.
use super::*;
use crate::workbench::debug::exception_box::{CONTEXT, ExceptionBox};
use gpui::{
    AnyElement, AvailableSpace, ContentMask, HighlightStyle, InteractiveText, PathBuilder,
    StyledText, UnderlineStyle, point, rgba, size,
};
use gpui_kit::component::input::RopeExt as _;

static COPY: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ebcc}').unwrap());

/// It points at the line above.
fn arrow(line: f32) -> f32 {
    (line / 3.).round()
}

impl Workbench {
    /// An editor with the box between its lines. Escape closes the box from
    /// the text around it too.
    pub(in crate::workbench) fn with_exception(
        &self,
        editor: &Entity<EditorState>,
        content: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        match self.exception_layer(editor, cx) {
            Some(layer) => div()
                .relative()
                .size_full()
                .key_context(CONTEXT)
                .child(content)
                .child(layer),
            None => content,
        }
    }

    fn exception_layer(
        &self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = self.exception_in(editor)?;
        let (line, rows) = self.exception_rows(editor)?;
        let is_active = self.tabs.get(self.active).and_then(Tab::source_editor) == Some(editor);
        let state = editor.read(cx);
        let below = [self.quick_diff_rows(editor), self.peek_rows(editor, cx)];
        let below = below.into_iter().flatten().filter(|(at, _)| *at == line);
        let above = self.rows_below(editor, line, cx) + below.map(|(_, rows)| rows).sum::<usize>();
        let height = f32::from(state.line_height()?);
        let width = f32::from(state.input_bounds().size.width);
        if width <= 0. {
            return None;
        }
        let arrow = arrow(height);
        let border = theme::ink(cx, "debugExceptionWidget.border", 0xa31515ff, 0xa31515ff);
        let content = self.exception_view(shown, height, border, cx);
        let (reveal, areas, known) = (shown.reveal.clone(), shown.areas(), shown.rows.clone());
        let (takes_focus, focus) = (shown.takes_focus.clone(), shown.focus.clone());
        let owner = cx.weak_entity();
        let in_cell = self.cell_behind(editor.entity_id()).is_some();
        let editor = editor.clone();
        let layer = canvas(
            move |_, w, cx| {
                let id = editor.entity_id();
                let state = editor.read(cx);
                let bounds = state.input_bounds();
                let h = state.line_height()?;
                let top = match state.row_bounds(line) {
                    Some(row) => row.bottom(),
                    // The line itself can have left the screen.
                    None => {
                        let text = state.text();
                        let line = line.min(text.lines_len().saturating_sub(1));
                        let end = Pos {
                            line,
                            character: usize::MAX,
                        };
                        let row = scrolling::row(state, end.byte(text)) + 1;
                        bounds.top() + px(state.scroll_y_f64() as f32) + h * row as f32
                    }
                };
                let top = top + h * above as f32;
                let left = state.text_origin_offset().unwrap_or_default();
                let tip = point(bounds.left() + left + px(arrow), top);
                let scroll = state.scroll_y_f64();
                let mut layer = div()
                    .w(px(width))
                    .pt(px(arrow))
                    .child(content)
                    .into_any_element();
                let space = size(
                    AvailableSpace::Definite(px(width)),
                    AvailableSpace::MinContent,
                );
                let wanted = layer.layout_as_root(space, w, cx).height;
                let needed = ((wanted / h).ceil() as usize).max(1);
                if known.borrow_mut().insert(id, needed) != Some(needed) || needed != rows {
                    // The lines below make room before it is drawn.
                    let owner = owner.clone();
                    w.defer(cx, move |_, cx| {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    });
                    return None;
                }
                let height = h * rows as f32;
                let reveals = is_active && reveal.take();
                if reveals && in_cell {
                    let (owner, editor) = (owner.clone(), editor.clone());
                    w.defer(cx, move |_, cx| {
                        let _ = owner.update(cx, |app, cx| {
                            app.show_below_line(&editor, line, above + rows + 1, cx);
                        });
                    });
                } else if reveals {
                    // The line above and one below stay visible too.
                    let hidden = top + height + h - bounds.bottom();
                    let room = top - h * (above + 1) as f32 - bounds.top();
                    let by = match room < px(0.) {
                        true => room,
                        false => hidden.clamp(px(0.), room),
                    };
                    if by != px(0.) {
                        let editor = editor.clone();
                        w.defer(cx, move |_, cx| {
                            editor.update(cx, |state, cx| {
                                state.set_scroll_y_f64(scroll - f64::from(by), cx);
                            });
                        });
                    }
                }
                if is_active && takes_focus.take() && editor.focus_handle(cx).is_focused(w) {
                    let focus = focus.clone();
                    w.defer(cx, move |w, cx| w.focus(&focus, cx));
                }
                if top + height <= bounds.top() || top >= bounds.bottom() {
                    areas.borrow_mut().remove(&id);
                    return None;
                }
                let origin = point(bounds.left(), top);
                let area = gpui::Bounds::new(origin, size(px(width), wanted));
                areas.borrow_mut().insert(id, area.intersect(&bounds));
                layer.prepaint_at(origin, w, cx);
                Some((layer, tip, bounds))
            },
            move |_, shown, w, cx| {
                let Some((mut layer, tip, bounds)) = shown else {
                    return;
                };
                w.with_content_mask(Some(ContentMask { bounds }), |w| {
                    layer.paint(w, cx);
                    let mut path = PathBuilder::fill();
                    path.move_to(tip);
                    path.line_to(tip + point(px(arrow), px(arrow)));
                    path.line_to(tip + point(px(-arrow), px(arrow)));
                    path.close();
                    if let Ok(path) = path.build() {
                        w.paint_path(path, rgba(border));
                    }
                });
            },
        );
        let layer = layer.absolute().top_0().left_0().size_full();
        Some(layer.into_any_element())
    }

    fn exception_view(
        &self,
        shown: &ExceptionBox,
        height: f32,
        border: u32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let back = theme::ink(
            cx,
            "debugExceptionWidget.background",
            0x420b0dff,
            0xf1dfdeff,
        );
        let button = |id: &'static str, title: &'static str, glyph: &[u8], cx: &gpui::App| {
            tool_button(id, title, cx)
                .size(px(20.))
                .child(icon(glyph, 16., colors.text))
        };
        let copy = self.product_icons.get("copy", &COPY);
        let close = self.product_icons.get("close", icons::CLOSE);
        col()
            .id("exception-box")
            .named(Role::Group, "Exception")
            .key_context("ExceptionBox")
            .track_focus(&shown.focus)
            .occlude()
            .w_full()
            .border_t_1()
            .border_b_1()
            .border_color(rgba(border))
            .bg(rgba(back))
            .px(px(10.))
            .py(px(6.))
            .text_color(rgb(colors.text))
            .text_size(px(13.))
            .line_height(px(height))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .items_start()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::BOLD)
                            .child(shown.title.clone()),
                    )
                    .child(
                        button("copy-exception", "Copy", copy, cx)
                            .on_click(cx.listener(|app, _, _, cx| app.copy_exception(cx))),
                    )
                    .child(
                        button("close-exception", "Close", close, cx)
                            .on_click(cx.listener(|app, _, w, cx| app.close_exception(w, cx))),
                    ),
            )
            .children(shown.description.clone().map(|text| div().child(text)))
            .children(shown.trace.clone().map(|text| {
                div()
                    .mt(px(6.5))
                    .font_family(fonts::mono(cx))
                    .child(self.linked_text("exception-trace", text, &shown.links, cx))
            }))
    }

    /// A text of a debugger, with its links to click.
    pub(super) fn linked_text(
        &self,
        id: &'static str,
        text: SharedString,
        links: &Rc<crate::workbench::debug::links::Links>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if links.is_empty() {
            return StyledText::new(text).into_any_element();
        }
        let style = HighlightStyle {
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        };
        let ranges: Vec<_> = links.iter().map(|(range, _)| range.clone()).collect();
        let marks = ranges.iter().map(|range| (range.clone(), style));
        let text = StyledText::new(text).with_highlights(marks.collect::<Vec<_>>());
        let (app, links) = (cx.weak_entity(), links.clone());
        InteractiveText::new(id, text)
            .on_click(ranges, move |at, w, cx| {
                let target = &links[at].1;
                let _ = app.update(cx, |app, cx| app.open_debug_link(target, w, cx));
            })
            .into_any_element()
    }
}
