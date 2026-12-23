//! Read-only snapshots. One virtualized list keeps the two panes aligned,
//! including insertions and deletions that have no row in the other file.
mod insets;
mod model;
mod partial;
pub(super) use partial::Selection;
use std::sync::Arc;

use super::{Workbench, icons, view::viewport::clip};
use crate::document::Pos;
use crate::theme::{self, Palette};
use gpui::{
    Context, Div, HighlightStyle, Pixels, ScrollStrategy, StyledText, UniformListScrollHandle, div,
    pattern_slash, prelude::*, px, rgb, rgba, svg, uniform_list,
};
use gpui_kit::component::{ActiveTheme, scroll::ScrollableElement, tooltip::Tooltip};
use model::{Layout, Model};
use std::{cell::Cell, ops::Range, rc::Rc};

pub(super) fn line_changes(before: String, after: String) -> Vec<[usize; 4]> {
    Model::new(before, after).line_changes()
}

const LINE: f32 = 20.;

/// Compute matches off the UI thread, before attaching GPUI scroll state.
pub(super) struct Prepared(Model);

impl Prepared {
    pub(super) fn new(before: String, after: String) -> Self {
        Self(Model::new(before, after))
    }

    pub(super) fn line_changes(&self) -> Vec<[usize; 4]> {
        self.0.line_changes()
    }
}

pub(super) struct DiffEditor {
    pub title: String,
    pub original: String,
    pub modified: String,
    pub encoding: crate::document::TextEncoding,
    pub version: u64,
    pub git: Option<(std::path::PathBuf, bool)>,
    pub timeline_path: Option<std::path::PathBuf>,
    pub merge_labels: Option<(&'static str, &'static str)>,
    pub history: Option<Rc<super::local_history::Review>>,
    pub partial: Option<super::source_control::PartialReview>,
    state: Rc<State>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Viewport {
    layout: Layout,
    first: usize,
    end: usize,
}

struct State {
    viewport: Cell<Option<Viewport>>,
    rows: std::cell::RefCell<Rc<insets::Rows>>,
    model: Arc<Model>,
    selected: Cell<Option<usize>>,
    scroll: UniformListScrollHandle,
    width: Cell<Pixels>,
    horizontal: Cell<Pixels>,
    current: Cell<usize>,
}

impl State {
    fn layout(&self) -> Layout {
        if self.width.get() < px(620.) {
            Layout::Unified
        } else {
            Layout::Split
        }
    }

    fn navigate(&self, next: bool) {
        let count = self.model.changes.len();
        if count == 0 {
            return;
        }
        let index = (self.current.get() + if next { 1 } else { count - 1 }) % count;
        self.current.set(index);
        self.selected.set(None);
        self.horizontal.set(px(0.));
        self.scroll_to(
            self.model.changes[index].start(self.layout()),
            ScrollStrategy::Center,
        );
    }
}

impl DiffEditor {
    pub(super) fn new(
        title: String,
        original: String,
        modified: String,
        Prepared(model): Prepared,
    ) -> Self {
        let scroll = UniformListScrollHandle::new();
        if let Some(first) = model.changes.first() {
            scroll.scroll_to_item_strict(first.start(Layout::Split), ScrollStrategy::Center);
        }
        Self {
            title,
            original,
            modified,
            encoding: Default::default(),
            version: 0,
            git: None,
            timeline_path: None,
            merge_labels: None,
            history: None,
            partial: None,
            state: Rc::new(State {
                viewport: Cell::new(None),
                rows: Default::default(),
                model: Arc::new(model),
                selected: Cell::new(None),
                scroll,
                width: Cell::new(px(800.)),
                horizontal: Cell::new(px(0.)),
                current: Cell::new(0),
            }),
        }
    }

    pub(super) fn enable_partial(&mut self, review: Option<super::source_control::PartialReview>) {
        if self.state.model.actionable() {
            self.partial = review;
        }
    }

    pub(super) fn local_document(&self) -> Option<&str> {
        let uri = url::Url::parse(&self.modified).ok()?;
        (uri.scheme() == "file"
            && uri.host().is_none()
            && uri.query().is_none()
            && uri.fragment().is_none())
        .then_some(self.state.model.new.text.as_str())
    }

    pub(super) fn viewport(&self) -> Option<Viewport> {
        self.state.viewport.get()
    }

    pub(super) fn modified_range(&self, view: Viewport) -> Option<Range<Pos>> {
        self.state
            .model
            .modified_range(view.first..view.end, view.layout)
    }

    #[cfg(feature = "smoke")]
    pub(super) fn new_text(&self) -> &str {
        &self.state.model.new.text
    }

    pub(super) fn reveal(&self, start: Pos, end: Pos, kind: u8) {
        let state = &self.state;
        let layout = state.layout();
        let Some(last) = state.model.new.len().checked_sub(1) else {
            return;
        };
        // A trailing newline has a final caret position but no separate diff row.
        let row = |p: Pos| state.model.modified_row(p.line.min(last), layout);
        let (Some(first), Some(last)) = (row(start), row(end)) else {
            return;
        };
        let visible = self.viewport().filter(|v| v.layout == layout);
        let (row, strategy) = match kind {
            3 => (first, ScrollStrategy::Top),
            0 | 2 if visible.is_some_and(|v| v.first <= first && last < v.end) => return,
            _ if visible.is_some_and(|v| last - first >= v.end - v.first) => {
                (first, ScrollStrategy::Top)
            }
            1 | 2 => (first.midpoint(last), ScrollStrategy::Center),
            _ if visible.is_some_and(|v| first < v.first) => (first, ScrollStrategy::Top),
            _ => (last, ScrollStrategy::Bottom),
        };
        state.scroll_to(row, strategy);
    }

    pub(super) fn navigate(&self, next: bool) {
        self.state.navigate(next);
    }

    pub(super) fn render(&self, hide_line_numbers: bool, cx: &mut Context<Workbench>) -> Div {
        self.render_with_insets(hide_line_numbers, None, cx)
    }

    pub(super) fn render_with_insets(
        &self,
        hide_line_numbers: bool,
        source: Option<(&super::insets::Insets, u64)>,
        cx: &mut Context<Workbench>,
    ) -> Div {
        let colors = theme::palette(cx);
        let state = &self.state;
        let model = &state.model;
        let layout = state.layout();
        let key = Rc::as_ptr(state) as usize;
        let mut style = Style {
            colors,
            layout,
            x: state.horizontal.get(),
            current: model
                .changes
                .get(state.current.get())
                .map(|h| h.start(layout)),
            removed: if cx.theme().is_dark() {
                0xf48771
            } else {
                0xb42318
            },
            gutter: if hide_line_numbers {
                px(0.)
            } else {
                px(12. + 8. * (model.old.len().max(model.new.len()).max(100).ilog10() + 1) as f32)
            },
        };
        // Changing the gutter can expose more text without resizing the list.
        style.x = style.x.min(style.max_x(state));
        state.horizontal.set(style.x);
        let mut header = row()
            .h(px(30.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(colors.border))
            .text_size(px(12.))
            .text_color(rgb(colors.dim))
            .overflow_hidden();
        if model.changes.is_empty() {
            header = header.child(div().pl(px(12.)).child(if model.limited {
                "No changes in preview"
            } else {
                "No changes"
            }));
        } else {
            let removed = div()
                .text_color(rgb(style.removed))
                .child(format!("−{}", model.removed));
            let added = div()
                .text_color(rgb(colors.added))
                .child(format!("+{}", model.added));
            let mut right = row()
                .h_full()
                .flex_1()
                .min_w_0()
                .pl(px(10.))
                .pr(px(6.))
                .gap(px(6.));
            if layout == Layout::Split {
                header = header.child(
                    row()
                        .h_full()
                        .flex_1()
                        .min_w_0()
                        .pl(px(12.))
                        .gap(px(6.))
                        .child(if let Some(history) = &self.history {
                            if history.exists() {
                                "On disk"
                            } else {
                                "Deleted"
                            }
                        } else if let Some((left, _)) = self.merge_labels {
                            left
                        } else if self.original.starts_with("code-gpui-ours:") {
                            "Ours"
                        } else if let Some((_, staged)) = &self.git {
                            if *staged { "HEAD" } else { "Index" }
                        } else {
                            "Original"
                        })
                        .child(removed),
                );
                right =
                    right
                        .border_l_1()
                        .border_color(rgb(colors.border))
                        .child(match &self.git {
                            Some((_, true)) => "Index",
                            Some((_, false)) => "Working Tree",
                            None if self.history.is_some() => "Local History",
                            None => self.merge_labels.map_or("Modified", |(_, right)| right),
                        });
            } else {
                right = right.child("Unified").child(removed);
            }
            right = right.child(added).child(div().flex_1()).child(format!(
                "{} of {}",
                state.current.get() + 1,
                model.changes.len()
            ));
            for (label, glyph, next) in [
                ("Previous Change", '\u{eaa1}', false),
                ("Next Change", '\u{ea9a}', true),
            ] {
                let nav = Rc::clone(state);
                right = right.child(
                    row()
                        .id((label, key))
                        .size(px(22.))
                        .flex_shrink_0()
                        .justify_center()
                        .cursor_pointer()
                        .rounded(px(3.))
                        .text_color(rgb(colors.text))
                        .hover(move |s| s.bg(rgb(colors.hover)))
                        .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
                        .child(
                            svg()
                                .data(&icons::codicon(glyph).unwrap_or_default())
                                .text_color(rgb(colors.text))
                                .size(px(16.)),
                        )
                        .on_click(cx.listener(move |_, _, _, cx| {
                            nav.navigate(next);
                            cx.notify();
                        })),
                );
            }
            header = header.child(right);
        }
        let mut area = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(colors.editor));
        if let Some(history) = &self.history {
            let version = self.version;
            area = area.child(
                row()
                    .h(px(32.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .gap(px(8.))
                    .text_size(px(12.))
                    .border_b_1()
                    .border_color(rgb(colors.border))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_color(rgb(colors.dim))
                            .child(format!(
                                "{} · {}",
                                history.entry.description(),
                                history.format
                            )),
                    )
                    .when_else(
                        history.unchanged,
                        |row| row.child("Current version"),
                        |header| {
                            header.child(
                                row()
                                    .id(("restore-history", key))
                                    .h(px(22.))
                                    .px(px(8.))
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .rounded(px(3.))
                                    .text_color(rgb(colors.link))
                                    .hover(move |s| s.bg(rgb(colors.hover)))
                                    .child("Restore…")
                                    .on_click(cx.listener(move |app, _, w, cx| {
                                        app.ask_restore(Some(version), w, cx)
                                    })),
                            )
                        },
                    ),
            );
        }
        area = area.child(header);
        let actionable = self.partial.is_some();
        if actionable {
            area = area.child(self.partial_bar(colors, key, cx));
        }
        if model.limited || model.simplified {
            area = area.child(
                div()
                    .px(px(12.))
                    .py(px(3.))
                    .text_size(px(12.))
                    .text_color(rgb(colors.modified))
                    .child(if model.limited {
                        "Preview limited to the first 100,000 lines of each file."
                    } else {
                        "Simplified comparison for highly repetitive content."
                    }),
            );
        }
        if model.rows(layout) == 0 {
            return area;
        }
        let render = Rc::clone(state);
        let pan = Rc::clone(state);
        let (rows, overlay) = self.inset_rows(source, style);
        let count = rows.display(model.rows(layout), layout);
        let mut list = uniform_list(("diff-lines", key), count, {
            let rows = rows.clone();
            let owner = cx.weak_entity();
            move |range, _, _| {
                range
                    .map(|i| {
                        let Some(i) = rows.model_row(i, layout) else {
                            return div().h(px(LINE)).w_full().into_any_element();
                        };
                        let line = style.line(&render.model, i);
                        if !actionable || render.model.change_at(i, layout).is_none() {
                            return line.into_any_element();
                        }
                        let target = render.clone();
                        let owner = owner.clone();
                        line.id(("git-diff-line", i))
                            .cursor_pointer()
                            .when(render.selected.get() == Some(i), |line| {
                                line.child(
                                    div()
                                        .absolute()
                                        .size_full()
                                        .border_1()
                                        .border_color(rgb(colors.accent)),
                                )
                            })
                            .on_click(move |_, _, cx| {
                                if layout == target.layout() {
                                    target.select(i);
                                    let _ = owner.update(cx, |_, cx| cx.notify());
                                }
                            })
                            .into_any_element()
                    })
                    .collect()
            }
        })
        .track_scroll(&state.scroll)
        .flex_1()
        .min_h_0()
        .w_full()
        .font_family(cx.theme().mono_font_family.clone())
        .text_color(rgb(colors.editor_text))
        .text_size(px(13.))
        .line_height(px(LINE))
        .on_scroll(cx.listener(move |_, event: &gpui::ScrollEvent, _, cx| {
            let delta = event.delta.pixel_delta(px(LINE));
            if delta.x.abs() > delta.y.abs() {
                let x = (pan.horizontal.get() - delta.x).clamp(px(0.), style.max_x(&pan));
                pan.horizontal.set(x);
                cx.stop_propagation();
                cx.notify();
            }
        }));
        list.style().restrict_scroll_to_axis = Some(true);
        let resize = Rc::clone(state);
        let owner = cx.weak_entity();
        let body = div()
            .id(("diff-body", key))
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(list)
            .children(overlay)
            .vertical_scrollbar(&state.scroll);
        area.child(body)
            .on_children_prepainted(move |bounds, window, _| {
                // Measure the list body after the header and optional preview notice.
                let size = bounds.last().unwrap().size;
                let width = size.width;
                let top = -resize.scroll.0.borrow().base_handle.offset().y / px(LINE);
                resize
                    .viewport
                    .set((width > px(0.) && size.height > px(0.)).then(|| {
                        let shown = clip(top, top + size.height / px(LINE), count);
                        let first = if shown.is_empty() {
                            (top as usize).min(count - 1)
                        } else {
                            shown.start
                        };
                        Viewport {
                            layout,
                            first: rows.boundary(first, layout),
                            end: rows.boundary(shown.end.max(first + 1), layout),
                        }
                    }));
                if width == resize.width.replace(width) {
                    return;
                }
                let changed = resize.layout() != layout;
                if changed {
                    // A paired replacement becomes two different actions in unified mode.
                    resize.selected.set(None);
                    let row = rows.resize(&resize.model, top as usize, layout, resize.layout());
                    resize
                        .scroll
                        .scroll_to_item_strict(row, ScrollStrategy::Top);
                }
                let x = resize.horizontal.get().min(style.max_x(&resize));
                if x != resize.horizontal.replace(x) || changed {
                    let owner = owner.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    });
                }
            })
    }
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}

#[derive(Clone, Copy)]
struct Style {
    colors: Palette,
    removed: u32,
    layout: Layout,
    gutter: Pixels,
    x: Pixels,
    current: Option<usize>,
}

impl Style {
    fn max_x(&self, state: &State) -> Pixels {
        let columns = state.model.old.columns.max(state.model.new.columns);
        let available = match state.layout() {
            Layout::Split => state.width.get() / 2. - self.gutter,
            Layout::Unified => state.width.get() - 2. * self.gutter,
        };
        (px(8. * columns as f32 + 40.) - available).max(px(0.))
    }

    fn line(&self, model: &Model, index: usize) -> Div {
        let item = model.row(index, self.layout);
        let old = item.old.map(|i| model.old.display(i, item.changed));
        let new = item.new.map(|i| model.new.display(i, item.changed));
        let (red, green) = match (&old, &new) {
            (Some(a), Some(b)) if item.changed => model::highlight(a, b),
            _ => (0..0, 0..0),
        };
        let line = row().relative().w_full().h(px(LINE)).whitespace_nowrap();
        let old_no = self.number(item.old);
        let new_no = self.number(item.new);
        let minus = item.changed.then_some(("−", self.removed, red));
        let plus = item.changed.then_some(("+", self.colors.added, green));
        let line = if self.layout == Layout::Split {
            line.child(self.pane(old_no, old, minus))
                .child(
                    div()
                        .w(px(1.))
                        .flex_shrink_0()
                        .h_full()
                        .bg(rgb(self.colors.border)),
                )
                .child(self.pane(new_no, new, plus))
        } else if !item.changed {
            line.child(self.pane(row().child(old_no).child(new_no), new, None))
        } else if item.insertion {
            line.child(self.pane(row().child(self.number(None)).child(new_no), new, plus))
        } else {
            line.child(self.pane(row().child(old_no).child(self.number(None)), old, minus))
        };
        line.when(self.current == Some(index), |line| {
            line.child(
                div()
                    .absolute()
                    .left_0()
                    .w(px(2.))
                    .h_full()
                    .bg(rgb(self.colors.accent)),
            )
        })
    }

    fn number(&self, number: Option<usize>) -> Div {
        if self.gutter == px(0.) {
            return div();
        }
        div()
            .w(self.gutter)
            .flex_shrink_0()
            .pr(px(4.))
            .text_right()
            .text_size(px(12.))
            .text_color(rgb(self.colors.line_number))
            .when_some(number, |el, i| el.child((i + 1).to_string()))
    }

    fn pane(
        &self,
        numbers: Div,
        text: Option<String>,
        change: Option<(&'static str, u32, Range<usize>)>,
    ) -> Div {
        let mut pane = row().flex_1().min_w_0().h_full().overflow_hidden();
        let Some(text) = text else {
            return pane.bg(pattern_slash(
                rgba(self.colors.line_number << 8 | 0x30),
                1.,
                5.,
            ));
        };
        let mut code = StyledText::new(text);
        let mut sign = div().flex_shrink_0().w(px(20.)).text_center();
        if let Some((symbol, color, range)) = change {
            sign = sign.text_color(rgb(color)).child(symbol);
            pane = pane.bg(rgba(color << 8 | 0x27));
            if !range.is_empty() {
                code = code.with_highlights([(
                    range,
                    HighlightStyle {
                        background_color: Some(rgba(color << 8 | 0x52).into()),
                        ..Default::default()
                    },
                )]);
            }
        }
        pane.child(numbers).child(sign).child(
            row()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(div().relative().left(-self.x).flex_shrink_0().child(code)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preparation_crosses_threads_and_navigation_wraps() {
        let prepared =
            std::thread::spawn(|| Prepared::new("a\nmatch\nb\n".into(), "c\nd\nmatch\ne\n".into()))
                .join()
                .unwrap();
        let editor = DiffEditor::new("Diff".into(), "a".into(), "b".into(), prepared);
        editor.state.width.set(px(400.));
        editor.navigate(false);
        assert_eq!(editor.state.current.get(), 1);
        let target = editor
            .state
            .scroll
            .0
            .borrow()
            .deferred_scroll_to_item
            .unwrap();
        assert_eq!(target.item_index, 4);
        editor.navigate(true);
        assert_eq!(editor.state.current.get(), 0);
    }
}
