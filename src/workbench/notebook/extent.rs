//! A cell is as tall as its text. The page around it scrolls, and follows the
//! cursor through the text. Texts beside the page aren't laid out.
use super::*;
use gpui::{
    AnyElement, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, Style, px, relative,
};
use gpui_kit::component::input::RopeExt as _;
use std::rc::Rc;

/// Texts with more rows scroll in their cell. All rows of a cell are laid out
/// while one of them is on the page.
const MOST: usize = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Known {
    /// Where the text was in the last frame.
    area: Bounds<Pixels>,
    line: f32,
    /// Where long lines went on when it was laid out: the height of a line,
    /// the width and the column. Nothing if they didn't.
    laid: Option<Option<(f32, Pixels, Option<usize>)>>,
    /// In how many more frames to lay it out. The component takes a moment to
    /// follow another width.
    left: u8,
    /// Rows besides those of the lines, because long lines go on below. Less
    /// than none if lines are folded.
    more: isize,
    /// How much taller this made the cell since the page looked last.
    grew: f32,
    #[cfg(feature = "smoke")]
    drawn: bool,
}

/// How many frames that takes.
const FRAMES: u8 = 3;

/// What the last frame said about the text of a cell.
#[derive(Clone, Default)]
pub(super) struct Extent(Rc<std::cell::Cell<Known>>);

impl Extent {
    /// How many rows to give a text with this many lines.
    pub(super) fn rows(&self, lines: usize, least: usize) -> usize {
        let rows = lines.saturating_add_signed(self.0.get().more);
        rows.clamp(least, MOST)
    }

    /// Look how many rows the lines of a text need now.
    pub(super) fn measure(
        &self,
        editor: &Entity<EditorState>,
        (space, line, lines): (&scrolling::Space, f32, usize),
        motion: &scrolling::Motion,
        cx: &App,
    ) {
        let map = editor.read(cx).display_map();
        let after = space.rows(0., line, motion.is_wide(editor));
        let shown = map.display_row_count();
        // The rows of lenses are only known after a layout.
        let shown = match map.folded_ranges() {
            [] => shown.max(lines),
            _ => shown,
        };
        let more = (shown + after) as isize - lines as isize;
        let mut known = self.0.get();
        known.grew += (more - known.more) as f32 * line;
        known.more = more;
        self.0.set(known);
    }

    /// The cell has another editor now, which nobody laid out yet.
    pub(super) fn forget(&self) {
        let known = self.0.get();
        self.0.set(Known {
            laid: None,
            ..known
        });
    }
}

/// The text of a cell with everything around it.
pub(super) struct Area {
    extent: Extent,
    editor: Entity<EditorState>,
    space: scrolling::Space,
    line: f32,
    /// The lines of the text, and the rows between them.
    lines: usize,
    motion: scrolling::Motion,
    inside: AnyElement,
}

impl Area {
    pub(super) fn new(
        cell: &Cell,
        (space, line, lines): (scrolling::Space, f32, usize),
        motion: &scrolling::Motion,
        inside: impl IntoElement,
    ) -> Self {
        Self {
            extent: cell.extent.clone(),
            editor: cell.editor.clone(),
            space,
            line,
            lines,
            motion: motion.clone(),
            inside: inside.into_any_element(),
        }
    }
}

impl Element for Area {
    type RequestLayoutState = ();
    /// Whether anything is drawn.
    type PrepaintState = bool;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (w.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        let mut known = self.extent.0.get();
        (known.area, known.line) = (bounds, self.line);
        // The text with the keyboard has to be there for its keys. Where long
        // lines go on is only known after a layout.
        let wraps =
            (self.space.wraps()).then_some((self.line, bounds.size.width, self.space.column));
        if known.laid != Some(wraps) {
            known.laid = Some(wraps);
            known.left = if wraps.is_some() { FRAMES } else { 1 };
        }
        let shows = known.left > 0
            || bounds.intersects(&w.content_mask().bounds)
            || self.editor.focus_handle(cx).is_focused(w);
        if shows {
            known.left = known.left.saturating_sub(1);
            let size = bounds.size.map(AvailableSpace::Definite);
            self.inside.layout_as_root(size, w, cx);
            self.inside.prepaint_at(bounds.origin, w, cx);
        }
        #[cfg(feature = "smoke")]
        (known.drawn = shows);
        self.extent.0.set(known);
        let rows = (&self.space, self.line, self.lines);
        (self.extent).measure(&self.editor, rows, &self.motion, cx);
        shows
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        shows: &mut bool,
        w: &mut Window,
        cx: &mut App,
    ) {
        if *shows {
            self.inside.paint(w, cx);
        }
    }
}

/// A place in the text of a cell that the page has to show.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wanted {
    cell: u64,
    /// The cursor, if nothing else.
    at: Option<usize>,
    /// How to show it, with the numbers of `TextEditorRevealType`.
    kind: u8,
    /// How many rows below it have to be there too.
    below: usize,
    /// In how many more frames to look again. The cell can still grow.
    again: u8,
}

impl Wanted {
    fn new(cell: u64, at: Option<usize>, kind: u8) -> Self {
        Self {
            cell,
            at,
            kind,
            below: 0,
            again: 0,
        }
    }
}

/// Places that something wants to see, whichever notebook has the editor.
#[derive(Default)]
struct Asked(Vec<(gpui::EntityId, usize, u8)>);

impl gpui::Global for Asked {}

/// Show a place in the text of a cell in the next frame.
pub(in crate::workbench) fn ask(
    editor: &Entity<EditorState>,
    at: usize,
    kind: u8,
    cx: &mut gpui::App,
) {
    let list = &mut cx.default_global::<Asked>().0;
    list.retain(|(id, ..)| *id != editor.entity_id());
    // Nobody takes what is in a closed notebook.
    if list.len() > 20 {
        list.remove(0);
    }
    list.push((editor.entity_id(), at, kind));
}

#[derive(Default)]
pub(super) struct Follow {
    wanted: Option<Wanted>,
    /// The cell with the keyboard, its cursor and the version of its text.
    last: Option<(u64, usize, u64)>,
    pub lead: anchors::Lead,
}

impl Follow {
    /// The cell with a text that the page goes to.
    pub(super) fn cell(&self) -> Option<u64> {
        self.wanted.map(|wanted| wanted.cell)
    }
}

/// How far to move the page so that some rows are on it.
fn distance(view: (f32, f32), row: (f32, f32), kind: u8) -> f32 {
    let is_above = row.0 < view.0;
    let is_seen = !is_above && row.1 <= view.1;
    match kind {
        3 => view.0 - row.0,
        0 | 2 if is_seen => 0.,
        1 | 2 => (view.0 + view.1 - row.0 - row.1) / 2.,
        _ if is_above => view.0 - row.0,
        // The first of several rows matters most.
        _ => (view.1 - row.1).max(view.0 - row.0),
    }
}

impl Notebook {
    /// Show a place in the text of a cell, or its cursor.
    pub(super) fn show_text(&mut self, cell: u64, at: Option<usize>) {
        self.follow.wanted = Some(Wanted::new(cell, at, 2));
    }

    /// Show a place in the text of a cell, and what is in the rows below it.
    pub(in crate::workbench) fn show_rows(&mut self, cell: u64, at: usize, below: usize) {
        self.follow.wanted = Some(Wanted {
            below,
            again: FRAMES,
            ..Wanted::new(cell, Some(at), 0)
        });
    }

    /// Whether the cursor decides what the page shows.
    pub(super) fn follows_text(&self) -> bool {
        self.in_text && !self.asks()
    }

    /// After a frame: whether texts need another height than they had in it.
    /// The page keeps its place when cells above it grow. In the first cell of
    /// the page the text can be above it, too.
    pub(super) fn take_growth(&mut self) -> bool {
        let view = self.scroll.bounds();
        let first = self.scroll.top_item();
        let mut any = false;
        for (index, cell) in self.faces().enumerate() {
            let in_box = index == self.cells.len();
            if !in_box && !self.scroll.is_laid(index) {
                continue;
            }
            let mut known = cell.extent.0.get();
            any |= known.left > 0 || known.grew != 0.;
            if known.grew != 0. {
                if index == first && !in_box && known.area.bottom() <= view.top() {
                    self.scroll.grow(index, known.grew);
                }
                known.grew = 0.;
                cell.extent.0.set(known);
            }
        }
        any
    }

    /// Move the page to the cursor if it is somewhere else than in the last
    /// frame. Whether the page has to be drawn again.
    pub(super) fn follow_text(&mut self, cx: &mut App) -> bool {
        if cx.has_global::<Asked>() {
            let list = &mut cx.global_mut::<Asked>().0;
            list.retain(|(id, at, kind)| {
                let cell = (self.cells.iter()).find(|cell| cell.editor.entity_id() == *id);
                if let Some(cell) = cell {
                    self.follow.wanted = Some(Wanted::new(cell.handle, Some(*at), *kind));
                }
                cell.is_none()
            });
        }
        let cell = (self.cells.get(self.selection.focus)).filter(|cell| cell.shows_text());
        let cell = cell.filter(|_| self.follows_text());
        let now = cell.map(|cell| {
            let cursor = cell.editor.read(cx).cursor();
            (cell.handle, cursor, cell.doc.version)
        });
        if now != self.follow.last {
            self.follow.last = now;
            // An editor that comes back has its own place.
            if self.going.is_none() && self.follow.wanted.is_none() {
                self.follow.wanted = now.map(|(cell, ..)| Wanted::new(cell, None, 0));
            }
        }
        let Some(wanted) = self.follow.wanted.take() else {
            return false;
        };
        let index = (self.cells.iter()).position(|cell| cell.handle == wanted.cell);
        let Some(index) = index.filter(|index| !self.scroll.is_hidden(*index)) else {
            return false;
        };
        let cell = &self.cells[index];
        let known = cell.extent.0.get();
        let view = self.scroll.bounds();
        if !cell.shows_text() || view.size.height <= px(0.) {
            return false;
        }
        if !self.scroll.is_laid(index) || known.left > 0 {
            // It gets its rows first.
            self.follow.wanted = Some(wanted);
            return true;
        }
        let state = cell.editor.read(cx);
        let at = wanted.at.unwrap_or_else(|| state.cursor());
        let at = at.min(state.text().len());
        let line = state.text().offset_to_point(at).row;
        let hides = |cx: &App| {
            let map = cell.editor.read(cx).display_map();
            map.is_buffer_line_hidden(line)
        };
        if hides(cx) {
            let line = lsp_types::Position::new(line as u32, 0);
            (cell.editor).update(cx, |state, cx| state.unfold_at(line, cx));
            if !hides(cx) {
                // The cell gets its height first.
                self.follow.wanted = Some(wanted);
                return true;
            }
        }
        let state = cell.editor.read(cx);
        let row = scrolling::row(state, at);
        let top = f32::from(known.area.top()) + state.scroll_y_f64() as f32;
        let top = top + row as f32 * known.line;
        let view = (f32::from(view.top()), f32::from(view.bottom()));
        let end = top + (1 + wanted.below) as f32 * known.line;
        let by = distance(view, (top, end), wanted.kind);
        let now = self.scroll.offset();
        let y = (now.y + px(by)).clamp(-self.scroll.max_offset().y, px(0.));
        let looks = wanted.again > 0;
        if looks {
            self.follow.wanted = Some(Wanted {
                again: wanted.again - 1,
                ..wanted
            });
        }
        if (y - now.y).abs() < px(0.1) {
            return looks;
        }
        self.scroll.shift(index, y - now.y);
        self.go_on();
        true
    }
}

#[cfg(feature = "smoke")]
#[derive(Clone, Copy, Debug)]
pub(in crate::workbench) struct Rows {
    pub count: usize,
    pub height: f32,
    pub page: f32,
    /// The height of a row.
    pub line: f32,
    pub drawn: bool,
}

#[cfg(feature = "smoke")]
impl Notebook {
    /// The rows of a text, and the height of the page.
    pub(in crate::workbench) fn rows_on_page(&self, index: usize, cx: &App) -> Rows {
        let cell = &self.cells[index];
        let known = cell.extent.0.get();
        Rows {
            count: cell.extent.rows(cell.editor.read(cx).text().lines_len(), 1),
            height: known.area.size.height.into(),
            page: self.scroll.bounds().size.height.into(),
            line: known.line,
            drawn: known.drawn && self.scroll.is_laid(index),
        }
    }

    /// Where the page with the cells is in the window.
    pub(in crate::workbench) fn page_bounds(&self) -> Bounds<Pixels> {
        self.scroll.bounds()
    }

    /// The cell that the user is at.
    pub(in crate::workbench) fn cell_in_use(&self) -> usize {
        self.selection.focus
    }

    /// How far down on the page the row of the cursor starts.
    pub(in crate::workbench) fn cursor_on_page(&self, index: usize, cx: &App) -> f32 {
        let at = self.cells[index].editor.read(cx).cursor();
        self.place_on_page(index, at, cx)
    }

    pub(in crate::workbench) fn line_on_page(&self, index: usize, line: usize, cx: &App) -> f32 {
        let text = self.cells[index].editor.read(cx).text();
        self.place_on_page(index, text.line_start_offset(line), cx)
    }

    fn place_on_page(&self, index: usize, at: usize, cx: &App) -> f32 {
        let cell = &self.cells[index];
        let known = cell.extent.0.get();
        let row = scrolling::row(cell.editor.read(cx), at);
        f32::from(known.area.top() - self.scroll.bounds().top()) + row as f32 * known.line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_moves_only_for_rows_outside_of_it() {
        let view = (100., 500.);
        assert_eq!(distance(view, (100., 120.), 2), 0.);
        assert_eq!(distance(view, (480., 500.), 0), 0.);
        assert_eq!(distance(view, (90., 110.), 0), 10.);
        assert_eq!(distance(view, (490., 510.), 0), -10.);
        assert_eq!(distance(view, (890., 910.), 2), -600.);
        assert_eq!(distance(view, (-110., -90.), 2), 400.);
        // Several rows, and more than the page has room for.
        assert_eq!(distance(view, (300., 560.), 0), -60.);
        assert_eq!(distance(view, (300., 900.), 0), -200.);
        // Always in the middle, and always at the top.
        assert_eq!(distance(view, (100., 120.), 1), 190.);
        assert_eq!(distance(view, (480., 500.), 3), -380.);
    }

    #[test]
    fn a_text_has_all_its_rows_up_to_a_limit() {
        let extent = Extent::default();
        assert_eq!([extent.rows(1, 2), extent.rows(300, 2)], [2, 300]);
        extent.0.set(Known {
            more: 5,
            ..Default::default()
        });
        assert_eq!([extent.rows(1, 2), extent.rows(5000, 2)], [6, MOST]);
        // Some of its lines are folded.
        extent.0.set(Known {
            more: -5,
            ..Default::default()
        });
        assert_eq!([extent.rows(30, 2), extent.rows(6, 2)], [25, 2]);
    }
}
