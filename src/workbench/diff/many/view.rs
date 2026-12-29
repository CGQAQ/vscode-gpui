//! How the list looks. The header of the file at the top stays in sight
//! while its lines scroll.
use super::*;
use crate::{
    document,
    theme::Marks as _,
    workbench::{
        locale::{NativeMenu, say},
        parts::{ByKey, holds_presses},
        source_control::{
            staging::{Act, acts_on},
            stash_tab,
        },
    },
};
use gpui::{AnyElement, ClickEvent, Role, Stateful, point, size};
use std::collections::BTreeMap;

const CHEVRON_RIGHT: char = '\u{eab6}';
const CHEVRON_DOWN: char = '\u{eab4}';
const COLLAPSE_ALL: char = '\u{eac5}';
const EXPAND_ALL: char = '\u{eb95}';
const OPEN: char = '\u{ea94}';
const STAGE: char = '\u{ea60}';
const UNSTAGE: char = '\u{eacc}';
const DISCARD: char = '\u{eae2}';

const NOTICE: f32 = 24.;
/// Room for a file that was not read yet.
const GUESS: f32 = 500.;

/// The two looks of `multiDiffEditor.experimental.variant`.
#[derive(Clone, Copy)]
pub(in crate::workbench) struct Look {
    cards: bool,
    /// The header with the space above it.
    pub head: f32,
    left: f32,
    right: f32,
    /// Space below the lines.
    end: f32,
}

impl Look {
    fn new(cards: bool) -> Self {
        let (head, left, right, end) = match cards {
            true => (40., 9., 14., 0.),
            false => (32., 0., 0., 8.),
        };
        Self {
            cards,
            head,
            left,
            right,
            end,
        }
    }

    /// The space above the header of a card.
    fn gap(self) -> f32 {
        if self.cards { 4. } else { 0. }
    }

    /// Where the header is. It stays at the top while its file is in sight,
    /// until the next one pushes it away.
    pub fn header(self, y: f32, height: f32) -> f32 {
        let last = y + height - self.end - self.head;
        y.max(0.).min(last.max(y))
    }

    #[cfg(feature = "smoke")]
    pub fn sides(self, width: f32) -> (f32, f32) {
        (self.left, width - self.right)
    }

    /// The width of the border around the lines.
    fn edge(self) -> f32 {
        if self.cards { 1. } else { 0. }
    }

    /// The part of the width that the lines don't have.
    fn beside(self) -> f32 {
        self.left + self.right + 2. * self.edge()
    }

    fn height(self, file: &File) -> f32 {
        if file.collapsed.get() {
            return self.head;
        }
        self.head + file.body_height() + self.edge() + self.end
    }
}

impl File {
    fn body_height(&self) -> f32 {
        match &self.body {
            Body::Unknown => self.height.get().unwrap_or(GUESS),
            Body::Binary => 100.,
            Body::Failed(_) => 60.,
            Body::Text(_) => self.height.get().unwrap_or(GUESS),
        }
    }
}

/// The lines of a file in this frame.
struct Drawn {
    lines: Lines,
    /// Space for a notice above the lines, and what the settings add there.
    before: f32,
    /// Space below them.
    after: f32,
}

impl Workbench {
    pub(in crate::workbench) fn multi_diff_look(&self) -> Look {
        Look::new(self.settings.get(VARIANT, "") != "noCards")
    }

    /// Lay out the lines of a file and give it its height.
    fn draw_change(
        &self,
        page: &Page,
        ix: usize,
        look: Look,
        cx: &mut Context<Self>,
    ) -> Option<Drawn> {
        let list = &page.list;
        let file = &list.files[ix];
        if file.collapsed.get() {
            return None;
        }
        self.load_change(page, file, cx);
        let diff = file.text()?;
        let state = &diff.state;
        let uri = file.entry.uri();
        let (path, language) = self.comparison_language(uri);
        let options = self.diff_options(uri);
        let options = options.compact(&self.settings, path.as_deref(), language);
        let font = self.compared_font(uri, cx);
        let grown = state.set_look(diff.fitting(options), font);
        let tall = options.tall;
        let width = f32::from(list.track.view.get().size.width);
        state.width.set(px(width - look.beside()));
        state.split.set(file.split.get());
        diff.note_find(cx);
        state.steady.replace(list.steady.clone());
        state.settle();
        diff.compare_again(cx);
        if state.sync_moves() {
            let row = state.cursor_row();
            file.row.set(row.map(|row| (row, state.layout())));
        }
        state.sync_regions();
        if let Some(height) = state.viewer_height() {
            file.height.set(Some(height));
            list.track.resize(ix, look.height(file));
            return None;
        }
        let model = state.model();
        // An editor stays when its text is the same as the original again.
        if model.changes.is_empty() && !diff.is_live() {
            file.height.set(Some(NOTICE + 6.));
            list.track.resize(ix, look.height(file));
            return None;
        }
        let layout = state.layout();
        if let Some((row, from)) = file.row.get() {
            let row = row.min(model.rows(from).saturating_sub(1));
            file.row
                .set(Some((model.translate(row, from, layout), layout)));
        }
        let gutter = self.gutter(diff, &page.id.to_string(), uri, cx);
        let mut style = state.style(&model, self.zen_option("hideLineNumbers"), cx);
        state.open.set(self.takes_text(page, diff));
        if let Some(line) = diff.right.as_ref().and_then(|right| right.moved(cx)) {
            // The commands go on from the cursor.
            let line = line.min(model.new.len().saturating_sub(1));
            let row = model.modified_row(line, layout);
            file.row.set(row.map(|row| (row, layout)));
        }
        let active = list.active.get() == Some(file.id);
        let row = file.row.get().filter(|_| active).map(|(row, _)| row);
        style.current = row.filter(|&row| model.changes.iter().any(|h| h.start(layout) == row));
        let notice = model.limited || model.too_large || model.simplified || model.timed_out;
        let space = options.space.map(|space| (space.top, space.bottom));
        let (above, after) = space.unwrap_or_default();
        let before = above + if notice { NOTICE } else { 0. };
        if let Some(ratio) = grown {
            // The same line stays at the top.
            let place = list.track.place();
            let inside = place.down - f64::from(before);
            if place.file == ix && inside > 0. {
                let down = inside * f64::from(ratio) + f64::from(before);
                list.track.set_place(Top { file: ix, down });
            }
            if let Some(right) = &diff.right {
                right.follow_list();
            }
        }
        let lenses = diff.lenses(Some(self), cx);
        state.lenses.replace(lenses.clone());
        let right = diff.right.as_deref();
        let leads = right.is_some_and(Right::leads);
        let between = (vec![], diff.reviews(self, tall, cx));
        if let Some(next) = state.next_rows(between, right, &style, cx) {
            let next = Rc::new(next);
            let last = state.rows.replace(next.clone());
            let place = list.track.place();
            let inside = place.down - f64::from(before);
            if place.file == ix && inside > 0. && file.height.get().is_some() && !leads {
                let first = (inside / f64::from(tall)) as usize;
                let rest = inside - first as f64 * f64::from(tall);
                let first = last.anchor(&next, first.min(last.len().saturating_sub(1)));
                list.track.set_place(Top {
                    file: ix,
                    down: first as f64 * f64::from(tall) + rest + f64::from(before),
                });
            }
        }
        let rows = state.rows.borrow().clone();
        file.height
            .set(Some(before + rows.len() as f32 * tall + after));
        list.track.resize(ix, look.height(file));
        if let Some((row, from)) = state.goal.take() {
            list.goal.take();
            let at = rows.target(&rows, row, from);
            self.reveal_row(list, ix, before + at as f32 * tall, tall, look);
        }
        diff.fit_right(&rows, &style, cx);
        let revert = diff.reverts() && options.reverts(layout);
        self.color_listed(diff, cx);
        state.strips.borrow_mut().clear();
        let front = self.active_multi_diff().map(|front| front.id) == Some(page.id);
        let paint = diff.paint(self, active && front && list.in_text(), cx);
        Some(Drawn {
            lines: Lines {
                state: state.clone(),
                rows,
                model,
                style,
                version: diff.version,
                paint: Some(Rc::new(paint)),
                lenses,
                revert,
                gutter,
                actionable: false,
                live: diff.is_live(),
                owner: cx.weak_entity(),
            },
            before,
            after,
        })
    }

    fn reveal_row(&self, list: &List, ix: usize, y: f32, height: f32, look: Look) {
        let [from, height, head] = [look.head + y, height, look.head].map(f64::from);
        list.track.reveal(ix, from, height, head);
    }

    /// Go where a command wants to be, if the file is read already.
    fn reach_goal(
        &self,
        list: &List,
        ix: usize,
        goal: Goal,
        drawn: Option<&Drawn>,
        look: Look,
        cx: &mut Context<Self>,
    ) {
        let file = &list.files[ix];
        let waits = matches!(file.body, Body::Unknown) && !file.collapsed.get();
        if waits || goal == Goal::Header {
            // Only files in sight are read.
            list.track.set_place(Top { file: ix, down: 0. });
            if !waits {
                list.goal.set(None);
            }
            return;
        }
        list.goal.set(None);
        let viewer = file.text().and_then(|diff| diff.state.viewer_place());
        if let Some((line, _)) = viewer {
            let tall = file.text().map_or(0., |diff| diff.state.tall());
            return self.reveal_row(list, ix, line as f32 * tall, tall, look);
        }
        let Some(Drawn { lines, before, .. }) = drawn else {
            return self.reveal_row(list, ix, 0., file.body_height(), look);
        };
        let (model, layout) = (&lines.model, lines.style.layout);
        let right = file.text().and_then(|diff| diff.right.clone());
        // An editor can have the text of the original.
        let last = model.changes.len().saturating_sub(1);
        let change = match goal {
            Goal::Last => last,
            Goal::Change(ix) => ix.min(last),
            _ => 0,
        };
        let (mut first, mut count) = model.changes.get(change).map_or((0, 1), |change| {
            let start = change.start(layout);
            (start, change.end(layout) - start)
        });
        let mut line = match goal {
            Goal::Line(line) => Some(line),
            _ => None,
        };
        if goal == Goal::Cursor {
            let state = &lines.state;
            state.select.bring_across();
            let side = state.side.get();
            let mut at = state.cursors[side.index()].get().unwrap_or_default();
            if let Some(right) = right.as_ref().filter(|_| side == Side::New) {
                at.line = right.cursor_line(cx);
            }
            // A removed line has a row of its own.
            let row = match side {
                Side::Old => model.original_row(at.line, layout),
                Side::New => None,
            };
            line = Some(state.twin_of(side, at.line));
            if let Some(row) = row.filter(|&row| model.change_at(row, layout).is_some()) {
                line = None;
                (first, count) = (row, 1);
            }
        }
        if let Some(line) = line {
            let line = line.min(model.new.len().saturating_sub(1));
            let hidden = {
                let mut regions = lines.state.regions.borrow_mut();
                regions::reveal(&mut regions.list, [line; 2])
            };
            if hidden {
                // The line has its row in the next frame.
                lines
                    .state
                    .goal
                    .set(model.modified_row(line, layout).map(|row| (row, layout)));
            }
            (first, count) = (model.modified_row(line, layout).unwrap_or(0), 1);
        } else if goal != Goal::Cursor {
            lines.state.current.set(change);
        }
        if let Some(right) = right.filter(|_| goal != Goal::Cursor) {
            let start = model.changes.get(change);
            let start = start.map_or(0, |change| change.ranges().1.start);
            right.go_to(line.unwrap_or(start), cx);
            right.moved(cx);
        }
        file.row.set(Some((first, layout)));
        let from = lines.rows.display(first);
        let to = lines.rows.display(first + count - 1) + 1;
        let tall = lines.style.tall;
        let y = before + from as f32 * tall;
        self.reveal_row(list, ix, y, (to - from) as f32 * tall, look);
    }

    pub(in crate::workbench) fn multi_diff_view(
        &self,
        page: &Page,
        group: usize,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        self.watch_multi_diff(page, cx);
        self.share_split(page, group);
        let colors = theme::palette(cx);
        let list = &page.list;
        let track = &list.track;
        let look = self.multi_diff_look();
        let choices = self.file_choices(cx);
        if choices.view != list.mode {
            // Another window made this choice, or it has another profile now.
            let app = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = app.update(cx, |app, cx| app.arrange_files(cx));
            });
        }
        if track.view.get().size.width <= px(0.) {
            // The next frame knows better.
            let beside = match choices.hidden {
                true => 0.,
                false => choices.width(width),
            };
            let area = size(px((width - beside).max(300.)), px(600.));
            track
                .view
                .set(gpui::Bounds::new(point(px(0.), px(0.)), area));
        }
        track.set_heights(list.files.iter().map(|file| look.height(file)).collect());
        let mut drawn = BTreeMap::new();
        if let Some((id, goal)) = list.goal.get() {
            match list.position(id) {
                Some(ix) => {
                    let lines = self.draw_change(page, ix, look, cx);
                    self.reach_goal(list, ix, goal, lines.as_ref(), look, cx);
                    drawn.insert(ix, lines);
                }
                None => list.goal.set(None),
            }
        }
        // A file can be shorter than it was thought to be, so that others
        // come into sight.
        loop {
            track.settle();
            let shown = track.shown();
            let Some((ix, _)) = shown.iter().find(|(ix, _)| !drawn.contains_key(ix)) else {
                break;
            };
            drawn.insert(*ix, self.draw_change(page, *ix, look, cx));
        }
        let again = drawn.values().flatten().any(Drawn::waits);
        let back = theme::named_color(cx, "multiDiffEditor.background", colors.editor);
        let live = list.live();
        let right = live.and_then(|diff| diff.right.clone());
        let was_parked = right.as_ref().map(|right| right.parked.replace(true));
        let files = track
            .shown()
            .into_iter()
            .map(|(ix, y)| {
                let lines = drawn.remove(&ix).flatten();
                self.change_card(page, ix, y as f32, lines, look, cx)
            })
            .collect::<Vec<_>>();
        let parked = right.as_ref().filter(|right| right.parked.get());
        if parked.is_none()
            && was_parked == Some(true)
            && let Some(right) = &right
        {
            right.follow_list();
        }
        let parked = parked.and_then(|_| {
            // The keyboard needs an editor in the window, even out of sight.
            let diff = live?;
            let state = &diff.state;
            let style = state.style(&state.model(), false, cx);
            let layer = diff.right_layer(self, true, &style, cx)?;
            let edge = look.edge();
            let place = div()
                .absolute()
                .top(px(-4. * style.tall))
                .h(px(2. * style.tall));
            let place = place.left(px(look.left + edge));
            Some(place.right(px(look.right + edge)).child(layer))
        });
        let empty = files.is_empty();
        let body = div()
            .id(("many-files", page.id))
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .track_focus(&page.focus)
            .on_key_down(cx.listener(Self::multi_diff_key))
            .on_scroll(cx.listener({
                let id = page.id;
                move |app, event: &gpui::ScrollEvent, _, cx| {
                    if let Some(page) = app.multi_diff(id) {
                        page.list.wheel(event);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }))
            .children(files)
            .children(parked)
            .when(empty, |body| {
                body.child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(colors.dim))
                        .child(say("No Changed Files")),
                )
            })
            .vertical_scrollbar(&Bar(track.clone()))
            .child(self.measure_multi_diff(page, again, cx));
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(back.unwrap_or(colors.editor)))
            .child(self.multi_diff_bar(page, cx))
            .child(self.beside_contents(page, body, width, cx))
    }

    /// All files have the line between their sides at the same place, unless
    /// the user wants to move it in each one.
    fn share_split(&self, page: &Page, group: usize) {
        let group = self.groups.id(group);
        page.list.group.set(group);
        if self.syncs_splits() {
            let split = self.splits.get((group, true));
            for file in &page.list.files {
                file.split.set(split);
            }
        }
    }

    /// Learn the size of the list, which decides what is in sight.
    fn measure_multi_diff(
        &self,
        page: &Page,
        again: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let (track, steady) = (page.list.track.clone(), page.list.steady.clone());
        let beside = self.multi_diff_look().beside();
        steady.hold(self.resizing.is_some());
        let owner = cx.weak_entity();
        gpui::canvas(
            move |bounds, w, _| {
                let last = track.view.replace(bounds).size;
                let widths = [last, bounds.size].map(|size| f32::from(size.width) - beside);
                steady.measure(widths, w.viewport_size(), std::time::Instant::now());
                if last != bounds.size || again {
                    w.on_next_frame(move |_, cx| {
                        let _ = owner.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .size_full()
    }

    /// What is above the list: how much changed, and what all files follow.
    fn multi_diff_bar(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let count = page.list.files.len();
        let collapsed = page.list.all_collapsed();
        let tool = |id: &'static str, title: &'static str, glyph, cx: &mut Context<Self>| {
            let page = page.id;
            let run = cx.listener(move |app: &mut Self, _: &ClickEvent, w, cx| {
                app.multi_diff_command(id, Some(page), w, cx);
            });
            let tool = toolbar::button((id, page as usize), title, glyph, 22., colors);
            tool.on_click(run).by_key(self, cx)
        };
        let (fold, title, glyph) = match collapsed {
            true => (commands::EXPAND_ALL, "Expand All Diffs", EXPAND_ALL),
            false => (commands::COLLAPSE_ALL, "Collapse All Diffs", COLLAPSE_ALL),
        };
        let synced = self.syncs_splits();
        let options = page.list.chosen().map(|diff| {
            let options = diff.state.options.get();
            (diff.version, options, diff.narrow(), diff.keeps_column())
        });
        let name = format!("many-{}", page.id);
        let tools = self.tool_row(name, "Multi Diff Editor", cx, |cx| {
            super::super::row()
                .flex_shrink_0()
                .gap(px(6.))
                .when(page.is_stash(), |bar| {
                    bar.children(stash_tab::BUTTONS.map(|(id, title, glyph)| {
                        let page = page.id;
                        let run = cx.listener(move |app: &mut Self, _: &ClickEvent, w, cx| {
                            app.stash_tab_command(id, Some(page), w, cx);
                        });
                        let tool = toolbar::button((id, page as usize), title, glyph, 22., colors);
                        tool.on_click(run).by_key(self, cx)
                    }))
                })
                .child(tool(
                    commands::PREVIOUS,
                    "Go to Previous Change",
                    toolbar::PREVIOUS,
                    cx,
                ))
                .child(tool(commands::NEXT, "Go to Next Change", toolbar::NEXT, cx))
                .child(tool(fold, title, glyph, cx))
                .when_some(options, |bar, (version, options, narrow, kept)| {
                    let ignored = options.rules.ignore_trim_whitespace;
                    let id = super::super::commands::WHITESPACE;
                    bar.child(
                        toolbar::button(
                            (id, page.id as usize),
                            "Show Leading/Trailing Whitespace Differences",
                            toolbar::WHITESPACE,
                            22.,
                            colors,
                        )
                        .when(!ignored, |tool| {
                            tool.bg(gpui::rgba(colors.accent << 8 | 0x40))
                        })
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.comparison_command(id, Some(version), w, cx);
                        }))
                        .by_key(self, cx),
                    )
                    .child(
                        toolbar::button(
                            ("many-more", page.id as usize),
                            "Diff View",
                            toolbar::MORE,
                            22.,
                            colors,
                        )
                        .on_click(cx.listener(move |app, _, w, cx| {
                            let menu = toolbar::menu(NativeMenu::new(), options, narrow, kept);
                            let menu = match options.side_by_side {
                                true => menu.menu_with_check(
                                    "Resize All Diffs Together",
                                    synced,
                                    Box::new(crate::workbench::Cmd(super::super::commands::SYNC)),
                                ),
                                false => menu,
                            };
                            app.open_menu("many-more", menu, w, cx);
                        }))
                        .by_key(self, cx),
                    )
                })
                .child(self.contents_buttons(page, cx))
        });
        super::super::row()
            .h(px(30.))
            .flex_shrink_0()
            .pl(px(12.))
            .pr(px(6.))
            .gap(px(6.))
            .border_b_1()
            .border_color(rgb(colors.border))
            .text_size(px(12.))
            .text_color(rgb(colors.dim))
            .child(match count {
                1 => "1 changed file".to_owned(),
                _ => format!("{count} changed files"),
            })
            .child(div().flex_1())
            .child(tools)
    }

    fn change_card(
        &self,
        page: &Page,
        ix: usize,
        y: f32,
        drawn: Option<Drawn>,
        look: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = theme::palette(cx);
        let list = &page.list;
        let file = &list.files[ix];
        let room = f32::from(list.track.view.get().size.height);
        let height = look.height(file);
        let (top, end) = (y.max(0.), (y + height).min(room));
        let collapsed = file.collapsed.get();
        let active = list.active.get() == Some(file.id);
        let line = theme::named_color(cx, "widget.border", colors.editor)
            .or_else(|| theme::named_color(cx, "editorWidget.border", colors.editor));
        let line = if active {
            theme::named_color(cx, "focusBorder", colors.editor).unwrap_or(colors.accent)
        } else {
            line.unwrap_or(colors.border)
        };
        let head = look.header(y, height);
        let stuck = head > y;
        let card = look.cards.then(|| {
            // A long file has a frame only a little beyond what is in sight.
            let from = (y + look.gap()).max(-20.) - top;
            let to = (y + height).min(room + 20.) - top;
            div()
                .absolute()
                .left(px(look.left))
                .right(px(look.right))
                .top(px(from))
                .h(px(to - from))
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(line))
        });
        let (id, page_id) = (file.id, page.id);
        let press = cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
            app.press_change(page_id, id, event, w, cx);
        });
        div()
            .id(("many-file", id as usize))
            .group("many-file")
            .absolute()
            .left_0()
            .right_0()
            .top(px(top))
            .h(px((end - top).max(0.)))
            .overflow_hidden()
            .on_any_mouse_down(press)
            .when(!collapsed, |s| {
                let place = (y, top, end, head + look.head);
                let body = self.change_body(page, file, drawn, place, look, cx);
                s.child(body)
            })
            .children(card)
            .child(
                self.change_header(page, file, stuck, line, look, cx)
                    .top(px(head - top)),
            )
            .into_any_element()
    }

    /// The part of a file below its header that is in sight.
    fn change_body(
        &self,
        page: &Page,
        file: &File,
        drawn: Option<Drawn>,
        (y, top, end, below): (f32, f32, f32, f32),
        look: Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let start = y + look.head;
        let body = div()
            .absolute()
            .left(px(look.left + look.edge()))
            .right(px(look.right + look.edge()))
            .top(px(start - top))
            .bg(rgb(colors.editor))
            .text_color(rgb(colors.editor_text));
        let note = |text: String| {
            super::super::row()
                .h(px(NOTICE + 6.))
                .px(px(12.))
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
                .child(text)
        };
        let Some(Drawn {
            lines,
            before,
            after,
        }) = drawn
        else {
            let height = file.body_height();
            let body = body.h(px(height)).overflow_hidden();
            return match &file.body {
                Body::Unknown => body.child(note(say("Loading...").into())),
                Body::Failed(why) => body.child(note(why.clone())),
                Body::Binary => body.child(self.binary_change(page, file, cx)),
                Body::Text(diff) if diff.state.viewer_height().is_some() => {
                    // The header of the file covers the first lines.
                    let view = (top + look.head - start).max(0.)..(end - start).max(0.);
                    let here = page.list.active.get() == Some(file.id);
                    body.children(diff.viewer_in_list(file.id as usize, here, view, self, cx))
                }
                Body::Text(diff) => {
                    let model = diff.state.model();
                    let version = diff.version;
                    body.child(if model.whitespace {
                        holds_presses(note(
                            "Only leading or trailing whitespace is different.".into(),
                        ))
                        .child(
                            toolbar::link(
                                ("many-whitespace", file.id as usize),
                                "Show Whitespace Differences",
                                colors,
                            )
                            .on_click(cx.listener(move |app, _, w, cx| {
                                let id = super::super::commands::WHITESPACE;
                                app.comparison_command(id, Some(version), w, cx);
                            }))
                            .by_key(self, cx),
                        )
                    } else {
                        note(match file.entry.kind() {
                            Kind::Renamed => "The file has a new name and the same text.".into(),
                            _ => "The text is the same.".into(),
                        })
                    })
                }
            };
        };
        let (first_y, tall) = (start + before, lines.style.tall);
        let count = lines.rows.len();
        let row = |y: f32| ((y - first_y) / tall).max(0.);
        let from = (row(top) as usize).min(count);
        let to = (row(end).ceil() as usize).min(count).max(from);
        let view = page.list.track.view.get();
        let corner = point(px(look.left + look.edge()), px(first_y));
        let whole = super::super::clip(row(top), (end - first_y) / tall, count);
        lines.state.sight.set((!whole.is_empty()).then(|| {
            let shown = lines.rows.source(whole);
            Viewport {
                layout: lines.style.layout,
                first: shown.start,
                end: shown.end,
            }
        }));
        lines.state.origin.set(view.origin + corner);
        lines.state.select.frame.set(view);
        let tracks = file.text().map(|diff| diff.track_drag(cx));
        let letters = lines.state.letters();
        let style = lines.style;
        let widths = style.text_widths(lines.state.width.get());
        let mut wrapper = (style.wrap).then(|| Wrapper::new(letters.clone(), widths, cx));
        let is_read = self.reading.asked();
        let shown = (from..to)
            .map(|index| lines.element(index, wrapper.as_mut(), is_read, cx))
            .collect::<Vec<_>>();
        let notice = file.text().filter(|_| before > 0.).and_then(|diff| {
            let model = &lines.model;
            let notice = diff.notice(model, colors, file.id as usize, Some(self), cx);
            notice.map(holds_presses)
        });
        let group = (page.list.group.get(), true);
        let sash = file.text().and_then(|diff| {
            let sash = self.compared_sash(diff, &style, group, cx)?;
            Some(sash.top(px(before)).h(px(count as f32 * tall)))
        });
        let state = &lines.state;
        let first = first_y.max(below);
        let height = (first_y + count as f32 * tall).min(end) - first;
        let live = file.text().filter(|diff| diff.is_live() && height >= 1.);
        let live = live.and_then(|diff| {
            let track = page.list.track.clone();
            state.outer.replace(Some(Outer {
                down: f64::from(first - first_y),
                scroll: Rc::new(move |by| track.scroll(by)),
            }));
            diff.right.as_ref()?.parked.set(false);
            let layer = diff.right_layer(self, true, &style, cx)?;
            let controls = hiding::layer(state, &lines.rows, style, cx);
            let place = div().absolute().left_0().w_full();
            let place = place.top(px(first - start)).h(px(height));
            let wheel = self.list_wheel(page.id, cx);
            Some(place.child(wheel).child(layer).child(controls))
        });
        // Over the part of the file that is in sight.
        let tab = page.id.to_string();
        let buttons = file.text().filter(|_| height > 50.).map(|diff| {
            let buttons = diff.button_layer(self, (&tab, file.entry.uri()), cx);
            let place = div().absolute().left_0().w_full();
            place.top(px(first - start)).h(px(height)).children(buttons)
        });
        let finder = file.text().filter(|_| height >= 1.).and_then(|diff| {
            let widget = diff.find_widget(self, cx)?;
            Some(widget.top(px(first - start)).h(px(height)))
        });
        let reviews = file.text().filter(|_| height >= 1.).map(|diff| {
            let down = Some(px(first - first_y));
            let place = div().absolute().left_0().w_full();
            let place = place.top(px(first - start)).h(px(height));
            place.children(diff.review_layers(self, &lines.rows, (style, down), cx))
        });
        let said = file.text().and_then(|diff| said::layer(self, diff, cx));
        let moved = moves::layer(state, &lines.model, &lines.rows, style, false);
        let moved = moved.map(|layer| layer.top(px(before)).h(px(count as f32 * tall)));
        let behind = lines.paint.as_ref().map(Paint::behind);
        let bottom = before + count as f32 * tall;
        let above = style.gap(px(before)).map(|gap| gap.top_0());
        let below = style.gap(px(after)).map(|gap| gap.top(px(bottom)));
        body.h(px(bottom + after))
            .children(above.into_iter().chain(below))
            .children(behind)
            .when_some(notice, |body, notice| {
                body.child(notice.h(px(NOTICE)).overflow_hidden())
            })
            .child(
                div()
                    .absolute()
                    .left_0()
                    .w_full()
                    .top(px(before + from as f32 * tall))
                    .font(letters.font)
                    .text_size(letters.size)
                    .line_height(px(tall))
                    .children(shown),
            )
            .children(file.text().map(|diff| diff.listen(cx)))
            .children(live)
            .children(said)
            .children(moved)
            .children(reviews)
            .children(buttons)
            .children(sash)
            .children(tracks)
            .children(finder)
            .on_children_prepainted({
                let (state, owner) = (lines.state.clone(), cx.weak_entity());
                move |_, w, _| {
                    if DiffEditor::bring_across(&state, &style) {
                        let owner = owner.clone();
                        w.on_next_frame(move |_, cx| {
                            let _ = owner.update(cx, |_, cx| cx.notify());
                        });
                    }
                }
            })
    }

    /// The wheel scrolls the list, also over an editor.
    fn list_wheel(&self, id: u64, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        gpui::canvas(
            |area, w, _| w.insert_hitbox(area, gpui::HitboxBehavior::Normal),
            move |_, hitbox, w, _| {
                w.on_mouse_event(move |event: &gpui::ScrollEvent, phase, w, cx| {
                    if !phase.capture() || !hitbox.should_handle_scroll(w) {
                        return;
                    }
                    let _ = owner.update(cx, |app, cx| {
                        if let Some(page) = app.multi_diff(id) {
                            page.list.wheel(event);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn binary_change(&self, page: &Page, file: &File, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let entry = file.entry.clone();
        // Git's versions can only be compared as pictures or in pages.
        let opens = match page.git {
            Some(_) => super::super::commands::place(entry.uri()).is_some_and(|path| {
                self.compares_images(&path) || self.page_editors(&path).binary.is_some()
            }),
            None => entry.original.is_some() && entry.modified.is_some(),
        };
        let (page, id) = (page.id, file.id);
        div()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .text_color(rgb(colors.dim))
            .child(say("Binary file changed"))
            .when(opens, |s| {
                let open = super::super::row()
                    .id(("many-pair", id as usize))
                    .named(Role::Button, "Open Diff")
                    .h(px(24.))
                    .px(px(12.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .filled(colors)
                    .hover(move |s| s.bg(rgb(colors.button_hover)))
                    .child(say("Open Diff"))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.open_change_diff(page, id, w, cx);
                    }));
                let open = self.in_header_as(format!("many-pair-{page}-{id}"), open, cx);
                s.child(holds_presses(div()).child(open))
            })
    }

    fn change_header(
        &self,
        page: &Page,
        file: &File,
        stuck: bool,
        line: u32,
        look: Look,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let entry = &file.entry;
        let kind = entry.kind();
        let collapsed = file.collapsed.get();
        let active = page.list.active.get() == Some(file.id);
        let color =
            |name: &str, on: u32, other: u32| theme::named_color(cx, name, on).unwrap_or(other);
        let (back, hover) = if look.cards {
            let back = color(
                "sideBarSectionHeader.background",
                colors.editor,
                colors.chrome,
            );
            let focus = color("list.focusBackground", back, back);
            let hover = color("toolbar.hoverBackground", back, colors.hover);
            (if active { focus } else { back }, hover)
        } else {
            let back = color("multiDiffEditor.background", colors.editor, colors.editor);
            let chosen = color("list.inactiveSelectionBackground", back, colors.selected);
            let hover = color("list.hoverBackground", back, colors.hover);
            (if active { chosen } else { back }, hover)
        };
        let mark = (kind != Kind::Modified).then(|| (kind.letter().0, kind.tint(cx)));
        let (path, folder) = self.change_label(entry.uri());
        let icon = document::language(&path);
        let icon = self.file_icons.file(&path, icon, cx);
        let old = (kind == Kind::Renamed)
            .then(|| self.change_label(entry.original.as_deref().unwrap_or("")));
        let label = |path: &Path, folder: &str, gone: bool| {
            super::super::row()
                .min_w_0()
                .gap(px(6.))
                .overflow_hidden()
                .child(
                    div()
                        .flex_shrink_0()
                        .when(gone, |s| s.line_through())
                        .child(document::name(path)),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(rgb(colors.dim))
                        .child(folder.to_owned()),
                )
        };
        let counts = file.text().map(|diff| diff.state.model());
        let counts = counts.filter(|model| !model.changes.is_empty());
        let removed = theme::named(cx, "gitDecoration.deletedResourceForeground", colors.editor);
        let (page_id, id) = (page.id, file.id);
        let height = look.head - if stuck { 0. } else { look.gap() };
        let glyph = if collapsed {
            CHEVRON_RIGHT
        } else {
            CHEVRON_DOWN
        };
        let fold = if collapsed { "Expand" } else { "Collapse" };
        // Versions of a commit open without a file on the disk.
        let opens = entry.opens().is_some() || page.git.is_some() && entry.modified.is_some();
        let quiet = move |button: Stateful<Div>| {
            button.when(!active, |s| {
                s.invisible().group_hover("many-file", |s| s.visible())
            })
        };
        let acts = page.git.as_ref().and_then(|git| Some((git, git.group()?)));
        let acts = acts.into_iter().flat_map(|(git, group)| {
            let file = super::super::commands::place(entry.uri());
            let act = move |act: &'static Act| Some((git.clone(), file.clone()?, *act));
            acts_on(group).iter().filter_map(act)
        });
        // The arrow keys and Tab come to the buttons of the active file.
        let keys = self.row_buttons("many-file", active.then_some(&page.focus), &file.id);
        let unfold = toolbar::button(("many-fold", id as usize), fold, glyph, 22., colors);
        let unfold = unfold.on_click(cx.listener(move |app, _, _, cx| {
            cx.stop_propagation();
            app.fold_change(page_id, id, cx);
        }));
        let unfold = self.in_row("fold", unfold, cx);
        let tools = self.file_tools((page_id, id), entry.uri(), cx);
        let acts = acts.map(|(git, file, act)| {
            let glyph = match act {
                Act::Stage => STAGE,
                Act::Unstage => UNSTAGE,
                Act::Discard => DISCARD,
            };
            let name = ("many-act", 4 * id as usize + act as usize);
            let button = quiet(toolbar::button(name, act.title(), glyph, 22., colors));
            let button = button.on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.act_on_listed(&git, file.clone(), act, w, cx);
            }));
            self.in_row(format!("act-{}", act as usize), button, cx)
        });
        let acts = acts.collect::<Vec<_>>();
        let open = opens.then(|| {
            let name = ("many-open", id as usize);
            let button = quiet(toolbar::button(name, "Open File", OPEN, 22., colors));
            let button = button.on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.open_listed_file(page_id, id, w, cx);
            }));
            self.in_row("open", button, cx)
        });
        let header = super::super::row()
            .id(("many-header", id as usize))
            .absolute()
            .left(px(look.left))
            .right(px(look.right))
            .h(px(height))
            .when(!stuck, |s| s.mt(px(look.gap())))
            .pl(px(6.))
            .pr(px(8.))
            .gap(px(6.))
            .cursor_pointer()
            .bg(rgb(back))
            .text_color(rgb(colors.text))
            .when(!active, |s| {
                s.hover(move |s| match colors.outline {
                    0 => s.bg(rgb(hover)),
                    _ => s.hovered(colors),
                })
            })
            .when(look.cards, |s| {
                s.border_1()
                    .border_color(rgb(line))
                    .when(!collapsed, |s| s.border_b_0())
                    .when(!stuck, |s| {
                        if collapsed {
                            s.rounded(px(6.))
                        } else {
                            s.rounded_t(px(6.))
                        }
                    })
            })
            .when(!look.cards, |s| {
                s.border_b_1().border_color(theme::line(cx, "panel.border"))
            })
            .when(stuck, |s| s.border_b_1())
            .map(|s| match colors.outline {
                0 => s.when(stuck, |s| s.shadow_md()),
                _ => s.when(active && !look.cards, |s| s.outlined(colors)),
            })
            .on_click(cx.listener(move |app, _, _, cx| app.fold_change(page_id, id, cx)))
            .child(unfold)
            .child(icon)
            .child(
                label(&path, &folder, kind == Kind::Deleted)
                    .id(("many-name", id as usize))
                    .when(opens, |s| {
                        s.hover(|s| s.underline())
                            .tooltip(|w, cx| Tooltip::new("Open File").build(w, cx))
                            .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
                            .on_click(cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.open_listed_file(page_id, id, w, cx);
                            }))
                    }),
            )
            .children(old.map(|(path, folder)| label(&path, &folder, true)))
            .when_some(mark, |s, (letter, tint)| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .w(px(16.))
                        .text_center()
                        .text_size(px(12.))
                        .text_color(rgb(tint))
                        .child(letter),
                )
            })
            .when_some(counts, |s, model| {
                let count = |sign: char, count: usize, color: u32| {
                    div()
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .text_color(rgb(color))
                        .child(format!("{sign}{count}"))
                };
                s.child(count('+', model.added, colors.added)).child(count(
                    '−',
                    model.removed,
                    removed,
                ))
            })
            .child(div().flex_1())
            .children(tools)
            .children(acts)
            .children(open);
        keys.close(header, cx)
    }

    /// The path of a side for its icon, and its folder in the workspace.
    pub(in crate::workbench) fn change_label(&self, uri: &str) -> (PathBuf, String) {
        let Some(path) = super::super::commands::place(uri) else {
            let path = PathBuf::from(path_of(uri));
            let folder = path.parent().map(|folder| folder.to_string_lossy());
            let folder = folder.unwrap_or_default().into_owned();
            return (path, folder);
        };
        let folder = path.parent();
        let folder = folder.map(|folder| self.workspace.project.label(folder));
        let folder = folder.unwrap_or_default();
        (path, folder)
    }
}

impl Drawn {
    /// Whether something in it needs another frame.
    fn waits(&self) -> bool {
        self.lines.state.goal.get().is_some()
    }
}

impl List {
    /// How far a line scrolls.
    pub(super) fn tall(&self) -> f32 {
        let usual = Options::FIXED.tall;
        self.chosen().map_or(usual, |diff| diff.state.tall())
    }

    fn wheel(&self, event: &gpui::ScrollEvent) {
        let delta = event.delta.pixel_delta(px(self.tall()));
        if delta.x.abs() <= delta.y.abs() {
            return self.track.scroll(f64::from(-f32::from(delta.y)));
        }
        let file = self.track.at(event.position.y);
        let Some(diff) = file.and_then(|ix| self.files[ix].text()) else {
            return;
        };
        // The next frame keeps it between the ends of the longest line.
        let x = diff.state.horizontal.get() - delta.x;
        diff.state.horizontal.set(x.max(px(0.)));
    }

    pub fn file_of(&self, version: u64) -> Option<&File> {
        let shows = |file: &&File| file.text().is_some_and(|diff| diff.version == version);
        self.files.iter().find(shows)
    }

    /// The comparisons that the user sees.
    pub fn on_screen(&self) -> impl Iterator<Item = &DiffEditor> {
        let shown = self.track.shown().into_iter();
        shown.filter_map(|(ix, _)| self.files.get(ix)?.text())
    }

    /// The comparison for commands that need one.
    pub fn chosen(&self) -> Option<&DiffEditor> {
        let active = self.active().and_then(File::text);
        active.or_else(|| {
            let shown = self.track.shown();
            let mut files = shown.iter().filter_map(|(ix, _)| self.files.get(*ix));
            files.find_map(File::text)
        })
    }
}
