//! The edges between parts, which the mouse drags to size them.
use super::*;
use gpui::{AvailableSpace, Bounds, ElementId, Pixels, canvas, point, size};
use std::{cell::RefCell, rc::Rc};

const SIZE: &str = "workbench.sash.size";
const DELAY: &str = "workbench.sash.hoverDelay";

/// The edges between groups of editors.
pub(super) const DIVIDER: &str = "editor-divider";
/// How far an edge may end from one that it meets.
const GAP: f32 = 4.;

type Press = Rc<dyn Fn(&mut Workbench, &MouseDownEvent, &mut Window, &mut Context<Workbench>)>;

/// An edge as it is drawn.
#[derive(Clone)]
pub(in crate::workbench) struct Edge {
    id: ElementId,
    upright: bool,
    bounds: Bounds<Pixels>,
    press: Press,
}

#[derive(Default)]
pub(in crate::workbench) struct Sashes {
    /// The edges below the pointer. In a corner there are several.
    over: Vec<ElementId>,
    /// Whether the pointer has been there long enough.
    lit: bool,
    /// The edges that were pressed last.
    held: Vec<ElementId>,
    /// What moves together with `resizing`.
    pub(super) more: Vec<Resize>,
    wait: Option<Task<()>>,
    /// The edges of the window that is being drawn.
    pub(super) places: Rc<RefCell<Vec<Edge>>>,
}

#[cfg(feature = "smoke")]
impl Sashes {
    pub fn lit(&self) -> bool {
        self.lit && !self.over.is_empty()
    }

    pub fn corners(&self) -> Vec<gpui::Point<f32>> {
        let places = self.places.borrow();
        let all: Vec<_> = (places.iter().map(|edge| (edge.upright, edge.bounds))).collect();
        let corners = corners(&all).into_iter();
        corners.map(|(at, _)| at.map(f32::from)).collect()
    }
}

/// How wide the area is that the mouse can grab, and the line in it.
fn widths(size: &Value) -> [f32; 2] {
    let size = size.as_f64().unwrap_or(4.) as f32;
    [size.clamp(4., 20.), size.clamp(1., 8.)]
}

/// Where edges meet, with those that end there or pass by.
fn corners(edges: &[(bool, Bounds<Pixels>)]) -> Vec<(gpui::Point<Pixels>, Vec<usize>)> {
    let mut found: Vec<(gpui::Point<Pixels>, Vec<usize>)> = vec![];
    let upright = edges.iter().enumerate().filter(|(_, edge)| edge.0);
    for (a, (_, tall)) in upright {
        for (b, (_, wide)) in edges.iter().enumerate().filter(|(_, edge)| !edge.0) {
            let at = point(tall.center().x, wide.center().y);
            let reach = tall.size.width.max(wide.size.height) / 2. + px(GAP);
            let near = |x: Pixels, y: Pixels| (x - y).abs() <= reach;
            let beside = at.y >= tall.top() - reach && at.y <= tall.bottom() + reach;
            let along = at.x >= wide.left() - reach && at.x <= wide.right() + reach;
            let ends = beside && (near(wide.left(), at.x) || near(wide.right(), at.x))
                || along && (near(tall.top(), at.y) || near(tall.bottom(), at.y));
            if !ends || !beside || !along {
                continue;
            }
            let same = |other: &gpui::Point<Pixels>| {
                (other.x - at.x).abs() < px(1.) && (other.y - at.y).abs() < px(1.)
            };
            match found.iter_mut().find(|(other, _)| same(other)) {
                Some((_, all)) => {
                    let new = [a, b].into_iter().filter(|ix| !all.contains(ix));
                    let new: Vec<_> = new.collect();
                    all.extend(new);
                }
                None => found.push((at, vec![a, b])),
            }
        }
    }
    found
}

pub(super) fn preferences() -> impl Iterator<Item = crate::host::Preference> {
    crate::workbench::fonts::typed(vec![
        (
            SIZE,
            "Workbench · Sash Size",
            "How wide the area is, in pixels, in which the mouse can grab the edge between two parts of the window. It has at least 4.",
            json!(4),
            Some((1., 20.)),
        ),
        (
            DELAY,
            "Workbench · Sash Hover Delay",
            "How long the pointer rests on an edge, in milliseconds, before it lights up.",
            json!(300),
            Some((0., 2000.)),
        ),
    ])
}

impl Workbench {
    pub(in crate::workbench) fn sash_size(&self) -> f32 {
        widths(self.settings.get(SIZE, ""))[0]
    }

    fn sash_is_held(&self, id: &ElementId) -> bool {
        self.resizing.is_some() && self.sashes.held.contains(id)
    }

    pub(in crate::workbench) fn sash_is_lit(&self, id: &ElementId) -> bool {
        let state = &self.sashes;
        self.sash_is_held(id) || state.lit && state.over.contains(id)
    }

    /// An edge with the one that always moves with it.
    fn with_twin(&self, id: &ElementId) -> Vec<ElementId> {
        let twin = match id {
            ElementId::NamedInteger(name, gap) if name == DIVIDER => {
                self.groups.twin_of(*gap as usize)
            }
            _ => None,
        };
        let twin = twin.map(|gap| (DIVIDER, gap).into());
        [Some(id.clone()), twin].into_iter().flatten().collect()
    }

    /// An edge that also moves together with the ones it meets, where the
    /// mouse takes it at its end. `press` starts its drag.
    pub(in crate::workbench) fn edge(
        &self,
        id: impl Into<ElementId>,
        upright: bool,
        press: impl Fn(&mut Self, &MouseDownEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = id.into();
        let press: Press = Rc::new(press);
        let (places, own, start) = (self.sashes.places.clone(), id.clone(), press.clone());
        let place = canvas(
            move |bounds, w, _| {
                let bounds = bounds.intersect(&w.content_mask().bounds);
                if !bounds.is_empty() {
                    places.borrow_mut().push(Edge {
                        id: own,
                        upright,
                        bounds,
                        press: start,
                    });
                }
            },
            |_, _, _, _| (),
        );
        self.sash(id, upright, cx)
            .child(place.absolute().inset_0())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event, w, cx| press(app, event, w, cx)),
            )
    }

    /// The places where edges meet. This belongs over all of them.
    pub(super) fn edge_corners(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (owner, places) = (cx.weak_entity(), self.sashes.places.clone());
        let side = px(self.sash_size() * 2.);
        canvas(
            move |_, w, cx| {
                let edges = places.borrow();
                let all: Vec<_> = edges
                    .iter()
                    .map(|edge| (edge.upright, edge.bounds))
                    .collect();
                let mouse = w.mouse_position();
                let mut inside = false;
                let mut drawn = vec![];
                for (ix, (at, meeting)) in corners(&all).into_iter().enumerate() {
                    let area = Bounds::centered_at(at, size(side, side));
                    inside |= area.contains(&mouse);
                    let edges = meeting.into_iter().map(|ix| edges[ix].clone()).collect();
                    let corner = corner(ix, edges, owner.clone());
                    let mut corner = corner.size(side).into_any_element();
                    let room = area.size.map(AvailableSpace::Definite);
                    corner.prepaint_as_root(area.origin, room, w, cx);
                    drawn.push(corner);
                }
                // An edge that went away below the pointer didn't tell.
                let _ = owner.update(cx, |app, _| {
                    let state = &mut app.sashes;
                    let under =
                        |edge: &Edge| state.over.contains(&edge.id) && edge.bounds.contains(&mouse);
                    if state.over.len() > 1 && !inside && !edges.iter().any(under) {
                        (state.over, state.lit, state.wait) = Default::default();
                    }
                });
                drawn
            },
            |_, drawn, w, cx| {
                for mut corner in drawn {
                    corner.paint(w, cx);
                }
            },
        )
        .absolute()
        .size_0()
    }

    /// An edge to drag, which still needs its place. An `upright` one has
    /// something at its left and right.
    pub(in crate::workbench) fn sash(
        &self,
        id: impl Into<ElementId>,
        upright: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = id.into();
        let [size, line] = widths(self.settings.get(SIZE, "")).map(px);
        let held = self.sash_is_held(&id);
        let lit = self.sash_is_lit(&id);
        let group = SharedString::from(id.to_string());
        let accent = rgb(theme::palette(cx).sash);
        let alone = self.sashes.over.len() == 1;
        let (over, pressed) = (id.clone(), id.clone());
        div()
            .id(id)
            .group(group.clone())
            .relative()
            .map(|s| match upright {
                true => s.w(size).cursor_col_resize(),
                false => s.h(size).cursor_row_resize(),
            })
            // An edge that went away below the pointer didn't tell.
            .when(lit, |s| {
                s.child(
                    div()
                        .absolute()
                        .map(|s| match upright {
                            true => s.top_0().bottom_0().left((size - line) / 2.).w(line),
                            false => s.left_0().right_0().top((size - line) / 2.).h(line),
                        })
                        .bg(accent)
                        .when(!held && alone, |s| {
                            s.invisible().group_hover(group, |s| s.visible())
                        }),
                )
            })
            .on_hover(cx.listener(move |app, inside, _, cx| {
                let edges = app.with_twin(&over);
                app.point_at_sash(edges, *inside, cx);
            }))
            .capture_any_mouse_down(cx.listener(move |app, _, _, cx| {
                app.sashes.held = app.with_twin(&pressed);
                app.sashes.more.clear();
                cx.notify();
            }))
    }

    fn point_at_sash(&mut self, edges: Vec<ElementId>, inside: bool, cx: &mut Context<Self>) {
        if !inside {
            if self.sashes.over == edges {
                self.sashes.over.clear();
                self.sashes.lit = false;
                self.sashes.wait = None;
                cx.notify();
            }
            return;
        }
        let delay = self.settings.get(DELAY, "").as_u64().unwrap_or(300);
        self.sashes.over = edges;
        self.sashes.lit = delay == 0;
        self.sashes.wait = (delay > 0).then(|| {
            let timer = cx
                .background_executor()
                .timer(Duration::from_millis(delay.min(2000)));
            cx.spawn(async move |app, cx| {
                timer.await;
                let _ = app.update(cx, |app, cx| {
                    app.sashes.lit = !app.sashes.over.is_empty();
                    cx.notify();
                });
            })
        });
        cx.notify();
    }
}

/// The place where edges meet. The mouse moves all of them from there.
fn corner(ix: usize, edges: Vec<Edge>, owner: gpui::WeakEntity<Workbench>) -> Stateful<Div> {
    let ids: Vec<_> = edges.iter().map(|edge| edge.id.clone()).collect();
    let (over, workbench) = (ids.clone(), owner.clone());
    div()
        .id(("edge-corner", ix))
        .occlude()
        .cursor_nwse_resize()
        .children(cutout(owner.clone()))
        .on_hover(move |inside, _, cx| {
            let _ = workbench.update(cx, |app, cx| app.point_at_sash(over.clone(), *inside, cx));
        })
        .on_mouse_down(MouseButton::Left, move |event, w, cx| {
            cx.stop_propagation();
            let _ = owner.update(cx, |app, cx| {
                let mut started = vec![];
                for edge in &edges {
                    app.resizing = None;
                    (edge.press)(app, event, w, cx);
                    started.extend(app.resizing.take());
                }
                app.resizing = started.pop();
                app.sashes.more = started;
                app.sashes.held.clone_from(&ids);
                cx.notify();
            });
        })
}

impl Workbench {
    /// Move the edge that is held, and the ones that move with it.
    pub(super) fn pull_edges(
        &mut self,
        edge: Resize,
        e: &MouseMoveEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let moved = self.pull_edge(edge, e, w, cx);
        if self.resizing.is_some() {
            self.resizing = Some(moved);
        }
        for at in 0..self.sashes.more.len() {
            let edge = self.sashes.more[at];
            self.sashes.more[at] = self.pull_edge(edge, e, w, cx);
        }
    }

    fn pull_edge(
        &mut self,
        edge: Resize,
        e: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Resize {
        match edge {
            Resize::Minimap(drag) => minimap::drag(self, drag, e.position.y, cx),
            Resize::Halves(tab) => self.drag_halves(tab, e.position),
            Resize::Sides(drag) => self.drag_comparison(drag, e.position.x),
            Resize::Merge(drag) => self.drag_merge(drag, e.position),
            Resize::Contents(drag) => self.drag_contents(drag, e.position.x, cx),
            Resize::Center(mut drag) => {
                self.centered.state = drag.update(
                    f32::from(e.position.x),
                    self.editor_minimum()[0],
                    e.modifiers.alt,
                );
                return Resize::Center(drag);
            }
            Resize::Terminal {
                left,
                right,
                start,
                origin,
            } => {
                let moved = self.along_terminals(e.position) - origin;
                self.terminals.resize(left, right, start, moved);
            }
            Resize::TerminalList { start, origin } => {
                self.drag_terminal_list(start, f32::from(e.position.x) - origin);
            }
            Resize::DebugToolbar { offset_x, offset_y } => {
                self.debug.toolbar_position = Some((
                    f32::from(e.position.x) - offset_x,
                    f32::from(e.position.y) - offset_y,
                ));
            }
            Resize::Results => {
                let area = self.results.area.get();
                let left = self.settings.get("testing.resultsView.layout", "") == "treeLeft";
                let at = f32::from(e.position.x - area.left()) / f32::from(area.size.width).max(1.);
                let at = if left { 1. - at } else { at };
                self.results.memory.split = at.clamp(0.1, 0.9);
            }
            Resize::Side(side, before) => {
                let x = f32::from(e.position.x);
                self.drag_side_bar((side, before), x, window, cx);
            }
            Resize::Pane => self.drag_pane(e.position),
            Resize::Extensions => self.drag_shelf(f32::from(e.position.y)),
            Resize::Section(drag) => self.drag_section(
                drag,
                f32::from(e.position.y),
                f32::from(window.viewport_size().height),
            ),
            Resize::Graph(drag) => self.drag_graph(
                drag,
                f32::from(e.position.y),
                f32::from(window.viewport_size().height),
            ),
            Resize::Panel(drag) => self.drag_panel(
                drag,
                [f32::from(e.position.x), f32::from(e.position.y)],
                window,
                cx,
            ),
            Resize::Device(drag) => self.pull_device(drag, e.position, window, cx),
            Resize::Peek(drag) => {
                self.drag_peek(drag, e.position);
            }
            Resize::Divider {
                gap,
                twin,
                stacked,
                offset,
                length,
            } => {
                let position = if stacked { e.position.y } else { e.position.x };
                let place = (f32::from(position) - offset) / length;
                for gap in [Some(gap), twin].into_iter().flatten() {
                    self.groups.resize_at(gap, place);
                }
            }
        }
        edge
    }

    /// The button is up again.
    pub(super) fn release_edges(&mut self, cx: &mut Context<Self>) {
        let more = std::mem::take(&mut self.sashes.more);
        for edge in self.resizing.take().into_iter().chain(more) {
            match edge {
                Resize::Peek(_) => self.keep_peek_layout(cx),
                Resize::Contents(_) => self.keep_contents_width(false, cx),
                Resize::Merge(_) => self.keep_merge_sizes(cx),
                _ => cx.notify(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_meet_where_one_of_them_ends() {
        let edge = |x: f32, y: f32, w: f32, h: f32| {
            let bounds = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
            (h > w, bounds)
        };
        let places = |edges: &[_]| {
            let found = corners(edges).into_iter();
            let found = found.map(|(at, all)| (f32::from(at.x), f32::from(at.y), all));
            found.collect::<Vec<_>>()
        };
        // A side bar, two columns and a row in each of them.
        let grid = [
            edge(98., 0., 4., 300.),
            edge(298., 0., 4., 300.),
            edge(101., 98., 199., 4.),
            edge(301., 98., 199., 4.),
        ];
        assert_eq!(
            places(&grid),
            [(100., 100., vec![0, 2]), (300., 100., vec![1, 2, 3])]
        );
        // The rows are at different places.
        let mut uneven = grid;
        uneven[3] = edge(301., 178., 199., 4.);
        let uneven = places(&uneven);
        assert_eq!(
            uneven[1..],
            [(300., 100., vec![1, 2]), (300., 180., vec![1, 3])]
        );
        // They only cross, or are too far away.
        let cross = [edge(198., 0., 4., 300.), edge(0., 148., 400., 4.)];
        assert!(places(&cross).is_empty());
        let away = [edge(198., 0., 4., 300.), edge(209., 148., 100., 4.)];
        assert!(places(&away).is_empty());
        let below = [edge(198., 0., 4., 100.), edge(0., 148., 400., 4.)];
        assert!(places(&below).is_empty());
    }

    #[test]
    fn the_line_is_never_wider_than_the_area_around_it() {
        for (size, area, line) in [
            (Value::Null, 4., 4.),
            (json!(1), 4., 1.),
            (json!(8), 8., 8.),
            (json!(20), 20., 8.),
            (json!(90), 20., 8.),
        ] {
            assert_eq!(widths(&size), [area, line]);
        }
    }
}
