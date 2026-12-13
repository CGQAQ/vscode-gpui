//! A comparison is a virtualized list, not a pair of text editor entities.
//! Keep model indices independent of webview rows so a spacer can never
//! become a Git action or contribute to the modified document's viewport.
use super::*;
use crate::{host::insets::View, workbench::insets::Insets};
use gpui::{AnyElement, Bounds, point, size};

#[derive(Clone, PartialEq, Eq)]
struct Gap {
    handle: u64,
    split: usize,
    unified: usize,
    height: usize,
    previous: usize,
}

impl Gap {
    fn start(&self, layout: Layout) -> usize {
        self.previous
            + match layout {
                Layout::Split => self.split,
                Layout::Unified => self.unified,
            }
    }

    fn end(&self, layout: Layout) -> usize {
        self.start(layout) + self.height
    }
}

#[derive(Default, PartialEq, Eq)]
pub(super) struct Rows(Vec<Gap>);

impl Rows {
    fn new(model: &Model, items: impl Iterator<Item = (u64, usize, usize)>) -> Self {
        let mut items = items.collect::<Vec<_>>();
        items.sort_unstable_by_key(|&(handle, line, _)| (line, handle));
        let mut previous = 0;
        let gaps = items
            .into_iter()
            .filter_map(|(handle, line, height)| {
                let gap = Gap {
                    handle,
                    split: model.modified_row(line, Layout::Split)? + 1,
                    unified: model.modified_row(line, Layout::Unified)? + 1,
                    height,
                    previous,
                };
                previous += height;
                Some(gap)
            })
            .collect();
        Self(gaps)
    }

    // Map a model row (or the end boundary) to the list, skipping all
    // spacers inserted after previous rows, including stacked webviews.
    pub(super) fn display(&self, row: usize, layout: Layout) -> usize {
        let n = self
            .0
            .partition_point(|gap| gap.start(layout) - gap.previous <= row);
        row + self.padding(n)
    }

    fn padding(&self, n: usize) -> usize {
        self.0[..n]
            .last()
            .map_or(0, |gap| gap.previous + gap.height)
    }

    // Count model rows strictly before a list boundary. Inside a webview
    // this stays constant, even if the entire viewport consists of spacers.
    pub(super) fn boundary(&self, index: usize, layout: Layout) -> usize {
        let n = self.0.partition_point(|gap| gap.end(layout) <= index);
        let boundary = self
            .0
            .get(n)
            .map_or(index, |gap| index.min(gap.start(layout)));
        boundary - self.padding(n)
    }

    pub(super) fn model_row(&self, index: usize, layout: Layout) -> Option<usize> {
        let row = self.boundary(index, layout);
        (self.display(row, layout) == index).then_some(row)
    }

    fn anchor(&self, next: &Self, model: &Model, index: usize, from: Layout, to: Layout) -> usize {
        if let Some(gap) = self
            .0
            .iter()
            .find(|gap| (gap.start(from)..gap.end(from)).contains(&index))
            && let Some(target) = next.0.iter().find(|other| other.handle == gap.handle)
        {
            return target.start(to) + (index - gap.start(from)).min(target.height - 1);
        }
        let row = self.boundary(index, from);
        let translated = model.translate(row, from, to);
        next.display(translated, to)
            .min(next.display(model.rows(to), to).saturating_sub(1))
    }

    pub(super) fn resize(&self, model: &Model, index: usize, from: Layout, to: Layout) -> usize {
        self.anchor(self, model, index, from, to)
    }
}

impl State {
    pub(super) fn scroll_to(&self, row: usize, strategy: ScrollStrategy) {
        self.scroll
            .scroll_to_item_strict(self.rows.borrow().display(row, self.layout()), strategy);
    }
}

impl DiffEditor {
    pub(in crate::workbench) fn accepts_inset(&self, view: &View) -> bool {
        view.diff_version == Some(self.version)
            && view.path.is_none()
            && view.uri.as_ref() == Some(&self.modified)
            && view.line < self.state.model.new.len()
    }

    pub(super) fn inset_rows(
        &self,
        source: Option<(&Insets, u64)>,
        style: Style,
    ) -> (Rc<Rows>, Option<AnyElement>) {
        let state = &self.state;
        let layout = style.layout;
        let next = Rows::new(
            &state.model,
            source
                .into_iter()
                .flat_map(|(insets, tab)| insets.comparison(tab, self.version)),
        );
        let mut current = state.rows.borrow_mut();
        if **current != next {
            // Preserve the top source line when an extension changes the
            // number of reserved rows above the viewport.
            let scroll = state.scroll.0.borrow();
            let top = -scroll.base_handle.offset().y / px(LINE);
            let pending = scroll.deferred_scroll_to_item;
            drop(scroll);
            if let Some(target) = pending {
                let row = current.anchor(&next, &state.model, target.item_index, layout, layout);
                state.scroll.scroll_to_item_strict(row, target.strategy);
            } else if top > 0. {
                let first = top as usize;
                let row = current.anchor(&next, &state.model, first, layout, layout);
                if row != first {
                    state.scroll.scroll_to_item_strict(row, ScrollStrategy::Top);
                }
            }
            *current = Rc::new(next);
        }
        let rows = current.clone();
        let scroll = state.scroll.clone();
        let overlay = source.and_then(|(insets, _)| {
            insets.overlay(
                rows.0
                    .iter()
                    .map(|gap| (gap.handle, gap.start(layout)..gap.end(layout))),
                move |bounds, range, _| {
                    let offset = scroll.0.borrow().base_handle.offset().y;
                    Some((
                        bounds,
                        inset_bounds(layout, style.gutter, bounds, range, offset),
                    ))
                },
            )
        });
        (rows, overlay)
    }
}

fn inset_bounds(
    layout: Layout,
    gutter: Pixels,
    body: Bounds<Pixels>,
    rows: Range<usize>,
    offset: Pixels,
) -> Bounds<Pixels> {
    // Keep horizontal scrolling independent of the anchored webview.
    // In split mode one divider pixel separates the equally sized panes.
    let x = body.left()
        + match layout {
            Layout::Split => (body.size.width + px(1.)) / 2. + gutter,
            Layout::Unified => 2. * gutter,
        }
        + px(20.);
    let y = body.top() + px(LINE) * rows.start as f32 + offset;
    Bounds::new(
        point(x, y),
        size(body.right() - x - px(12.), px(LINE) * rows.len() as f32),
    )
}
#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> DiffEditor {
        let mut editor = DiffEditor::new(
            "Review changes".into(),
            "saved:/base".into(),
            "file:///new".into(),
            Prepared::new("a\nx\ny\nz\nb\nc\n".into(), "a\nu\nb\nv\n".into()),
        );
        editor.version = 9;
        editor
    }

    #[test]
    fn inset_refuses_an_old_snapshot_original_uri_or_invisible_line() {
        let editor = editor();
        let mut view: View = serde_json::from_value(serde_json::json!({
            "handle": 1, "generation": 1, "tabId": "diff:1", "diffVersion": 9,
            "uri": "file:///new", "html": "", "enableScripts": false, "roots": [],
            "line": 3, "height": 4
        }))
        .unwrap();
        assert!(editor.accepts_inset(&view));
        view.line = 4;
        assert!(!editor.accepts_inset(&view));
        view.line = 0;
        view.uri = Some(editor.original.clone());
        assert!(!editor.accepts_inset(&view));
        view.uri = Some(editor.modified.clone());
        view.path = Some("/new".into());
        assert!(!editor.accepts_inset(&view));
        view.path = None;
        for version in [None, Some(8)] {
            view.diff_version = version;
            assert!(!editor.accepts_inset(&view));
        }
    }

    #[test]
    fn stacked_and_tall_insets_preserve_alignment_source_ranges_and_resize_anchor() {
        let editor = editor();
        let model = &editor.state.model;
        let rows = Rows::new(model, [(9, 3, 4096), (2, 1, 3), (1, 1, 2)].into_iter());
        assert_eq!(rows.0.len(), 3);
        assert_eq!(rows.0[0].handle, 1);
        for layout in [Layout::Unified, Layout::Split] {
            let count = model.rows(layout);
            let total = rows.display(count, layout);
            assert_eq!(total, count + 4101);
            let first = model.modified_row(1, layout).unwrap() + 1;
            assert_eq!(rows.0[0].start(layout), first);
            assert_eq!(rows.0[1].start(layout), first + 2);
            for index in first..first + 5 {
                assert_eq!(rows.model_row(index, layout), None);
                assert_eq!(rows.boundary(index, layout), first);
            }
            assert!(
                model
                    .modified_range(
                        rows.boundary(first, layout)..rows.boundary(first + 5, layout),
                        layout
                    )
                    .is_none()
            );
            for row in 0..count {
                assert_eq!(rows.model_row(rows.display(row, layout), layout), Some(row));
            }
            assert_eq!(rows.boundary(total, layout), count);
            assert_eq!(rows.model_row(total - 1, layout), None);
        }
        let from = Layout::Split;
        let to = Layout::Unified;
        let gap = &rows.0[2];
        assert_eq!(
            rows.resize(model, gap.start(from) + 32, from, to),
            gap.start(to) + 32
        );
        assert_eq!(
            rows.anchor(&Rows::default(), model, gap.start(from), from, from),
            model.rows(from) - 1
        );
    }

    #[test]
    fn navigation_reveal_and_git_actions_keep_model_indices() {
        let editor = editor();
        let state = &editor.state;
        let rows = Rc::new(Rows::new(&state.model, [(1, 0, 8)].into_iter()));
        *state.rows.borrow_mut() = rows.clone();
        let target = || {
            state
                .scroll
                .0
                .borrow()
                .deferred_scroll_to_item
                .unwrap()
                .item_index
        };
        for width in [900., 350.] {
            state.width.set(px(width));
            let layout = state.layout();
            state.current.set(0);
            editor.select_line(true);
            let selected = state.model.changes[0].start(layout);
            assert_eq!(state.selected.get(), Some(selected));
            assert_eq!(target(), selected + 8);
            editor.navigate(true);
            assert_eq!(target(), state.model.changes[1].start(layout) + 8);
            let pos = Pos {
                line: 2,
                character: 0,
            };
            editor.reveal(pos, pos, 3);
            assert_eq!(target(), state.model.modified_row(2, layout).unwrap() + 8);
        }
    }

    #[test]
    fn placement_respects_modified_pane_gutters_and_scroll() {
        let body = Bounds::new(point(px(10.), px(40.)), size(px(801.), px(200.)));
        let split = inset_bounds(Layout::Split, px(36.), body, 2..6, px(-60.));
        assert_eq!(split.left(), px(467.));
        assert_eq!(split.top(), px(20.));
        assert_eq!(split.size.height, px(80.));
        assert_eq!(split.intersect(&body).size.height, px(60.));
        let inline = inset_bounds(Layout::Unified, px(36.), body, 2..6, px(0.));
        assert_eq!(inline.left(), px(102.));
        assert_eq!(inline.right(), split.right());
    }
}
