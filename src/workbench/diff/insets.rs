//! A comparison is a virtualized list, not a pair of text editor entities.
//! Keep model indices independent of webview rows so a spacer can never
//! become a Git action or contribute to the modified document's viewport.
use super::{reviews::Review, rows::Extra, *};
use crate::host::insets::View;
use gpui::{AnyElement, App, Bounds, point, size};

impl State {
    pub(super) fn scroll_to(&self, row: usize, strategy: ScrollStrategy) {
        // Lines that were just shown have their row only in the next frame.
        self.goal.set(Some((row, self.layout())));
        self.scroll
            .scroll_to_item_strict(self.rows.borrow().display(row), strategy);
    }

    /// The rows for this frame, unless they are the same as in the last one.
    pub(super) fn next_rows(
        &self,
        (insets, reviews): (Vec<(u64, usize, usize)>, Vec<Review>),
        right: Option<&Right>,
        style: &Style,
        cx: &App,
    ) -> Option<Rows> {
        let model = self.model();
        let layout = style.layout;
        let widths = style.text_widths(self.width.get());
        let extra = Extra {
            wrap: style.wrap.then(|| (self.letters(), widths)),
            tab: if style.wrap {
                self.options.get().tab
            } else {
                0
            },
            hidden: self
                .regions
                .borrow()
                .list
                .iter()
                .enumerate()
                .map(|(i, region)| (i, region.hidden()))
                .collect(),
            insets,
            reviews,
            lenses: self.lenses.borrow().lines(),
            top: self.find_rows.get(),
            ..Default::default()
        };
        let extra = match right {
            Some(right) => right.extra(&model, extra),
            None if self.open.get() => Extra {
                tail: right::tail(&model, &extra).unwrap_or(0),
                ..extra
            },
            None => extra,
        };
        if self.rows.borrow().current(&model, layout, &extra) {
            return None;
        }
        let mut wrapper = style.wrap.then(|| Wrapper::new(self.letters(), widths, cx));
        let (heights, typed) = (extra.heights.clone(), extra.typed);
        Some(Rows::new(model.clone(), layout, extra, |row| {
            wrapper.as_mut().map_or(1, |wrapper| {
                let heights = heights.as_deref().map(|rows| (typed, rows));
                style.height(&model, row, heights, wrapper)
            })
        }))
    }

    /// Make the rows for this frame and keep the place in the text.
    fn update_rows(
        &self,
        between: (Vec<(u64, usize, usize)>, Vec<Review>),
        right: Option<&Right>,
        style: &Style,
        cx: &App,
    ) -> Rc<Rows> {
        let goal = self.goal.take();
        self.glide.jumps.set(goal.is_some());
        let next = self.next_rows(between, right, style, cx);
        let mut current = self.rows.borrow_mut();
        let Some(next) = next else {
            return current.clone();
        };
        // The editor keeps its place, and the list follows it.
        if right.is_some_and(Right::leads) {
            *current = Rc::new(next);
            return current.clone();
        }
        // Preserve the top source line when the number of rows above changes.
        let scroll = self.scroll.0.borrow();
        let top = -scroll.base_handle.offset().y / px(style.tall);
        let pending = scroll.deferred_scroll_to_item;
        drop(scroll);
        if self.keep_line(&next) {
            // It has scrolled already.
        } else if let Some(target) = pending {
            let row = goal.map_or_else(
                || current.anchor(&next, target.item_index),
                |(row, from)| current.target(&next, row, from),
            );
            if target.scroll_strict {
                self.scroll.scroll_to_item_strict(row, target.strategy);
            } else {
                self.scroll.scroll_to_item(row, target.strategy);
            }
        } else if top > 0. || self.find_keeps.get() && current.grows(&next) {
            let first = top as usize;
            let row = current.anchor(&next, first);
            if row != first {
                self.scroll.scroll_to_item_strict(row, ScrollStrategy::Top);
            }
        }
        *current = Rc::new(next);
        current.clone()
    }
}

impl DiffEditor {
    pub(in crate::workbench) fn accepts_inset(&self, view: &View) -> bool {
        self.cells.is_none()
            && view.diff_version == Some(self.version)
            && view.path.is_none()
            && view.uri.as_ref() == Some(&self.modified)
            && view.line < self.state.new.len()
    }

    pub(super) fn inset_rows(
        &self,
        place: Option<&Place>,
        style: Style,
        cx: &App,
    ) -> (Rc<Rows>, Option<AnyElement>) {
        let state = &self.state;
        let mut insets = place
            .into_iter()
            .flat_map(|place| place.insets.comparison(place.tab, self.version))
            .collect::<Vec<_>>();
        insets.sort_unstable_by_key(|&(handle, line, _)| (line, handle));
        let reviews = place.map(|place| self.reviews(place.workbench, style.tall, cx));
        let right = self.right.as_deref().filter(|_| place.is_some());
        let between = (insets, reviews.unwrap_or_default());
        let rows = state.update_rows(between, right, &style, cx);
        let scroll = state.scroll.clone();
        let overlay = place.and_then(|place| {
            place
                .insets
                .overlay(rows.insets(), move |bounds, range, _| {
                    let offset = scroll.0.borrow().base_handle.offset().y;
                    Some((bounds, inset_bounds(&style, bounds, range, offset)))
                })
        });
        (rows, overlay)
    }
}

fn inset_bounds(
    style: &Style,
    body: Bounds<Pixels>,
    rows: Range<usize>,
    offset: Pixels,
) -> Bounds<Pixels> {
    // Keep horizontal scrolling independent of the anchored webview.
    // In split mode one divider pixel separates the panes.
    let x = body.left() + style.modified_left(body.size.width) + px(line::SIGN);
    let y = body.top() + px(style.tall) * rows.start as f32 + offset;
    Bounds::new(
        point(x, y),
        size(
            body.right() - x - px(12.),
            px(style.tall) * rows.len() as f32,
        ),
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
    fn navigation_reveal_and_git_actions_keep_model_indices() {
        let editor = editor();
        let state = &editor.state;
        let model = state.model();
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
            let extra = Extra {
                insets: vec![(1, 0, 8)],
                ..Default::default()
            };
            *state.rows.borrow_mut() = Rc::new(Rows::new(model.clone(), layout, extra, |_| 1));
            state.current.set(0);
            editor.select_line(true);
            let selected = model.changes[0].start(layout);
            assert_eq!(state.selected.get(), Some(selected));
            assert_eq!(target(), selected + 8);
            editor.navigate(true);
            assert_eq!(target(), model.changes[1].start(layout) + 8);
            let pos = Pos {
                line: 2,
                character: 0,
            };
            editor.reveal(pos, pos, 3);
            assert_eq!(target(), model.modified_row(2, layout).unwrap() + 8);
        }
    }

    #[test]
    fn placement_respects_modified_pane_gutters_and_scroll() {
        let body = Bounds::new(point(px(10.), px(40.)), size(px(801.), px(200.)));
        let mut style = Style {
            size: options::USUAL,
            tall: 20.,
            colors: Palette::default(),
            inks: Default::default(),
            removed: 0,
            layout: Layout::Split,
            gutter: px(36.),
            old_gutter: px(36.),
            x: px(0.),
            current: None,
            indicators: true,
            empty_marks: true,
            wrap: false,
            notes: true,
            split: None,
            lanes: px(0.),
            tools: px(0.),
        };
        let split = inset_bounds(&style, body, 2..6, px(-60.));
        assert_eq!(split.left(), px(467.));
        assert_eq!(split.top(), px(20.));
        assert_eq!(split.size.height, px(80.));
        assert_eq!(split.intersect(&body).size.height, px(60.));
        style.split = Some(0.25);
        let wide = inset_bounds(&style, body, 2..6, px(-60.));
        assert_eq!(wide.left(), px(267.25));
        assert_eq!(wide.right(), split.right());
        style.layout = Layout::Unified;
        let inline = inset_bounds(&style, body, 2..6, px(0.));
        assert_eq!(inline.left(), px(102.));
        assert_eq!(inline.right(), split.right());
        style.old_gutter = px(0.);
        assert_eq!(inset_bounds(&style, body, 2..6, px(0.)).left(), px(66.));
    }
}
