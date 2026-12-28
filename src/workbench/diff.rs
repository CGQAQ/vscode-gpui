//! Read-only snapshots. One virtualized list keeps the two panes aligned,
//! including insertions and deletions that have no row in the other file.
mod advanced;
mod behind;
pub(super) mod buttons;
pub(super) mod cell;
pub(super) mod colors;
pub(super) mod commands;
mod covered;
pub(super) mod editors;
pub(super) mod extras;
#[cfg(test)]
mod fixtures;
mod glide;
mod gutter;
mod hiding;
mod hints;
mod inks;
mod inline;
mod insets;
pub(super) mod kept;
pub(super) mod kept_pair;
mod legacy;
mod lenses;
mod line;
mod lines;
pub(super) mod many;
mod model;
mod moves;
pub(super) mod options;
mod over;
pub(super) mod overview;
mod partial;
mod plain;
#[cfg(feature = "smoke")]
pub(super) mod probe;
mod regions;
mod revert;
mod reviews;
pub(super) mod right;
mod room;
mod rows;
mod said;
pub(super) mod sash;
mod select;
mod steady;
pub(super) use select::COPY;
pub(super) mod sides;
mod sticky;
mod strips;
mod tests_beside;
mod toolbar;
pub(super) mod viewer;
pub(super) use advanced::{Hunk, Mark, Spot};
pub(super) use model::{LINE_LIMIT, Rules};
pub(super) use partial::Selection;
use std::{path::Path, sync::Arc};

use super::{
    Workbench,
    brackets::still::Still,
    icons, notebook,
    view::{
        roles::{Spoken as _, words},
        viewport::clip,
    },
};
use crate::document::Pos;
use crate::theme::{self, Palette};
use crate::workbench::locale::Tooltip;
use gpui::{
    Context, Div, Font, Pixels, Point, Role, ScrollStrategy, UniformListScrollHandle, div,
    prelude::*, px, rgb, svg, uniform_list,
};
use gpui_kit::component::{ActiveTheme, scroll::ScrollableElement};
use inks::{Ink, Inks};
use line::{Paint, Style, Wrapper};
use lines::Lines;
use model::{Layout, Model, Side, Source};
use options::Options;
use regions::Region;
use right::Right;
use rows::Rows;
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
    time::Instant,
};

pub(super) fn line_changes(before: String, after: String) -> Vec<[usize; 4]> {
    Model::new(before, after).line_changes()
}

/// The changed lines of two texts and what differs in them. Whitespace counts.
pub(super) fn hunks(before: &[&str], after: &[&str], advanced: bool) -> Vec<Hunk> {
    if advanced {
        advanced::compare(before, after, false, 0, false).hunks
    } else {
        legacy::compare(before, after, false, 0).hunks
    }
}

/// Compute matches off the UI thread, before attaching GPUI scroll state.
pub(super) struct Prepared(Model);

impl Prepared {
    pub(super) fn new(before: String, after: String) -> Self {
        Self(Model::new(before, after))
    }

    /// Compare like the settings of the file want it.
    pub(super) fn with(before: String, after: String, rules: Rules) -> Self {
        let source = |text| Arc::new(Source::new(text));
        Self(Model::with(source(before), source(after), rules))
    }

    pub(super) fn line_changes(&self) -> Vec<[usize; 4]> {
        self.0.line_changes()
    }

    pub(super) fn selection(self, change: usize) -> Option<Selection> {
        Selection::whole(Arc::new(self.0), change)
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
    pub merge_labels: Option<(String, String)>,
    pub history: Option<Rc<super::local_history::Shown>>,
    /// The file that could not be saved, because it has other changes.
    pub conflict: Option<std::path::PathBuf>,
    pub partial: Option<super::source_control::PartialReview>,
    /// Git took parts of the file before somebody typed here. Now it takes
    /// them from the text in the editor.
    pub unsaved: bool,
    /// The cells of notebooks, in place of the text of their files.
    pub cells: Option<Box<notebook::compare::Cells>>,
    /// Whether the user wants the text instead.
    pub as_text: bool,
    /// The text of an extension until it has its editor in here.
    pub lent: RefCell<Option<Box<crate::host::VirtualDocument>>>,
    /// What the extension host knows the sides by, if it has the same texts.
    known: [Option<crate::host::ComparedText>; 2],
    /// What discussions call the sides, once the host has told it. It stays
    /// when the comparison gets another version.
    subjects: [Option<std::path::PathBuf>; 2],
    texts: Option<Box<sides::Texts>>,
    /// The editor for the modified text, if it is an open file.
    right: Option<Rc<Right>>,
    /// The texts are not read yet.
    waiting: Option<kept::Waiting>,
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
    /// The same for a file in a list, which scrolls its rows itself.
    sight: Cell<Option<Viewport>>,
    rows: RefCell<Rc<Rows>>,
    old: Arc<Source>,
    new: Arc<Source>,
    // The same texts can be compared again with other rules.
    model: RefCell<Arc<Model>>,
    // The rules of a comparison that is not done yet.
    wanted: Cell<Option<Rules>>,
    options: Cell<Options>,
    /// The letters of the code, whose size is one of the options.
    font: RefCell<Font>,
    regions: RefCell<Regions>,
    selected: Cell<Option<usize>>,
    scroll: UniformListScrollHandle,
    // The row to scroll to, by the comparison and not by the list.
    goal: Cell<Option<(usize, Layout)>>,
    glide: glide::Glide,
    // False before the first frame.
    measured: Cell<bool>,
    // The file could not be opened inside of the comparison.
    stuck: [Cell<bool>; 2],
    // How far the editor inside went to the right.
    reach: Cell<Pixels>,
    origin: Cell<Point<Pixels>>,
    width: Cell<Pixels>,
    /// The part of the width that the original has, if the user chose it.
    split: Cell<Option<f32>>,
    steady: RefCell<Rc<steady::Steady>>,
    /// The options that decide about the columns.
    decided: Cell<Option<(bool, bool, f32)>>,
    /// There is one column for now, although there is space for two.
    kept: Cell<bool>,
    horizontal: Cell<Pixels>,
    /// Whether extensions have pictures beside the numbers.
    icons: Cell<bool>,
    /// Whether discussions have icons there.
    talks: Cell<bool>,
    current: Cell<usize>,
    side: Cell<Side>,
    height: Cell<Pixels>,
    /// The empty rows after the last line.
    after: Cell<usize>,
    /// Where the cursor is in each text, also for the comparison that follows.
    cursors: [Cell<Option<Pos>>; 2],
    colors: [RefCell<colors::Colors>; 2],
    brackets: [RefCell<Option<Rc<Still>>>; 2],
    /// The texts on the screen, from the last frame.
    strips: RefCell<Vec<strips::Strip>>,
    viewer: viewer::Viewer,
    lenses: RefCell<lenses::Lenses>,
    hints: [RefCell<hints::Hints>; 2],
    /// Empty rows above the first line, for the widget of Find.
    find_rows: Cell<usize>,
    /// The first line moves down for them, but the text stays.
    find_keeps: Cell<bool>,
    /// The room for buttons of extensions beside the text in one column.
    tools: Cell<Pixels>,
    select: select::Selecting,
    moving: moves::Moving,
    /// Somebody can type in the modified side, though it is not an editor yet.
    open: Cell<bool>,
    outer: RefCell<Option<Outer>>,
}

/// The place of a comparison that scrolls with a list of files.
struct Outer {
    /// How much of its lines is above the editor.
    down: f64,
    /// Scrolls the list.
    scroll: Rc<dyn Fn(f64)>,
}

#[derive(Clone, Default)]
struct Regions {
    list: Vec<Region>,
    of: Option<(Arc<Model>, options::Hide)>,
}

/// What a comparison in a tab gets from the workbench.
pub(super) struct Place<'a> {
    pub options: Options,
    pub hide_line_numbers: bool,
    pub width: f32,
    pub insets: &'a super::insets::Insets,
    pub tab: u64,
    /// The group of the tab.
    pub group: u64,
    /// Whether the user works here.
    pub focused: bool,
    pub workbench: &'a Workbench,
}

impl State {
    fn model(&self) -> Arc<Model> {
        self.model.borrow().clone()
    }

    fn layout(&self) -> Layout {
        if !self.kept.get() && self.options.get().split(self.width.get().into()) {
            Layout::Split
        } else {
            Layout::Unified
        }
    }

    fn navigate(&self, next: bool) {
        self.leave_move();
        let model = self.model();
        let count = model.changes.len();
        if count == 0 {
            return;
        }
        let index = (self.current.get() + if next { 1 } else { count - 1 }) % count;
        self.current.set(index);
        self.selected.set(None);
        self.horizontal.set(px(0.));
        self.scroll_to(
            model.changes[index].start(self.layout()),
            ScrollStrategy::Center,
        );
    }

    /// Show another comparison of the same texts at the same place.
    fn replace(&self, next: Arc<Model>) {
        self.moving.forget();
        let last = self.model.replace(next.clone());
        self.selected.set(None);
        let line = last.changes.get(self.current.get()).map(|h| h.ranges().1);
        let current = line.map_or(0, |line| {
            let ends = |h: &model::Change| h.ranges().1.end;
            let end = next.changes.partition_point(|h| ends(h) < line.start);
            end.min(next.changes.len().saturating_sub(1))
        });
        self.current.set(current);
    }

    /// Bring the hidden regions in line with the comparison and its options.
    fn sync_regions(&self) {
        let mut regions = self.regions.borrow_mut();
        if self.model.borrow().compared.is_some() {
            return;
        }
        let Some(hide) = self.options.get().hide else {
            *regions = Regions::default();
            return;
        };
        regions.sync(&self.model(), hide);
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
        let model = Arc::new(model);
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
            conflict: None,
            partial: None,
            unsaved: false,
            cells: None,
            as_text: false,
            lent: Default::default(),
            known: [None, None],
            subjects: [None, None],
            texts: None,
            right: None,
            waiting: None,
            state: Rc::new(State {
                viewport: Cell::new(None),
                sight: Cell::new(None),
                rows: RefCell::new(Rc::new(Rows::plain(model.clone(), Layout::Split))),
                old: model.old.clone(),
                new: model.new.clone(),
                model: RefCell::new(model),
                wanted: Cell::new(None),
                options: Cell::new(Options::FIXED),
                font: RefCell::new(gpui::font(".SystemUIFont")),
                regions: Default::default(),
                selected: Cell::new(None),
                scroll,
                goal: Cell::new(None),
                glide: Default::default(),
                measured: Cell::new(false),
                stuck: Default::default(),
                reach: Cell::new(px(0.)),
                origin: Default::default(),
                width: Cell::new(px(800.)),
                split: Cell::new(None),
                steady: Default::default(),
                decided: Cell::new(None),
                kept: Cell::new(false),
                horizontal: Cell::new(px(0.)),
                icons: Cell::new(false),
                talks: Cell::new(false),
                current: Cell::new(0),
                side: Cell::new(Side::New),
                height: Cell::new(px(0.)),
                after: Default::default(),
                cursors: Default::default(),
                colors: Default::default(),
                brackets: Default::default(),
                hints: Default::default(),
                strips: Default::default(),
                viewer: Default::default(),
                lenses: Default::default(),
                find_rows: Default::default(),
                find_keeps: Default::default(),
                tools: Default::default(),
                select: Default::default(),
                moving: Default::default(),
                open: Cell::new(false),
                outer: Default::default(),
            }),
        }
    }

    pub(super) fn shows(&self, uri: &str) -> bool {
        self.original == uri || self.modified == uri
    }

    /// Whether the automatic layout has one column at this width.
    fn narrow(&self) -> bool {
        f32::from(self.state.width.get()) <= self.state.options.get().breakpoint
    }

    /// Whether it has one column only until it gets another width.
    pub(super) fn keeps_column(&self) -> bool {
        self.state.kept.get()
    }

    #[cfg(feature = "smoke")]
    pub(super) fn columns(&self) -> usize {
        match self.state.layout() {
            Layout::Split => 2,
            Layout::Unified => 1,
        }
    }

    /// Git actions need the exact text, so they come and go with the changes.
    pub(super) fn enable_partial(&mut self, review: Option<super::source_control::PartialReview>) {
        self.partial = review;
        self.unsaved = false;
    }

    /// Whether Git can take parts of the changes.
    pub(super) fn has_parts(&self) -> bool {
        self.partial.is_some() || self.unsaved
    }

    pub(super) fn local_document(&self) -> Option<&str> {
        crate::address::file(&self.modified)?;
        (!revert::is_share(&self.modified)).then_some(self.state.new.text.as_str())
    }

    pub(super) fn both_texts(&self) -> (&str, &str) {
        (&self.state.old.text, &self.state.new.text)
    }

    pub(super) fn viewport(&self) -> Option<Viewport> {
        self.state.viewport.get()
    }

    pub(super) fn modified_range(&self, view: Viewport) -> Option<Range<Pos>> {
        self.state
            .model()
            .modified_range(view.first..view.end, view.layout)
    }

    #[cfg(feature = "smoke")]
    pub(super) fn new_text(&self) -> &str {
        &self.state.new.text
    }

    pub(super) fn reveal(&self, start: Pos, end: Pos, kind: u8) {
        self.reveal_in(true, start, end, kind);
    }

    pub(super) fn navigate(&self, next: bool) {
        self.state.navigate(next);
    }

    /// A comparison inside another view.
    pub(super) fn render(&self, hide_line_numbers: bool, cx: &mut Context<Workbench>) -> Div {
        let family = cx.theme().mono_font_family.clone();
        self.state.font.replace(gpui::font(family));
        self.show(hide_line_numbers, None, None, cx)
    }

    pub(super) fn render_in_tab(&self, place: Place, cx: &mut Context<Workbench>) -> Div {
        if let Some(page) = self.waiting_page(cx) {
            return page;
        }
        self.show(place.hide_line_numbers, Some(place), None, cx)
    }

    fn show(
        &self,
        hide_line_numbers: bool,
        place: Option<Place>,
        cell: Option<Paint>,
        cx: &mut Context<Workbench>,
    ) -> Div {
        let colors = theme::palette(cx);
        let state = &self.state;
        let right = self.right.as_ref().filter(|_| place.is_some());
        if let Some(right) = right {
            if state.glides() {
                right.follow_list();
            }
            right.settle(state, cx);
        }
        if let Some(place) = &place {
            let font = place.workbench.compared_font(&self.modified, cx);
            if state.set_look(self.fitting(place.options), font).is_some()
                && let Some(right) = right
            {
                right.follow_list();
            }
            state
                .split
                .set(place.workbench.splits.get((place.group, false)));
            if !state.measured.get() && place.width > 0. {
                state.width.set(px(place.width));
            }
            self.note_find(cx);
            let held = place.workbench.resizing.is_some();
            state.steady.borrow().hold(held);
            state.settle();
            self.compare_again(cx);
        }
        self.follow_editor(cx);
        state.sync_moves();
        state.sync_regions();
        let options = state.options.get();
        let model = state.model();
        let layout = state.layout();
        if state.rows.borrow().layout() != layout {
            // A paired replacement becomes two different actions in unified mode.
            state.selected.set(None);
        }
        state.strips.borrow_mut().clear();
        let in_cell = cell.is_some();
        let paint = cell.or_else(|| {
            let place = place.as_ref()?;
            Some(self.paint(place.workbench, place.focused, cx))
        });
        let paint = paint.map(Rc::new);
        let behind = paint.as_ref().filter(|_| !in_cell).map(Paint::behind);
        // The place outlives the text while someone types.
        let key = Rc::as_ptr(&state.scroll.0) as usize;
        let gutter = place.as_ref().map(|place| {
            let tab = format!("diff:{}", place.tab);
            place.workbench.gutter(self, &tab, "", cx)
        });
        let mut style = state.style(&model, hide_line_numbers, cx);
        if in_cell {
            style.current = None;
            // Cells hardly ever end with a line break.
            style.notes = model.ends_differ();
        }
        let app = place.as_ref().map(|place| place.workbench);
        let mut area = div()
            .flex()
            .flex_col()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(colors.editor));
        area = if in_cell {
            area.flex_shrink_0().min_h(px(style.tall))
        } else {
            area.flex_1()
                .min_h_0()
                .children(self.history_bar(colors, key, app, cx))
                .children(self.conflict_bar(colors, key, app, cx))
                .child(
                    self.header(&model, style, key, app, cx)
                        .pr(state.room().beside),
                )
        };
        let actionable = self.has_parts() && model.actionable();
        if actionable {
            area = area.child(self.partial_bar(colors, key, app, cx));
        }
        area = area.children(self.notice(&model, colors, key, app, cx));
        if let Some(place) = &place
            && let Some(viewer) = self.viewer_in_tab(key, place.focused, place.workbench, cx)
        {
            return area.child(viewer);
        }
        if model.rows(layout) == 0 && right.is_none() {
            return area;
        }
        let revert = place.is_some() && self.reverts() && options.reverts(layout);
        let pan = Rc::clone(state);
        let letters = state.letters();
        let lenses = self.lenses(place.as_ref().map(|place| place.workbench), cx);
        state.lenses.replace(lenses.clone());
        let (rows, overlay) = self.inset_rows(place.as_ref(), style, cx);
        let (count, lines) = (rows.len(), rows.end());
        let after = state.rows_after(&style);
        state.after.set(after);
        let wheel = (place.as_ref()).map(|place| place.workbench.diff_wheel(&self.modified));
        let smooth = wheel.is_some_and(|wheel| wheel.is_smooth(cx));
        state.set_out(smooth, count + after);
        let glides = state.step();
        if let Some(right) = right.filter(|_| glides) {
            right.follow_list();
        }
        let text = place.as_ref().and_then(|place| {
            self.fit_right(&rows, &style, cx);
            self.right_layer(place.workbench, false, &style, cx)
        });
        let sticky =
            (place.as_ref()).and_then(|place| self.sticky_numbers(place.workbench, style, cx));
        let controls = right.map(|_| hiding::layer(state, &rows, style, cx));
        let tests = (right.zip(place.as_ref())).and_then(|(right, place)| {
            tests_beside::layer(place.workbench, state, &rows, right, style, cx)
        });
        let said = place
            .as_ref()
            .and_then(|place| said::layer(place.workbench, self, cx));
        let reviews = (place.as_ref())
            .map(|place| self.review_layers(place.workbench, &rows, (style, None), cx));
        let moved = moves::layer(state, &model, &rows, style, true);
        let widths = style.text_widths(state.width.get());
        let mut list = uniform_list(("diff-lines", key), count + after, {
            let letters = letters.clone();
            let lines = Lines {
                state: Rc::clone(state),
                rows: rows.clone(),
                model,
                style,
                version: self.version,
                paint,
                lenses,
                revert,
                gutter: gutter.unwrap_or_default(),
                actionable,
                live: right.is_some(),
                owner: cx.weak_entity(),
            };
            move |range, w, cx| {
                let is_read = w.is_a11y_active();
                let mut wrapper = style
                    .wrap
                    .then(|| Wrapper::new(letters.clone(), widths, cx));
                range
                    .map(|index| lines.element(index, wrapper.as_mut(), is_read, cx))
                    .collect()
            }
        })
        .track_scroll(&state.scroll)
        .flex_1()
        .min_h_0()
        .w_full()
        .font(letters.font)
        .text_color(rgb(colors.editor_text))
        .text_size(letters.size)
        .line_height(px(style.tall))
        .on_scroll(cx.listener(move |_, event: &gpui::ScrollEvent, _, cx| {
            let delta = event.delta.pixel_delta(px(style.tall));
            if delta.x.abs() > delta.y.abs() {
                let x = (pan.horizontal.get() - delta.x).clamp(px(0.), style.max_x(&pan));
                pan.horizontal.set(x);
                cx.stop_propagation();
                cx.notify();
            }
        }));
        list.style().restrict_scroll_to_axis = Some(true);
        let resize = Rc::clone(state);
        let version = self.version;
        let owner = cx.weak_entity();
        let body = div()
            .id(("diff-body", key))
            .named(Role::List, words(["Comparison", &*self.title]))
            .aria_size_of_set(lines)
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .map(|body| match in_cell {
                true => body.h(cell::height(count, style.tall)),
                false => body.flex_1(),
            })
            .when(place.is_some(), |body| {
                body.child(self.listen(cx)).child(self.track_drag(cx))
            })
            .children(behind)
            .child(list)
            .children(text)
            .children(sticky)
            .children(controls)
            .children(tests)
            .children(said)
            .children(moved)
            .children(reviews.into_iter().flatten())
            .children(overlay)
            .children(place.as_ref().and_then(|place| {
                let group = (place.group, false);
                (place.workbench).compared_sash(self, &style, group, cx)
            }))
            .children((place.iter()).flat_map(|place| {
                let tab = format!("diff:{}", place.tab);
                self.button_layer(place.workbench, (&tab, ""), cx)
            }))
            .children(
                place
                    .as_ref()
                    .and_then(|place| self.find_widget(place.workbench, cx)),
            );
        let overview = (place.is_some()).then(|| self.overview(&rows, count + after));
        let body = match options.space.filter(|_| !in_cell) {
            Some(_) => (state.framed(body, overview, style, key, cx)).into_any_element(),
            None => body.vertical_scrollbar(&state.scroll).into_any_element(),
        };
        let (tab, room) = (place.is_some(), state.room());
        let body = div()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .when(!in_cell, |body| body.flex_1())
            .when(tab, |body| {
                // A click chooses the side, like the focus of an editor.
                body.on_any_mouse_down(cx.listener(move |app, event, w, cx| {
                    if !w.default_prevented() {
                        app.comparison_pressed(version, event, w, cx);
                    }
                }))
            })
            .child(body);
        area.child(body)
            .on_children_prepainted(move |bounds, window, _| {
                // Measure the list body after the header and optional preview notice.
                let body = room.inside(*bounds.last().unwrap());
                resize.origin.set(body.origin);
                let size = body.size;
                let width = size.width;
                resize.height.set(size.height);
                resize.select.frame.set(body);
                let top = -resize.scroll.0.borrow().base_handle.offset().y / px(style.tall);
                resize
                    .viewport
                    .set((width > px(0.) && size.height > px(0.)).then(|| {
                        let shown = clip(top, top + size.height / px(style.tall), count);
                        let first = if shown.is_empty() {
                            (top as usize).min(count - 1)
                        } else {
                            shown.start
                        };
                        let shown = rows.source(first..shown.end.max(first + 1));
                        Viewport {
                            layout,
                            first: shown.start,
                            end: shown.end,
                        }
                    }));
                let measured = resize.measured.replace(true);
                let grown = !in_cell && resize.rows_after(&style) != after;
                if DiffEditor::bring_across(&resize, &style) || grown || glides {
                    let owner = owner.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    });
                }
                let last = resize.width.replace(width);
                if measured {
                    let widths = [last, width].map(f32::from);
                    let steady = resize.steady.borrow();
                    steady.measure(widths, window.viewport_size(), Instant::now());
                }
                if width == last {
                    return;
                }
                if tab {
                    resize.settle();
                }
                // The next frame finds the same lines in the new rows.
                let changed = resize.layout() != layout || style.wrap;
                let x = resize.horizontal.get().min(style.max_x(&resize));
                if x != resize.horizontal.replace(x) || changed {
                    let owner = owner.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    });
                }
            })
    }

    /// Compare the same texts again after a setting changed.
    fn compare_again(&self, cx: &mut Context<Workbench>) {
        let state = &self.state;
        let rules = state.options.get().rules;
        if state.model.borrow().rules == rules {
            state.wanted.set(None);
            return;
        }
        if state.wanted.replace(Some(rules)) == Some(rules) {
            return;
        }
        let (old, new) = (state.old.clone(), state.new.clone());
        let version = self.version;
        let model = cx.background_spawn(async move { Model::with(old, new, rules) });
        cx.spawn(async move |this, cx| {
            let model = model.await;
            let _ = this.update(cx, |app, cx| {
                // The tab can show another comparison by now, or want other rules.
                if let Some(diff) = app.comparison(version)
                    && diff.state.wanted.get() == Some(rules)
                {
                    diff.state.wanted.set(None);
                    diff.state.replace(Arc::new(model));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn row() -> Div {
    div().flex().flex_row().items_center()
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
