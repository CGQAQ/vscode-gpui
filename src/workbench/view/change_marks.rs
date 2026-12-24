//! The marks of changed lines, in the column that the editor keeps for them.
use super::*;
use crate::workbench::scm_gutter::{Kind, Look, Mark};
use gpui::{
    AnyElement, AvailableSpace, Background, Bounds, PathBuilder, WeakEntity, canvas, pattern_slash,
    point, rgba, size,
};
use std::{ops::Range, rc::Rc};

/// Of a mark under the mouse, and of what a click hits.
const WIDE: f32 = 6.;
/// Removed lines have nothing to stand beside, so a triangle points between
/// the lines around them.
const TRIANGLE: f32 = 4.;

/// A mark beside lines that follow each other on the screen.
#[derive(Debug, PartialEq)]
struct Bar {
    mark: usize,
    line: usize,
    span: Range<f32>,
}

/// The visible lines come in order, each with its place on the screen.
fn bars(marks: &[Mark], lines: impl Iterator<Item = (usize, Range<f32>)>) -> Vec<Bar> {
    let mut bars = Vec::<Bar>::new();
    let mut next = 0;
    for (line, span) in lines {
        while marks.get(next).is_some_and(|mark| mark.line < line) {
            next += 1;
        }
        // A folded line can hide the start of the next change.
        let Some(mark) = marks.get(next).filter(|mark| mark.covers(line)) else {
            continue;
        };
        match bars.last_mut() {
            Some(bar)
                if bar.mark == next
                    && mark.kind != Kind::Deleted
                    && (bar.span.end - span.start).abs() < 0.5 =>
            {
                bar.span.end = span.end;
            }
            _ => bars.push(Bar {
                mark: next,
                line,
                span,
            }),
        }
    }
    bars
}

fn triangle(color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let mut path = PathBuilder::fill();
            path.move_to(bounds.origin);
            path.line_to(point(bounds.right(), bounds.center().y));
            path.line_to(bounds.bottom_left());
            path.close();
            if let Ok(path) = path.build() {
                w.paint_path(path, rgba(color));
            }
        },
    )
    .size_full()
}

impl Workbench {
    pub(super) fn change_marks(
        &self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (marks, look) = self.gutters.beside(editor)?;
        Some(Self::marks_layer(marks, look, editor, cx.weak_entity()))
    }

    /// The same for an editor that knows its marks.
    pub(in crate::workbench) fn marks_layer(
        marks: Rc<[Mark]>,
        look: Look,
        editor: &Entity<EditorState>,
        owner: WeakEntity<Workbench>,
    ) -> AnyElement {
        let editor = editor.clone();
        let target = editor.entity_id();
        let layer = canvas(
            move |_, w, cx| {
                let state = editor.read(cx);
                let visible = state.visible_row_range()?;
                let height = f32::from(state.line_height()?);
                let area = state.input_bounds();
                let margin = Bounds::new(
                    area.origin,
                    size(state.text_origin_offset()?, area.size.height),
                );
                let near = margin.contains(&w.mouse_position());
                let watch = look.on_hover.then_some((margin, near));
                if look.on_hover && !near {
                    return Some((None, watch));
                }
                let lines = guide_layer::visible_rows(state, visible).filter_map(|line| {
                    let row = state.row_bounds(line)?;
                    let top = f32::from(row.top() - area.top());
                    let bottom = f32::from(row.bottom() - area.top());
                    (bottom > 0. && row.top() < area.bottom()).then_some((line, top..bottom))
                });
                let mut lane = div()
                    .relative()
                    .w(px(WIDE))
                    .h(area.size.height)
                    .overflow_hidden();
                for (ix, bar) in bars(&marks, lines).into_iter().enumerate() {
                    let mark = &marks[bar.mark];
                    let color = mark.kind.color(cx);
                    let fill: Background = if look.has_pattern(mark.kind) {
                        pattern_slash(rgba(color), look.width / 2., look.width / 2.)
                    } else {
                        rgba(color).into()
                    };
                    let line = bar.line;
                    let open = {
                        let (owner, editor) = (owner.clone(), editor.clone());
                        move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut gpui::App| {
                            let _ = owner.update(cx, |app, cx| {
                                app.click_change(&editor, line, w, cx);
                            });
                        }
                    };
                    let tip = mark.kind.title();
                    let place = |top: f32, height: f32| {
                        div().absolute().left_0().top(px(top)).h(px(height))
                    };
                    let mut hit = place(bar.span.start, bar.span.end - bar.span.start)
                        .id(("change-mark", ix))
                        .group("change-mark")
                        .w(px(WIDE))
                        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                        .tooltip_show_delay(tip_delay::delay());
                    if look.opens {
                        hit = hit
                            .cursor_pointer()
                            .block_mouse_except_scroll()
                            .on_click(open);
                    }
                    if mark.kind != Kind::Deleted {
                        let bar = div().h_full().w(px(look.width)).bg(fill);
                        let wide = look.opens;
                        hit = hit.child(
                            bar.when(wide, |s| s.group_hover("change-mark", |s| s.w(px(WIDE)))),
                        );
                        lane = lane.child(hit);
                        continue;
                    }
                    let edge = if mark.is_top() {
                        bar.span.start
                    } else {
                        bar.span.end
                    };
                    lane = lane.child(
                        place(edge - TRIANGLE, 2. * TRIANGLE)
                            .w(px(TRIANGLE))
                            .child(triangle(color)),
                    );
                    if look.opens {
                        // It grows to a bar beside the whole last line.
                        let top = bar.span.end - bar.span.start - height;
                        hit = hit.child(
                            place(top, height)
                                .w(px(WIDE))
                                .bg(fill)
                                .invisible()
                                .group_hover("change-mark", |s| s.visible()),
                        );
                    }
                    lane = lane.child(hit);
                }
                let mut layer = lane.id(("change-marks", target)).into_any_element();
                layer.prepaint_as_root(
                    area.origin,
                    size(px(WIDE), area.size.height).map(AvailableSpace::Definite),
                    w,
                    cx,
                );
                Some((Some(layer), watch))
            },
            |_, shown, w, cx| {
                let Some((layer, watch)) = shown else {
                    return;
                };
                if let Some(mut layer) = layer {
                    layer.paint(w, cx);
                }
                if let Some((margin, near)) = watch {
                    w.on_mouse_event(move |event: &MouseMoveEvent, phase, w, _| {
                        if phase.capture() && margin.contains(&event.position) != near {
                            w.refresh();
                        }
                    });
                }
            },
        );
        layer
            .absolute()
            .left_0()
            .top_0()
            .w(px(WIDE))
            .h_full()
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(lines: &[[usize; 4]]) -> Vec<Mark> {
        let text = "\n".repeat(30).as_str().into();
        let marks = lines.iter().map(|lines| Mark::from_lines(*lines, &text));
        marks.collect::<Option<_>>().unwrap()
    }

    fn at(line: usize) -> (usize, Range<f32>) {
        (line, line as f32 * 20.0..line as f32 * 20.0 + 20.)
    }

    #[test]
    fn lines_of_a_change_have_one_bar() {
        let marks = marks(&[[3, 3, 3, 6], [6, 7, 9, 10], [12, 14, 15, 15]]);
        let bar = |mark, line, span| Bar { mark, line, span };
        assert_eq!(
            bars(&marks, (0..20).map(at)),
            [
                bar(0, 2, 40.0..100.),
                bar(1, 8, 160.0..180.),
                bar(2, 13, 260.0..280.)
            ]
        );
        // Something between the lines, or folded ones.
        let lines = [at(2), (3, 80.0..100.), (4, 100.0..120.), (13, 120.0..140.)];
        assert_eq!(
            bars(&marks, lines.into_iter()),
            [
                bar(0, 2, 40.0..60.),
                bar(0, 3, 80.0..120.),
                bar(2, 13, 120.0..140.)
            ]
        );
        assert!(bars(&marks, [at(6), at(20)].into_iter()).is_empty());
        assert!(bars(&[], (0..3).map(at)).is_empty());
    }

    #[test]
    fn lines_removed_from_the_start_mark_the_first_line() {
        let marks = marks(&[[1, 3, 1, 1]]);
        let bars = bars(&marks, (0..3).map(at));
        assert_eq!((bars.len(), bars[0].line), (1, 0));
        assert!(marks[0].is_top());
    }
}
