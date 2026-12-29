//! The graph of commits below the changes.
use super::{
    find_row::{mark_color, marked},
    git_menus::OnRepository,
    *,
};
use crate::workbench::list_commands::List;
use crate::workbench::source_control::graph::{
    self, Changed, Drag, Place, RefKind, Row,
    lanes::{self, Color, HEIGHT, Kind, Lane, Node, Step, WIDTH},
};
use gpui::{Bounds, PathBuilder, Pixels, Point, StyledText, canvas, fill, point, rgba, size};
use menus::rows::{RowMenu, Tool, tools_in};
use std::f32::consts::FRAC_1_SQRT_2;

const HEADER: f32 = 25.;
/// Below this width some buttons are in the menu.
const ROOM: f32 = 265.;
/// Space before the first line of the graph.
const START: f32 = 2.;
/// The usual background of badges in dark and light themes.
const DARK: u32 = 0x616161ff;
const LIGHT: u32 = 0xccccccff;

/// Whether a button is about the remotes. They hide first without room.
fn remote(tool: &Tool) -> bool {
    tool.id.starts_with("git.")
}

fn color(color: Color, cx: &gpui::App) -> u32 {
    let ink = |key: &str, dark, light| theme::ink(cx, key, dark, light);
    match color {
        Color::Head => {
            let info = ink("editorInfo.foreground", 0x59a4f9ff, 0x0063d3ff);
            let blue = ink("charts.blue", info, info);
            ink("scmGraph.historyItemRefColor", blue, blue)
        }
        Color::Remote => {
            let purple = ink("charts.purple", 0xb180d7ff, 0x652d90ff);
            ink("scmGraph.historyItemRemoteRefColor", purple, purple)
        }
        Color::Base => ink("scmGraph.historyItemBaseRefColor", 0xea5c00ff, 0xea5c00ff),
        Color::Other(ix) => {
            let usual = [0xffb000ff, 0xdc267fff, 0x994f00ff, 0x40b0a6ff, 0xb66dffff];
            let usual = usual[usize::from(ix) % usual.len()];
            let key = format!("scmGraph.foreground{}", ix + 1);
            ink(&key, usual, usual)
        }
    }
}

/// A quarter of a circle, close enough at this size.
fn turn(
    path: &mut PathBuilder,
    from: Point<Pixels>,
    radius: f32,
    clockwise: bool,
    to: Point<Pixels>,
) {
    let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
    // The corner of the square that the quarter fills is its control point.
    let corner = if clockwise == (dx.signum() == dy.signum()) {
        point(to.x, from.y)
    } else {
        point(from.x, to.y)
    };
    // How far the ends of a cubic curve reach towards that corner.
    let reach = 4. / 3. * (FRAC_1_SQRT_2.recip() - 1.);
    debug_assert!((dx.abs() - radius).abs() < 0.1 && (dy.abs() - radius).abs() < 0.1);
    let toward = |end: Point<Pixels>| {
        point(
            end.x + (corner.x - end.x) * reach,
            end.y + (corner.y - end.y) * reach,
        )
    };
    path.cubic_bezier_to(to, toward(from), toward(to));
}

fn stroke(steps: &[Step], width: f32, origin: Point<Pixels>) -> Option<gpui::Path> {
    let mut path = PathBuilder::stroke(px(width));
    let mut at = origin;
    let place = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    for step in steps {
        match *step {
            Step::Move(x, y) => {
                at = place(x, y);
                path.move_to(at);
            }
            Step::Line(x, y) => {
                at = place(x, y);
                path.line_to(at);
            }
            Step::Arc(radius, clockwise, x, y) => {
                let to = place(x, y);
                turn(&mut path, at, radius, clockwise, to);
                at = to;
            }
        }
    }
    path.build().ok()
}

/// What a row paints below its text.
struct Drawing {
    lines: Vec<(u32, f32, Vec<Step>)>,
    /// Kind, middle and color of the circle. A merge has two of them.
    circle: Option<(Kind, bool, f32, u32)>,
    /// The color around the circle, and while the mouse is on the row.
    behind: [u32; 2],
}

impl Drawing {
    fn commit(node: &Node, open: bool, behind: [u32; 2], cx: &gpui::App) -> Self {
        let strokes = lanes::strokes(node);
        let last = strokes.len();
        let line = |(ix, (own, steps)): (usize, (Color, Vec<Step>))| {
            // An open commit leads to its files. The first one has no line below.
            let wide = open && ix + 1 == last && !node.commit.parents.is_empty();
            (color(own, cx), if wide { 3. } else { 1. }, steps)
        };
        Self {
            lines: strokes.into_iter().enumerate().map(line).collect(),
            circle: Some((
                node.kind,
                node.commit.parents.len() > 1,
                WIDTH * (node.column() + 1) as f32,
                color(node.color(), cx),
            )),
            behind,
        }
    }

    /// The lines that pass a row without a commit.
    fn passing(lanes: &[Lane], wide: Option<usize>, cx: &gpui::App) -> Self {
        let line = |(ix, lane): (usize, &Lane)| {
            let x = WIDTH * (ix + 1) as f32;
            let width = if wide == Some(ix) { 3. } else { 1. };
            let steps = vec![Step::Move(x, 0.), Step::Line(x, HEIGHT)];
            (color(lane.color, cx), width, steps)
        };
        Self {
            lines: lanes.iter().enumerate().map(line).collect(),
            circle: None,
            behind: [0; 2],
        }
    }

    fn paint(self, bounds: Bounds<Pixels>, w: &mut Window) {
        let origin = bounds.origin + point(px(START), px(0.));
        for (color, width, steps) in &self.lines {
            if let Some(path) = stroke(steps, *width, origin) {
                w.paint_path(path, rgba(*color));
            }
        }
        let Some((kind, merge, x, color)) = self.circle else {
            return;
        };
        let middle = origin + point(px(x), px(HEIGHT / 2.));
        let behind = self.behind[usize::from(bounds.contains(&w.mouse_position()))];
        let mut disc = |radius: f32, color: u32| {
            let corner = middle - point(px(radius), px(radius));
            let area = Bounds::new(corner, size(px(2. * radius), px(2. * radius)));
            w.paint_quad(fill(area, rgba(color)).corner_radii(px(radius)));
        };
        match kind {
            Kind::Head => {
                disc(8., behind);
                disc(6., color);
                disc(4., behind);
            }
            Kind::Incoming | Kind::Outgoing => {
                disc(8., behind);
                let mut ring = PathBuilder::stroke(px(1.)).dash_array(&[px(4.), px(2.)]);
                let (left, right) = (px(-5.), px(5.));
                ring.move_to(middle + point(right, px(0.)));
                for end in [left, right] {
                    let radii = point(right, right);
                    ring.arc_to(radii, px(0.), false, true, middle + point(end, px(0.)));
                }
                if let Ok(ring) = ring.build() {
                    w.paint_path(ring, rgba(color));
                }
            }
            Kind::Commit => {
                if merge {
                    disc(7., behind);
                    disc(5., color);
                    disc(4., behind);
                    disc(2., color);
                } else {
                    disc(6., behind);
                    disc(4., color);
                }
            }
        }
    }

    fn element(self) -> impl IntoElement {
        canvas(|_, _, _| (), move |bounds, _, w, _| self.paint(bounds, w))
            .absolute()
            .inset_0()
            .size_full()
    }
}

/// Names that share a badge. The first one with a color shows its name.
fn badges(node: &Node, all: bool) -> Vec<(Option<Color>, RefKind, usize, Option<String>)> {
    let mut names = &node.names[..];
    let mut badges = vec![];
    if let [(name, Some(color)), rest @ ..] = names {
        badges.push((Some(*color), name.kind, 1, Some(name.name.clone())));
        names = rest;
    }
    for (name, color) in names {
        if color.is_none() && !all {
            continue;
        }
        let shown = badges
            .iter_mut()
            .find(|(own, kind, _, title)| title.is_none() && own == color && *kind == name.kind);
        match shown {
            Some((.., count, _)) => *count += 1,
            None => badges.push((*color, name.kind, 1, None)),
        }
    }
    badges
}

/// "Fix the door, Ada, main, v1.0"
fn commit_words(node: &Node) -> String {
    let names = node.names.iter().map(|(name, _)| &*name.name);
    let commit = [&*node.commit.subject, &*node.commit.author];
    roles::words(commit.into_iter().chain(names))
}

fn state_word(status: &str) -> &'static str {
    match status {
        "A" => "Added",
        "D" => "Deleted",
        "R" => "Renamed",
        "C" => "Copied",
        _ => "Modified",
    }
}

/// A button in the title that says what is chosen.
fn picker(
    (id, command): (&'static str, &'static str),
    glyph: &[u8],
    text: String,
    tip: String,
    words: String,
    cx: &gpui::App,
) -> Stateful<Div> {
    let colors = theme::palette(cx);
    row()
        .id(id)
        .named(Role::Button, words)
        .min_w(px(36.))
        .overflow_hidden()
        .h(px(20.))
        .px(px(3.))
        .gap(px(3.))
        .rounded(px(3.))
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|s| s.hovered(colors))
        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
        .tooltip_show_delay(tip_delay::delay())
        .child(icon(glyph, 14., colors.text))
        .child(div().min_w_0().max_w(px(100.)).truncate().child(text))
        .on_click(move |_, w, cx| w.dispatch_action(Box::new(Cmd(command)), cx))
}

impl Workbench {
    pub(super) fn graph_section(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let state = &self.graph;
        let open = !state.memory.closed;
        // Also there while it is closed, so that it keeps the keyboard.
        let list = col()
            .id("graph-list")
            .rows("Graph", if open { state.rows.len() } else { 0 })
            .track_focus(&state.focus)
            .min_h_0()
            .when(open, |s| s.flex_1().child(self.graph_body(cx)));
        col()
            .id("graph-section")
            .key_context("ScmGraph")
            .border_t_1()
            .border_color(rgb(colors.border))
            .map(|s| match (open, state.memory.height) {
                (false, _) => s.flex_shrink_0(),
                (true, None) => s.flex_1().min_h(px(HEADER + 3. * HEIGHT)),
                (true, Some(height)) => s.h(px(HEADER + height)).min_h(px(HEADER + 3. * HEIGHT)),
            })
            .child(self.graph_header(open, cx))
            .child(list)
    }

    pub(in crate::workbench::view) fn graph_body(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let state = &self.graph;
        let body = col().flex_1().min_h_0();
        let note = |text: String| {
            div()
                .px(px(15.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
                .child(gpui::text!(text))
        };
        if let Some(error) = &state.error {
            return body.child(note(error.clone()));
        }
        let field = self.search_field(List::Graph, cx);
        let body = body.children(field);
        if state.rows.is_empty() && state.wanted.is_some() {
            return body;
        }
        if state.rows.is_empty() {
            return body.child(note(if state.loading() {
                say("Loading…").into()
            } else {
                "There are no commits yet.".into()
            }));
        }
        body.child(
            div().id("graph").flex_1().min_h_0().child(
                uniform_list(
                    "commits",
                    state.rows.len(),
                    cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                        app.graph_reached(range.end, cx);
                        range.filter_map(|ix| app.graph_row(ix, cx)).collect()
                    }),
                )
                .size_full()
                .track_scroll(&state.scroll)
                .with_decoration(self.bars(&state.scroll)),
            ),
        )
    }

    /// The end of the graph brings the next commits.
    fn graph_reached(&mut self, end: usize, cx: &mut Context<Self>) {
        let last = self.graph.rows.last();
        if end == self.graph.rows.len()
            && last.is_some_and(|row| row.place == Place::More)
            && self.settings.get("scm.graph.pageOnScroll", "") != false
        {
            self.more_commits(false, cx);
        }
    }

    fn graph_header(&self, open: bool, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let state = &self.graph;
        let arrow = if open {
            self.product_icons.get("chevron-down", icons::CHEVRON_DOWN)
        } else {
            (self.product_icons).get("chevron-right", icons::CHEVRON_RIGHT)
        };
        let press = |app: &mut Self,
                     event: &gpui::MouseDownEvent,
                     w: &mut Window,
                     cx: &mut Context<Self>| {
            cx.stop_propagation();
            if event.click_count == 2 {
                app.even_graph(w);
                return cx.notify();
            }
            let rows = app.graph.scroll.0.borrow().base_handle.bounds();
            app.resizing = Some(Resize::Graph(Drag {
                height: f32::from(rows.size.height),
                from: f32::from(event.position.y),
            }));
        };
        let edge = self
            .edge("graph-edge", false, press, cx)
            .absolute()
            .top(px(-self.sash_size() / 2.))
            .left_0()
            .right_0();
        let outdated = open && state.outdated;
        let spoken = roles::words(["Graph", if outdated { "Outdated" } else { "" }]);
        let title = row()
            .id("graph-title")
            .named(Role::Button, spoken)
            .aria_expanded(open)
            .flex_1()
            .min_w(px(66.))
            .h_full()
            .gap(px(3.))
            .cursor_pointer()
            .child(icon(arrow, 16., colors.sidebar_text))
            .child(label("GRAPH").flex_shrink_0())
            .when(outdated, |s| {
                let tip = "Please refresh the graph using the refresh action.";
                s.child(
                    div()
                        .id("graph-outdated")
                        .ml(px(6.))
                        .px(px(4.))
                        .rounded(px(3.))
                        .text_size(px(11.))
                        .bg(rgba(theme::ink(cx, "badge.background", DARK, LIGHT)))
                        .text_color(rgb(colors.text))
                        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                        .child(say("Outdated")),
                )
            });
        let shape = parts::Heading {
            id: Inner::Graph.view().into(),
            side: self.view_locations.builtin_side(Builtin::Git),
            open,
            list: Some(state.focus.clone()),
            toggle: |app: &mut Self, _: &mut Window, _: &mut Context<Self>| {
                app.graph.memory.closed = !app.graph.memory.closed;
            },
        };
        let title = self.view_heading(shape, title, cx);
        let title = self.carried_view(title, Inner::Graph.view(), cx);
        let header = row()
            .relative()
            .h(px(HEADER))
            .flex_shrink_0()
            .pl(px(3.))
            .pr(px(6.))
            .gap(px(3.))
            .child(title)
            .when(open, |s| {
                // The names in there become shorter in a narrow bar.
                let tools = self.section_toolbar(Inner::Graph, cx);
                s.child(tools.flex_shrink(1.).min_w_0()).child(edge)
            });
        self.inner_menu(header, Inner::Graph.view(), cx)
    }

    pub(in crate::workbench::view) fn graph_tools(
        &self,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let bar = self.toolbar(toolbars::GRAPH, cx);
        let facts = self.plain_facts().with(self.graph_names(cx));
        let is_wide = self.graph_is_wide();
        let tools = tools_in(toolbars::GRAPH, "navigation", &facts).into_iter();
        let (shown, narrow): (Vec<_>, Vec<_>) = tools.partition(|tool| is_wide || !remote(tool));
        let mut own = vec![];
        for tool in shown {
            let picker = match tool.id {
                graph::REPOSITORY => self.repository_picker(cx),
                graph::NAMES => Some(self.names_picker(cx)),
                _ => {
                    let root = self.graph.root().filter(|_| remote(&tool));
                    let button = self.title_button(&bar, &tool, root, cx);
                    own.extend(button.map(|button| (tool.order, button)));
                    continue;
                }
            };
            let run = tool.enabled.then(|| Box::new(Cmd(tool.id)) as Box<_>);
            let picker = picker.map(|s| s.when(!tool.enabled, |s| s.opacity(0.4)));
            let button = picker
                .and_then(|button| self.on_bar_as(&bar, tool.id, tool.title, run, button, cx));
            own.extend(button.map(|button| (tool.order, button)));
        }
        let added = self.graph_spot();
        let buttons = self.spot_title_tools(&added, cx);
        let mut buttons = menus::between(own, buttons);
        let more = self.more_button("graph-more", cx);
        let more = more.on_click(cx.listener(move |app, _, w, cx| {
            let root = app.graph.root().map(Path::to_owned);
            let rest = narrow.iter().map(|tool| {
                let title = crate::workbench::locale::translated(tool.title);
                let run = root.as_ref().map(|root| OnRepository::on(root, tool.id));
                (title, !tool.enabled, run)
            });
            let above = rest.fold(bar.above(), |menu, (title, off, run)| match run {
                Some(run) => menu.entry(title, false, off, run),
                None => menu,
            });
            let menu = RowMenu::new(toolbars::GRAPH).with(app.graph_names(cx));
            let mut items = app.items_with(menu, Some(&added), w, cx);
            items.leave_out("navigation");
            app.open_menu("graph", items.after(above), w, cx);
        }));
        buttons.push(self.in_header(more, cx));
        buttons
    }

    /// Which names the graph shows.
    fn names_picker(&self, cx: &gpui::App) -> Stateful<Div> {
        let state = &self.graph;
        let tip = state.filter().tip(state.refs());
        let shown = state.filter().label(state.refs());
        let glyph = self.product_icons.get("git-branch", icons::GIT_BRANCH);
        let id = ("graph-names", graph::NAMES);
        let words = roles::words(["History Item Reference Picker", &shown]);
        picker(id, glyph, shown, tip, words, cx)
    }

    /// Whether the title has room for the buttons that pull and push.
    fn graph_is_wide(&self) -> bool {
        let picker = !self.graph_repositories().is_empty();
        self.inner_width(Inner::Graph) >= ROOM + if picker { 50. } else { 0. }
    }

    /// Whose commits the graph shows, if there are several repositories.
    fn repository_picker(&self, cx: &gpui::App) -> Option<Stateful<Div>> {
        let repos = self.graph_repositories();
        let root = self.graph.root()?;
        let mut repos = repos.into_iter();
        let repo = repos.find(|repo| repo.root.as_deref() == Some(root))?;
        let (name, glyph) = repo.kind.glyph();
        let glyph = self.product_icons.get(name, icons::drawn(glyph));
        let id = ("graph-repository", graph::REPOSITORY);
        let words = roles::words(["Repository", &repo.name]);
        let name = repo.name.clone();
        Some(picker(id, glyph, name, repo.name, words, cx))
    }

    fn graph_row(&self, ix: usize, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let found = self.graph.rows.get(ix)?;
        let node = self.graph.nodes.get(found.node)?;
        let selected = self.graph.position() == Some(ix);
        let place = (&node.commit.id, &found.place);
        let bar = self.row_buttons("commit", selected.then_some(&self.graph.focus), &place);
        let line = list_row(ix, selected, theme::palette(cx))
            .group("commit")
            .branch(found.depth, found.open)
            .follows(selected, self)
            .relative()
            .text_size(px(13.));
        let line = match &found.place {
            Place::Commit => {
                let buttons = self.commit_buttons(ix, node, found.node, selected, cx);
                self.commit_line(line, node, found, selected, cx)
                    .child(buttons)
            }
            Place::More => {
                let glyph = self.product_icons.get("fold-down", icons::fold_down());
                let color = theme::palette(cx).sidebar_text;
                let waits = self.graph.loading()
                    || self.settings.get("scm.graph.pageOnScroll", "") != false;
                line.says(if waits { "Loading…" } else { "Load More..." })
                    .pl(px(START + WIDTH * (node.below.len() + 1) as f32))
                    .child(Drawing::passing(&node.below, None, cx).element())
                    .map(|s| match waits {
                        true => s
                            .child(say("Loading…"))
                            .text_color(rgb(theme::palette(cx).dim)),
                        false => s.child(icon(glyph, 14., color)).child("Load More..."),
                    })
            }
            place => {
                let left = START + WIDTH * (node.below.len() + 1) as f32;
                let depth = found.depth.saturating_sub(1);
                let wide = (!node.commit.parents.is_empty()).then(|| node.column());
                let line = line
                    .pl(px(left + self.indent_of(depth)))
                    .child(Drawing::passing(&node.below, wide, cx).element());
                match place {
                    Place::Folder(path) => self.graph_folder(line, path, found, cx),
                    Place::File(_) => {
                        let file = self.graph.files(found.node).get(found.item)?;
                        self.graph_file(line, file, cx)
                            .children(self.graph_file_button(ix, selected, cx))
                    }
                    Place::Note(text) => line
                        .says(text.clone())
                        .text_color(rgb(theme::palette(cx).dim))
                        .child(div().min_w_0().truncate().child(text.clone())),
                    _ => line,
                }
            }
        };
        let line = bar.close(line, cx);
        let commit = found.place == Place::Commit;
        let place = (node.commit.id.clone(), found.place.clone());
        let node = found.node;
        Some(
            line.on_click(cx.listener(move |app, _, w, cx| app.open_graph_row(ix, true, w, cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        app.graph.selected = Some(place.clone());
                        cx.notify();
                        if commit {
                            let Some(node) = app.graph.nodes.get(node) else {
                                return;
                            };
                            // Rows for what comes in and goes out have none.
                            if !node.real() {
                                return;
                            }
                            let menu = app.graph_menu(node).with(app.graph_names(cx));
                            let spot = app.commit_spot(node);
                            app.ask_and_show("commit", menu, spot, event.position, w, cx);
                        } else if app.graph_has_file(ix) {
                            let menu = RowMenu::new(toolbars::rows::COMMIT_FILE);
                            let menu = app.menu_of(menu, None, w, cx);
                            menu_key::show("commit", menu, event.position, w, cx);
                        }
                    }),
                ),
        )
    }

    /// The icon, the text and the background for the name of a branch or a tag.
    pub(super) fn name_look(
        &self,
        own: Option<Color>,
        kind: RefKind,
        is_head: bool,
        cx: &gpui::App,
    ) -> (&[u8], u32, u32) {
        let colors = theme::palette(cx);
        let solid = |color: u32| color << 8 | 0xff;
        let (front, back) = match own {
            Some(own) => {
                let front = solid(colors.editor);
                let key = "scmGraph.historyItemHoverLabelForeground";
                (theme::ink(cx, key, front, front), color(own, cx))
            }
            None => {
                let front = solid(colors.text);
                let back = theme::ink(cx, "badge.background", DARK, LIGHT);
                let key = "scmGraph.historyItemHoverDefaultLabel";
                (
                    theme::ink(cx, &format!("{key}Foreground"), front, front),
                    theme::ink(cx, &format!("{key}Background"), back, back),
                )
            }
        };
        let glyph = match kind {
            _ if is_head => self.product_icons.get("target", icons::target()),
            RefKind::Remote => self.product_icons.get("cloud", icons::cloud()),
            RefKind::Tag => self.product_icons.get("tag", icons::tag()),
            _ => self.product_icons.get("git-branch", icons::GIT_BRANCH),
        };
        (glyph, front, back)
    }

    fn commit_line(
        &self,
        line: Stateful<Div>,
        node: &Node,
        found: &Row,
        selected: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let solid = |color: u32| color << 8 | 0xff;
        let behind = match selected {
            true => [solid(colors.selected); 2],
            false => [solid(colors.sidebar), solid(colors.hover)],
        };
        let commit = &node.commit;
        let all = self.settings.get("scm.graph.badges", "") == "all";
        let badges = badges(node, all).into_iter();
        let badges = badges.map(|(own, kind, count, title)| {
            let is_head = own == Some(Color::Head) && node.kind == Kind::Head;
            let (glyph, front, back) = self.name_look(own, kind, is_head, cx);
            row()
                .flex_shrink_0()
                .h(px(18.))
                .px(px(4.))
                .gap(px(2.))
                .rounded(px(9.))
                .text_size(px(11.))
                .bg(rgba(back))
                .text_color(rgba(front))
                .when(count > 1, |s| s.child(count.to_string()))
                .child(icon(glyph, 12., front >> 8))
                .children(title.map(|title| div().max_w(px(100.)).truncate().child(title)))
        });
        let mut author = StyledText::new(commit.author.clone());
        let mut subject = StyledText::new(commit.subject.clone());
        if let Some(query) = self.query(List::Graph) {
            let color = mark_color(cx);
            // Who wrote it only counts without a match in the text.
            if let Some(hits) = query.hits(&commit.subject) {
                subject = marked(&commit.subject, &hits, color);
            } else if let Some(hits) = query.hits(&commit.author) {
                author = marked(&commit.author, &hits, color);
            }
        }
        line.says(commit_words(node))
            .pl(px(START + node.width()))
            .child(Drawing::commit(node, found.open == Some(true), behind, cx).element())
            .map(|s| match node.real() {
                true => {
                    let id = SharedString::from(commit.id.to_string());
                    let spot = ("graph", id.clone());
                    self.card_beside(s, spot, move |app| app.graph_subject(&id), cx)
                }
                // The rows for what comes in and goes out.
                false => {
                    let tip = SharedString::from(commit.author.clone());
                    s.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                }
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(node.kind == Kind::Head, |s| {
                        s.font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .child(subject),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .child(author),
            )
            .children(badges)
    }

    /// The button that comes with the mouse, above the end of the row.
    fn commit_buttons(
        &self,
        ix: usize,
        commit: &lanes::Node,
        node: usize,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let bar = self.row_bar(toolbars::rows::COMMIT, cx);
        let title = "Open Changes";
        let button = self
            .files_button(("graph-view", ix), title, cx)
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                app.view_graph_changes(node, w, cx);
            }));
        let run = Some(Box::new(Cmd(graph::VIEW)) as Box<dyn gpui::Action>);
        let button = self.on_row(&bar, "view", (graph::VIEW, title), run, button, cx);
        let added = self.commit_added(&bar, commit, cx);
        let rest = self.hidden_in_row(&bar, ("commit", true), Self::choose_graph_row(ix), cx);
        (self.graph_row_end(selected, cx))
            .children(button)
            .children(added)
            .children(rest)
    }

    /// Where the buttons of a row are. They come with the mouse, and with the
    /// keyboard, where the names in the row stay beside them.
    fn graph_row_end(&self, selected: bool, cx: &mut Context<Self>) -> Div {
        let end = row_files::above_end("commit", selected, theme::palette(cx));
        let list = &self.graph.focus;
        let has_keys = self.has_keyboard(list) || self.parts.links.bars.uses(list);
        end.when(selected && has_keys, |s| {
            s.relative().inset_0().flex_shrink_0().visible()
        })
    }

    fn choose_graph_row(ix: usize) -> impl Fn(&mut Self, &mut Window, &mut Context<Self>) {
        move |app, _, cx| {
            let graph = &mut app.graph;
            if let Some(row) = graph.rows.get(ix) {
                let id = graph.nodes[row.node].commit.id.clone();
                graph.selected = Some((id, row.place.clone()));
                cx.notify();
            }
        }
    }

    fn graph_file_button(&self, ix: usize, selected: bool, cx: &mut Context<Self>) -> Option<Div> {
        let colors = theme::palette(cx);
        let glyph = self.product_icons.get("go-to-file", icons::GO_TO_FILE);
        self.graph_has_file(ix).then(|| {
            let bar = self.row_bar(toolbars::rows::COMMIT_FILE, cx);
            let title = "Open File";
            let button = tool_button(("graph-file", ix), title, cx)
                .size(px(20.))
                .child(icon(glyph, 16., colors.text))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.open_graph_file(ix, w, cx);
                }));
            let run = Some(Box::new(Cmd(graph::FILE)) as Box<dyn gpui::Action>);
            let button = self.on_row(&bar, "file", (graph::FILE, title), run, button, cx);
            let choose = Self::choose_graph_row(ix);
            (self.graph_row_end(selected, cx))
                .children(button)
                .children(self.hidden_in_row(&bar, ("commit", true), choose, cx))
        })
    }

    fn graph_folder(
        &self,
        line: Stateful<Div>,
        path: &Path,
        row: &Row,
        cx: &gpui::App,
    ) -> Stateful<Div> {
        let open = row.open == Some(true);
        let tip = crate::workbench::source_control::ground::part(&self.graph.refs().repo, path);
        line.says(row.names.clone())
            .child(self.chevron(row.open, cx))
            .children(self.file_icons.folder(path, false, open, cx))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(self.found_text(List::Graph, &row.names, cx)),
            )
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
    }

    fn graph_file(&self, line: Stateful<Div>, file: &Changed, cx: &gpui::App) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let repo = &self.graph.refs().repo;
        let inside = |path: &Path| {
            let path = path.strip_prefix(repo).unwrap_or(path);
            crate::workbench::source_control::ground::part(repo, path)
        };
        let path = &file.path;
        let folder = path.parent().map_or_else(String::new, &inside);
        let tip = if file.before == *path {
            inside(path)
        } else {
            format!("{} → {}", inside(&file.before), inside(path))
        };
        let color = theme::git(cx, &file.status, colors.sidebar).unwrap_or(colors.modified);
        let title = name(path);
        let spoken = roles::words([&*title, &folder, state_word(&file.status)]);
        line.says(spoken)
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(self.file_icons.file(path, document::language(path), cx))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(self.found_text(List::Graph, &title, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .when(!self.graph.is_tree(), |s| s.child(folder)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .text_color(rgb(color))
                    .child(file.status.clone()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::source_control::graph::Ref;

    #[test]
    fn badges_group_names_with_the_same_look() {
        let name = |id: &str, kind, color| {
            let name = Ref {
                id: id.into(),
                name: id.into(),
                kind,
                commit: "a".into(),
            };
            (name, color)
        };
        let mut node = Node {
            commit: Default::default(),
            kind: Kind::Head,
            above: vec![],
            below: vec![],
            names: vec![
                name("main", RefKind::Branch, Some(Color::Head)),
                name("origin/main", RefKind::Remote, Some(Color::Remote)),
                name("one", RefKind::Branch, None),
                name("v1", RefKind::Tag, None),
                name("two", RefKind::Branch, None),
            ],
        };
        let first = (
            Some(Color::Head),
            RefKind::Branch,
            1,
            Some("main".to_owned()),
        );
        let remote = (Some(Color::Remote), RefKind::Remote, 1, None);
        assert_eq!(badges(&node, false), [first.clone(), remote.clone()]);
        let branches = (None, RefKind::Branch, 2, None);
        let tag = (None, RefKind::Tag, 1, None);
        assert_eq!(badges(&node, true), [first, remote, branches, tag.clone()]);
        // Without a color no name is written out.
        node.names.drain(..3);
        node.names.truncate(1);
        assert_eq!(badges(&node, true), [tag]);
        assert!(badges(&node, false).is_empty());
        node.commit.subject = "Fix the door".into();
        node.commit.author = "Ada".into();
        assert_eq!(commit_words(&node), "Fix the door, Ada, v1");
    }
}
