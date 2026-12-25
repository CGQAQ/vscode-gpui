//! Discussions below the lines of a text in a comparison that has no editor:
//! of the original, and of a modified text that nobody can change. An editor
//! with the modified text has them itself.
use super::{rows::Item, *};
use crate::{
    host::review_comments::Key,
    workbench::{
        Document, EditorState, Tab,
        view::{
            comment_gutter::{WIDTH, markers},
            comment_threads_view::notes_height,
        },
    },
};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Entity, EntityId, Window, canvas, point,
    size,
};

/// How many rows a discussion takes below a line of a side.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Review {
    pub side: Side,
    pub line: usize,
    pub key: Key,
    pub rows: usize,
}

impl Review {
    /// The row of its line in the comparison.
    pub fn row(&self, model: &Model, layout: Layout) -> Option<usize> {
        match self.side {
            Side::Old => model.original_row(self.line, layout),
            Side::New => model.modified_row(self.line, layout),
        }
    }
}

impl DiffEditor {
    /// The sides that show discussions here, the one with the cursor first.
    /// In one column the original has no place for them, as in Code OSS.
    pub(in crate::workbench) fn reviewed(
        &self,
    ) -> impl Iterator<Item = (&Entity<EditorState>, &Path)> {
        let sides = self.reviewed_sides();
        sides.filter_map(|(side, doc)| {
            let name = self.subjects[side.index()].as_deref()?;
            Some((&doc.editor, name))
        })
    }

    fn reviewed_sides(&self) -> impl Iterator<Item = (Side, &Document)> {
        let chosen = self.state.side.get();
        let split = self.state.layout() == Layout::Split && self.cells.is_none();
        let sides = [chosen, chosen.other()].into_iter();
        let sides = sides.filter(move |side| split || *side == Side::New);
        sides.filter_map(|side| Some((side, self.text(side)?)))
    }

    /// The sides that have icons of discussions, also the one with an editor.
    fn marked_sides(&self) -> impl Iterator<Item = (Side, &Entity<EditorState>)> {
        let sides = self.reviewed_sides().map(|(side, doc)| (side, &doc.editor));
        let right = self.right.as_deref();
        sides.chain(right.map(|right| (Side::New, &right.editor)))
    }

    /// Whether there is something beside the numbers of these sides.
    pub(super) fn has_review_marks(&self, app: &Workbench, cx: &App) -> bool {
        let mut sides = self.marked_sides();
        sides.any(|(_, editor)| app.review_gutter_rows(editor, cx).is_some())
    }

    pub(super) fn reviews(&self, app: &Workbench, tall: f32, cx: &App) -> Vec<Review> {
        let mut reviews = vec![];
        for (side, doc) in self.reviewed_sides() {
            let open = app.open_reviews(&doc.editor, cx).into_iter();
            reviews.extend(open.map(|(line, height, thread)| Review {
                side,
                line,
                key: thread.key(),
                rows: (height / tall).ceil().max(3.) as usize,
            }));
        }
        reviews
    }

    /// The discussions and their icons. Place this over the lines. `down` is how
    /// much of the lines is above it, if that is not what has been scrolled.
    pub(super) fn review_layers(
        &self,
        app: &Workbench,
        rows: &Rc<Rows>,
        (style, down): (Style, Option<Pixels>),
        cx: &mut Context<Workbench>,
    ) -> Vec<AnyElement> {
        let marks = self.review_marks(app, rows, (style, down), cx);
        let widgets = self.review_layer(app, rows, (style, down), cx);
        marks.into_iter().chain(widgets).collect()
    }

    /// The open discussions in their rows.
    fn review_layer(
        &self,
        app: &Workbench,
        rows: &Rows,
        (style, down): (Style, Option<Pixels>),
        cx: &mut Context<Workbench>,
    ) -> Option<AnyElement> {
        let state = self.state.clone();
        let widgets = rows.reviews().into_iter().filter_map(|(review, rows)| {
            let thread = app.comments.thread(review.key)?;
            let editor = self.text(review.side)?.editor.entity_id();
            let scroll = app.comments.scroll.get(&review.key)?.clone();
            let widget = app.comment_widget(thread, (editor, false), cx);
            Some((review, rows, (scroll, thread.comments.len()), widget))
        });
        let widgets: Vec<_> = widgets.collect();
        if widgets.is_empty() {
            return None;
        }
        let owner = cx.weak_entity();
        let layer = canvas(
            move |area, w, cx| {
                let tall = px(style.tall);
                let top = area.top() - down.unwrap_or_else(|| px(state.down() as f32));
                let mut layers = vec![];
                let mut heights = vec![];
                for (review, rows, (scroll, count), widget) in widgets {
                    let (left, width) = style.text_area(review.side, &state);
                    let place = Bounds::new(
                        point(left, top + tall * rows.start as f32),
                        size(width, tall * rows.len() as f32),
                    );
                    if width <= px(0.) || !place.intersects(&area) {
                        continue;
                    }
                    let frame = div().w(width).h(place.size.height).overflow_hidden();
                    let mut layer = frame.child(widget).into_any_element();
                    w.with_content_mask(Some(ContentMask { bounds: area }), |w| {
                        let room = place.size.map(AvailableSpace::Definite);
                        layer.prepaint_as_root(place.origin, room, w, cx);
                    });
                    layers.push(layer);
                    let height = notes_height(&scroll, count);
                    heights.extend(height.map(|height| (review.key, height)));
                }
                if !heights.is_empty() {
                    // The window is being drawn, so there is room after it.
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |app, cx| app.measured_comments(heights, cx));
                    });
                }
                layers
            },
            |area, layers: Vec<AnyElement>, w, cx| {
                w.with_content_mask(Some(ContentMask { bounds: area }), |w| {
                    for mut layer in layers {
                        layer.paint(w, cx);
                    }
                });
            },
        );
        Some(layer.absolute().inset_0().size_full().into_any_element())
    }

    /// The icons of discussions, and a plus where one can begin.
    fn review_marks(
        &self,
        app: &Workbench,
        rows: &Rc<Rows>,
        (style, down): (Style, Option<Pixels>),
        cx: &mut Context<Workbench>,
    ) -> Option<AnyElement> {
        if style.gutter == px(0.) {
            return None;
        }
        let sides = self.marked_sides().filter_map(|(side, editor)| {
            let found = app.review_gutter_rows(editor, cx)?;
            Some((side, found, app.comment_mark(editor, cx)))
        });
        let sides: Vec<_> = sides.collect();
        if sides.is_empty() {
            return None;
        }
        let (state, rows) = (self.state.clone(), rows.clone());
        let layer = canvas(
            move |area: Bounds<Pixels>, w: &mut Window, cx: &mut App| {
                let tall = px(style.tall);
                let top = down.map_or_else(|| state.top(), |down| down / tall);
                let last = (top + area.size.height / tall).ceil() as usize;
                let sight = top as usize..last.min(rows.len());
                let mask = Some(ContentMask { bounds: area });
                let lanes = sides.into_iter().map(|(side, found, mark)| {
                    let lines = rows.lines_of(side, sight.clone());
                    let (before, wide) = state.mark_lanes();
                    let left = state.area(side).left() + style.beside_numbers(side) + before;
                    let lane = lane(mark.editor, side);
                    let mut lane = lane.w(wide).h(area.size.height);
                    let shown = lines.iter().map(|(line, _)| *line);
                    for (line, thread) in markers(shown, found) {
                        let at = lines.partition_point(|(other, _)| *other < line);
                        let row = lines[at].1 as f32 - top;
                        lane =
                            lane.child(mark.button(line, thread, tall, cx).top(tall * row).w(wide));
                    }
                    let mut lane = lane.into_any_element();
                    w.with_content_mask(mask, |w| {
                        let room = size(wide, area.size.height);
                        let room = room.map(AvailableSpace::Definite);
                        lane.prepaint_as_root(point(left, area.top()), room, w, cx);
                    });
                    lane
                });
                (mask, lanes.collect::<Vec<_>>())
            },
            |_, (mask, lanes), w, cx| {
                w.with_content_mask(mask, |w| {
                    for mut lane in lanes {
                        lane.paint(w, cx);
                    }
                });
            },
        );
        Some(layer.absolute().inset_0().size_full().into_any_element())
    }
}

fn lane(editor: EntityId, side: Side) -> gpui::Stateful<Div> {
    div()
        .id((
            "compared-reviews",
            editor.as_u64() * 2 + side.index() as u64,
        ))
        .relative()
        .overflow_hidden()
}

impl State {
    /// How much room pictures have beside the numbers, and after them the icons
    /// of discussions.
    pub(super) fn mark_lanes(&self) -> (Pixels, Pixels) {
        let wide = |has: &Cell<bool>, wide| if has.get() { wide } else { px(0.) };
        (
            wide(&self.icons, extras::ICONS),
            wide(&self.talks, px(WIDTH)),
        )
    }
}

impl Style {
    /// What is left of the icons beside the numbers of a side.
    fn beside_numbers(&self, side: Side) -> Pixels {
        match self.layout {
            Layout::Unified if side == Side::New => self.old_gutter,
            _ => px(0.),
        }
    }
}

impl Rows {
    /// The lines of a side whose first row is in this part of the list, with
    /// their rows.
    fn lines_of(&self, side: Side, list: Range<usize>) -> Vec<(usize, usize)> {
        let lines = list.filter_map(|index| {
            let Item::Line { row, part: 0 } = self.item(index) else {
                return None;
            };
            Some((self.line_in(side, row)?, index))
        });
        lines.collect()
    }
}

impl Workbench {
    /// Whether there are discussions about a side of a comparison, or some can
    /// begin there.
    pub(in crate::workbench) fn has_side_reviews(&self, version: u64, is_new: bool) -> bool {
        let found = self.comparison(version);
        let text = found.and_then(|diff| diff.subjects[usize::from(is_new)].as_deref());
        let data = &self.comments.data;
        text.is_some_and(|text| {
            let place = data.place(text);
            place.is_some_and(|(_, all)| all.iter().any(|one| !one.ranges.is_empty()))
                || data.threads.iter().any(|thread| thread.text() == text)
        })
    }

    /// Whether this is a side of a file in a list. There the wheel scrolls the
    /// list, also over a discussion.
    pub(in crate::workbench) fn is_side_in_list(&self, editor: EntityId) -> bool {
        let mut lists = self.tabs.iter().filter_map(|tab| match tab {
            Tab::Changes(page) => Some(&page.list),
            _ => None,
        });
        let is_side = |diff: &DiffEditor| {
            let mut sides = diff.marked_sides();
            sides.any(|(_, own)| own.entity_id() == editor)
        };
        lists.any(|list| list.on_screen().any(is_side))
    }

    /// Go to the side of a comparison whose text is in this editor.
    pub(in crate::workbench) fn enter_side(
        &mut self,
        editor: EntityId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let enter = |diff: &DiffEditor| {
            let mut sides = diff.marked_sides();
            let (side, _) = sides.find(|(_, own)| own.entity_id() == editor)?;
            diff.state.side.set(side);
            Some(diff.version)
        };
        let found = self.tabs.iter().find_map(|tab| match tab {
            Tab::Diff(diff, _) => enter(diff),
            Tab::Changes(page) => {
                let version = page.list.on_screen().find_map(enter)?;
                page.list.enter(version);
                Some(version)
            }
            _ => None,
        });
        if let Some(version) = found {
            self.focus_comparison(version, w, cx);
            if self.misses_editor() {
                // A file of a list got its editor with this visit.
                self.activate(self.front_index(), w, cx);
            }
            cx.notify();
        }
        found.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rows::Extra;

    /// The first line is the same, then three lines became one.
    fn rows(layout: Layout, extra: Extra) -> Rows {
        let model = Model::new("a\nx\ny\nz\nb\n".into(), "a\nu\nb\n".into());
        Rows::new(Arc::new(model), layout, extra, |_| 1)
    }

    fn review(side: Side, line: usize, handle: u64, rows: usize) -> Review {
        let key = (1, handle);
        Review {
            side,
            line,
            key,
            rows,
        }
    }

    #[test]
    fn both_sides_share_the_rows_below_a_line() {
        let extra = Extra {
            reviews: vec![
                review(Side::Old, 0, 1, 3),
                review(Side::Old, 0, 2, 4),
                review(Side::New, 0, 3, 5),
                review(Side::Old, 3, 4, 3),
            ],
            ..Default::default()
        };
        let rows = rows(Layout::Split, extra);
        let places: Vec<_> = { rows.reviews().into_iter() }
            .map(|(review, rows)| (review.key.1, rows))
            .collect();
        assert_eq!(places, [(1, 1..4), (2, 4..8), (3, 1..6), (4, 11..14)]);
        // Five lines, and as many rows as the higher ones need.
        assert_eq!(rows.len(), 5 + 7 + 3);
        assert_eq!(
            rows.lines_of(Side::Old, 0..11),
            [(0, 0), (1, 8), (2, 9), (3, 10)]
        );
        assert_eq!(rows.lines_of(Side::New, 0..9), [(0, 0), (1, 8)]);
        // An editor on top gets the same rows between its lines.
        assert_eq!(rows.above(), (vec![(1, 7), (2, 5)], 0));
    }

    #[test]
    fn hidden_lines_take_their_discussions_along() {
        let extra = Extra {
            hidden: vec![(0, 0..1)],
            reviews: vec![review(Side::Old, 0, 1, 3), review(Side::Old, 4, 2, 3)],
            ..Default::default()
        };
        let rows = rows(Layout::Split, extra);
        let keys: Vec<_> = { rows.reviews().into_iter() }
            .map(|(review, _)| review.key.1)
            .collect();
        assert_eq!(keys, [2]);
    }
}
