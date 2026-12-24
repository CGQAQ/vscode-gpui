//! Review actions occupy their own lane immediately left of the editor.
use super::*;
use gpui::{AnyElement, AvailableSpace, canvas, point, size};
use std::{ops::RangeInclusive, sync::LazyLock};

pub(super) const WIDTH: f32 = 18.;
pub(in crate::workbench) type GutterRows = (Vec<RangeInclusive<usize>>, Vec<usize>);

// Providers can overlap, and a single range can span millions of rows. Walk
// only the visible buffer lines. An existing discussion wins over the plus.
fn markers(
    visible: impl Iterator<Item = usize>,
    (mut ranges, mut threads): GutterRows,
) -> impl Iterator<Item = (usize, bool)> {
    ranges.sort_unstable_by_key(|span| *span.start());
    threads.sort_unstable();
    let mut ranges = ranges.into_iter().peekable();
    visible.filter_map(move |line| {
        while ranges.next_if(|span| *span.end() < line).is_some() {}
        let thread = threads.binary_search(&line).is_ok();
        (thread || ranges.peek().is_some_and(|span| span.contains(&line))).then_some((line, thread))
    })
}

impl Workbench {
    pub(super) fn comment_gutter(
        &self,
        state: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let rows = self.review_gutter_rows(state, cx)?;
        if rows.0.is_empty() && rows.1.is_empty() {
            return None;
        }
        static COMMENT: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ea6b}').unwrap());
        let comment = self.product_icons.get("comment", &COMMENT).to_owned();
        let add = self.product_icons.get("add", icons::ADD).to_owned();
        let owner = cx.weak_entity();
        let state = state.clone();
        let target = state.entity_id();
        Some(
            canvas(
                move |_, window, cx| {
                    // This canvas follows the editor in prepaint order. Use its
                    // current geometry, including folds, lenses and soft wraps.
                    let editor = state.read(cx);
                    let visible = editor.visible_row_range()?;
                    let height = editor.line_height()?;
                    let area = editor.input_bounds();
                    if height <= px(0.) || area.size.height <= px(0.) || area.size.width <= px(0.) {
                        return None;
                    }
                    let colors = theme::palette(cx);
                    let width = px(WIDTH);
                    let mut lane = div()
                        .id(("comment-gutter", target))
                        .relative()
                        .w(width)
                        .h(area.size.height)
                        .overflow_hidden();
                    let glyph_size = f32::from(height).min(16.);
                    for (line, thread) in markers(guide_layer::visible_rows(editor, visible), rows)
                    {
                        let Some(bounds) = editor.row_bounds(line) else {
                            continue;
                        };
                        // Only the first visual line of a wrapped row gets a button.
                        if bounds.top() >= area.bottom() || bounds.top() + height <= area.top() {
                            continue;
                        }
                        let owner = owner.clone();
                        let (glyph, tint, tip) = if thread {
                            (&comment, colors.link, "Show Comments")
                        } else {
                            (&add, colors.button_text, "Add Comment")
                        };
                        lane = lane.child(
                            row()
                                .id(line)
                                // A button on every line would be in the way of a reader.
                                .when(thread, |s| {
                                    s.named(Role::Button, format!("{tip}, line {}", line + 1))
                                })
                                .absolute()
                                .left_0()
                                .top(bounds.top() - area.top())
                                .w(width)
                                .h(height)
                                .justify_center()
                                .rounded(px(3.))
                                .cursor_pointer()
                                .group("comment-row")
                                .hover(move |s| {
                                    s.bg(rgb(if thread { colors.hover } else { colors.button }))
                                })
                                .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                                .tooltip_show_delay(tip_delay::delay())
                                .child(
                                    div()
                                        .when(!thread, |s| {
                                            s.invisible()
                                                .group_hover("comment-row", |s| s.visible())
                                        })
                                        .child(icon(glyph, glyph_size, tint)),
                                )
                                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                    let _ = owner.update(cx, |app, cx| {
                                        if app
                                            .tabs
                                            .get(app.active)
                                            .and_then(Tab::editor)
                                            .is_some_and(|e| e.entity_id() == target)
                                        {
                                            app.open_gutter_review(line, window, cx);
                                        }
                                    });
                                }),
                        );
                    }
                    let mut layer = lane.into_any_element();
                    layer.prepaint_as_root(
                        point(area.left() - width, area.top()),
                        size(width, area.size.height).map(AvailableSpace::Definite),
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
            .left_0()
            .top_0()
            .w(px(WIDTH))
            .h_full()
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_folds_and_overlapping_review_ranges() {
        let rows = (vec![4..=7, 1..=5, 9..=usize::MAX], vec![4, 0, 4, 8]);
        assert_eq!(
            markers([0, 1, 4, 7, 8, 1_000_000].into_iter(), rows).collect::<Vec<_>>(),
            [
                (0, true),
                (1, false),
                (4, true),
                (7, false),
                (8, true),
                (1_000_000, false)
            ]
        );
        assert_eq!(
            markers(0..5, (std::iter::once(2..=2).collect(), vec![4])).collect::<Vec<_>>(),
            [(2, false), (4, true)]
        );
    }
}
