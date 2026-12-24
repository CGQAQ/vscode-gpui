//! Lay out the enclosing scopes against the editor's actual visual rows.
use super::*;
use fonts::Letters;
use gpui::{AnyElement, App, AvailableSpace, Bounds, Pixels, StyledText, canvas, point, size};
use gpui_kit::component::{
    ActiveTheme,
    input::{FoldRange, RopeExt},
};
use source_editor::{FOLD_COLUMN, GAP, label_for};
use sticky::{Header, Pane};

// Each scope owns one row. As the end of a scope approaches the top of
// its slot it pushes that header out without moving the enclosing headers.
fn headers(
    scopes: &[FoldRange],
    rows: &[(usize, Pixels)],
    area: Bounds<Pixels>,
    height: Pixels,
    limit: usize,
    folded: impl Fn(usize) -> bool,
) -> Vec<Header> {
    let mut result = vec![];
    let (Some(&(first, _)), Some(&(last, _))) = (rows.first(), rows.last()) else {
        return result;
    };
    let limit =
        limit.min((f32::from(area.size.height) / f32::from(height) * 0.25).round() as usize);
    for scope in &scopes[..scopes.partition_point(|r| r.start_line <= last)] {
        if result.len() == limit {
            break;
        }
        let (start, end) = (scope.start_line, scope.end_line);
        if end <= first || start >= end {
            continue;
        }
        let top = area.top() + height * result.len() as f32;
        let boundary = |line: usize| {
            rows.get(rows.partition_point(|(row, _)| *row < line))
                .map_or(area.bottom(), |(_, y)| *y)
        };
        if start >= first && boundary(start) >= top {
            continue;
        }
        let remaining = boundary(end) - top;
        if remaining <= px(0.) || folded(start) {
            continue;
        }
        result.push(Header {
            start,
            end,
            bounds: Bounds::new(
                point(area.left(), top),
                size(area.size.width, height.min(remaining)),
            ),
        });
        if remaining < height {
            break;
        }
    }
    result
}

fn label(pane: &Pane, editor: &EditorState, line: usize, cx: &App) -> StyledText {
    let base = editor.text().line_start_offset(line);
    let mut text = String::new();
    let mut offsets = vec![];
    let mut column = 0;
    let mut bytes = 0;
    for ch in editor.text().slice_line(line).chars().take(4096) {
        if ch == '\t' {
            let spaces = pane.options.tab_size - column % pane.options.tab_size;
            text.extend(std::iter::repeat_n(' ', spaces));
            column += spaces;
            offsets.push((bytes + 1, text.len() - bytes - 1));
        } else if ch == '\r' || ch == '\n' {
            break;
        } else {
            text.push(ch);
            column += 1;
        }
        bytes += ch.len_utf8();
    }
    let map = |at: usize| {
        let pos = at.saturating_sub(base).min(bytes);
        let i = offsets.partition_point(|(offset, _)| *offset <= pos);
        pos + if i == 0 { 0 } else { offsets[i - 1].1 }
    };
    let spans = &pane.source.highlights;
    let index = spans.partition_point(|(r, _)| r.end <= base);
    let highlights = spans[index..]
        .iter()
        .take_while(|(r, _)| r.start < base + bytes)
        .filter_map(|(r, name)| {
            let style = cx.theme().highlight_theme.style.syntax.style(name)?;
            let range = map(r.start)..map(r.end);
            text.get(range.clone()).map(|_| (range, style))
        })
        .collect::<Vec<_>>();
    StyledText::new(text).with_highlights(highlights)
}

impl Workbench {
    pub(super) fn sticky_layer(
        &self,
        state: &Entity<EditorState>,
        letters: &Letters,
        lines: lines::Lines,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let session = self
            .sticky
            .panes
            .iter()
            .find(|p| &p.editor == state)?
            .session;
        let owner = cx.weak_entity();
        let target = state.entity_id();
        let letters = letters.clone();
        Some(
            canvas(
                move |_, window, cx| {
                    let entity = owner.upgrade()?;
                    let pane = entity
                        .read(cx)
                        .sticky
                        .panes
                        .iter()
                        .find(|p| p.session == session)?;
                    let editor = pane.editor.read(cx);
                    pane.frame.borrow_mut().rows.clear();
                    let area = editor.input_bounds();
                    let height = editor.line_height()?;
                    let offset = editor.text_origin_offset()?;
                    if editor.scroll_y_f64() >= 0.
                        || area.size.width <= offset
                        || height <= px(0.)
                        || area.size.height <= height
                    {
                        return None;
                    }
                    let rows = guide_layer::visible_rows(editor, editor.visible_row_range()?)
                        .filter_map(|line| {
                            let b = editor.row_bounds(line)?;
                            (b.bottom() > area.top() && b.top() < area.bottom())
                                .then_some((line, b.top()))
                        })
                        .take(pane.options.limit + 2)
                        .collect::<Vec<_>>();
                    let map = editor.display_map();
                    let last = editor.text().lines_len();
                    let headers = headers(
                        pane.candidates(editor),
                        &rows,
                        area,
                        height,
                        pane.options.limit,
                        |line| {
                            line >= last
                                || map.is_buffer_line_hidden(line)
                                || (line + 1 < last && map.is_buffer_line_hidden(line + 1))
                        },
                    );
                    let total = headers.last()?.bounds.bottom() - area.top();
                    let colors = theme::palette(cx);
                    let focused = pane.focus.is_focused(window);
                    let selected = pane.frame.borrow().selected.min(headers.len() - 1);
                    let back = theme::color(
                        cx,
                        "editorStickyScroll.background",
                        colors.editor,
                        colors.editor,
                    );
                    let gutter =
                        theme::color(cx, "editorStickyScrollGutter.background", back, back);
                    let shadow = theme::line(cx, "editorStickyScroll.shadow");
                    let hover = theme::line(cx, "editorStickyScrollHover.background");
                    let edge = theme::line(cx, "editorStickyScroll.border");
                    let mut layer = div()
                        .id(("sticky", target))
                        .named(Role::Group, "Sticky Scroll")
                        .track_focus(&pane.focus)
                        .relative()
                        .w(area.size.width)
                        .h(total)
                        .overflow_hidden()
                        .font(letters.font.clone())
                        .text_size(letters.size)
                        .line_height(height)
                        .text_color(rgb(colors.editor_text))
                        .bg(rgb(back))
                        .shadow(vec![gpui::BoxShadow {
                            color: shadow.into(),
                            offset: gpui::point(px(0.), px(4.)),
                            blur_radius: px(2.),
                            spread_radius: px(-2.),
                            inset: false,
                        }])
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .w(offset)
                                .h_full()
                                .bg(rgb(gutter)),
                        );
                    let caret = editor.cursor_position().line as usize + 1;
                    let right = offset - px(GAP) - px(if lines.folding { FOLD_COLUMN } else { 0. });
                    let scroll = if pane.options.horizontal {
                        editor.text_bounds()?.left() - area.left()
                    } else {
                        px(0.)
                    };
                    for (i, h) in headers.iter().enumerate() {
                        let line = h.start;
                        let can_fold = lines.has_controls()
                            && editor
                                .fold_candidates()
                                .binary_search_by_key(&line, |r| r.start_line)
                                .is_ok();
                        let owner = owner.clone();
                        let visible = h.bounds.size.height;
                        let mut content = div()
                            .absolute()
                            .top(visible - height)
                            .left_0()
                            .w_full()
                            .h(height)
                            .whitespace_nowrap()
                            .child(
                                div()
                                    .absolute()
                                    .left(offset)
                                    .right_0()
                                    .h(height)
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .absolute()
                                            .left(scroll)
                                            .h(height)
                                            .child(label(pane, editor, line, cx)),
                                    ),
                            );
                        if let Some(number) = label_for(lines.numbers, line + 1, caret, last) {
                            content = content.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .w(right)
                                    .text_right()
                                    .text_color(rgb(if caret == line + 1 {
                                        colors.text
                                    } else {
                                        colors.line_number
                                    }))
                                    .child(number.to_string()),
                            );
                        }
                        if can_fold {
                            content = content.child(
                                row()
                                    .absolute()
                                    .left(right)
                                    .w(px(FOLD_COLUMN))
                                    .h(height)
                                    .justify_center()
                                    .child(icon(icons::CHEVRON_DOWN, 14., colors.line_number)),
                            );
                        }
                        let words = editor.text().slice_line(line).to_string();
                        layer = layer.child(
                            div()
                                .id(line)
                                .role(Role::Button)
                                .says(roles::words([words]))
                                .absolute()
                                .top(h.bounds.top() - area.top())
                                .left_0()
                                .w_full()
                                .h(visible)
                                .overflow_hidden()
                                .cursor_pointer()
                                .when(focused && selected == i, |s| {
                                    s.bg(rgb(colors.hover))
                                        .outlined(colors)
                                        .border_1()
                                        .border_color(rgb(colors.link))
                                })
                                .hover(move |s| s.bg(hover))
                                .child(content)
                                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                    let x = event.position.x - area.left();
                                    let fold =
                                        can_fold && x >= right && x < right + px(FOLD_COLUMN);
                                    let _ = owner.update(cx, |app, cx| {
                                        app.sticky_goto(
                                            session,
                                            line,
                                            event.modifiers.shift && !fold,
                                            fold,
                                            window,
                                            cx,
                                        )
                                    });
                                }),
                        );
                    }
                    *pane.frame.borrow_mut() = sticky::Frame {
                        rows: headers,
                        selected,
                    };
                    let mut layer = layer.child(line_below(edge)).into_any_element();
                    layer.prepaint_as_root(
                        area.origin,
                        size(area.size.width, total).map(AvailableSpace::Definite),
                        window,
                        cx,
                    );
                    Some(layer)
                },
                |_, layer: Option<AnyElement>, window, cx| {
                    if let Some(mut layer) = layer {
                        layer.paint(window, cx);
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full()
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrapped_rows_hidden_starts_and_sliding_exit() {
        let area = Bounds::new(point(px(5.), px(40.)), size(px(340.), px(240.)));
        let rows = [(4, px(25.)), (5, px(58.)), (10, px(73.)), (11, px(93.))];
        let scopes = [
            FoldRange::new(0, 18),
            FoldRange::new(2, 10),
            FoldRange::new(5, 9),
        ];
        let render = |limit| headers(&scopes, &rows, area, px(20.), limit, |l| l == 5);
        let h = render(5);
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].bounds.top(), px(40.));
        assert_eq!(h[1].bounds.size.height, px(13.));
        assert_eq!(render(1).len(), 1);
        let h = headers(&scopes, &rows[2..], area, px(20.), 5, |_| false);
        assert_eq!(h.len(), 1);
    }
}
