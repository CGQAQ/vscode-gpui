//! Drag an icon, a name or the header of a view to another place. A line in a
//! bar, or a color over half of a view, shows where it goes.
use super::*;
use parts::Container;
use tree_drag::Preview;
use view_locations::{Side, Spot, Subject, To};

pub(super) struct Carry {
    owner: gpui::EntityId,
    subject: Subject,
}

/// What is dragged, below the pointer, where it doesn't cover what that points
/// at.
pub(super) struct Ghost {
    name: gpui::AnyView,
    offset: gpui::Point<gpui::Pixels>,
    window: gpui::WindowId,
}

impl Ghost {
    pub fn new(
        name: impl Into<gpui::AnyView>,
        offset: gpui::Point<gpui::Pixels>,
        w: &Window,
    ) -> Self {
        Self {
            name: name.into(),
            offset,
            window: w.window_handle().window_id(),
        }
    }
}

impl Render for Ghost {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Other windows don't know where the pointer is.
        let here = w.window_handle().window_id() == self.window;
        div()
            .pl(self.offset.x + px(10.))
            .pt(self.offset.y + px(10.))
            .children(here.then(|| self.name.clone()))
    }
}

pub(super) fn source(
    item: Stateful<Div>,
    subject: Subject,
    title: String,
    cx: &Context<Workbench>,
) -> Stateful<Div> {
    let app = cx.weak_entity();
    let owner = cx.entity_id();
    item.on_drag(Carry { owner, subject }, move |carry, offset, w, cx| {
        let subject = Some(carry.subject.clone());
        let _ = app.update(cx, |app, cx| {
            app.view_locations.panes.carried = subject;
            cx.notify();
        });
        let app = app.clone();
        cx.new(|cx| {
            // Also after a drag that ends nowhere.
            cx.on_release(move |_, cx| {
                let _ = app.update(cx, |app, cx| {
                    app.view_locations.panes.carried = None;
                    app.view_locations.panes.hover = None;
                    app.view_locations.panes.near = Default::default();
                    cx.notify();
                });
            })
            .detach();
            Ghost::new(cx.new(|_| Preview(title.clone())), offset, w)
        })
    })
}

impl Workbench {
    /// The bar takes containers from other bars, and single views.
    fn drop_on_bar(
        &mut self,
        carry: &Carry,
        side: Side,
        spot: &Spot,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if carry.owner != cx.entity_id() {
            return;
        }
        match &carry.subject {
            Subject::Container(id) => self.put_container(id, side, Some(spot.clone()), w, cx),
            Subject::View(id) => {
                self.move_views(std::slice::from_ref(id), &To::New(side), spot, w, cx);
            }
        }
    }

    fn drop_line(&self, side: Side, cx: &gpui::App) -> u32 {
        let colors = theme::palette(cx);
        let (key, usual) = match side {
            Side::Panel => ("panel.dropBorder", colors.bright),
            Side::Primary if !self.activity_bar().inside() => {
                ("activityBar.dropBorder", colors.activity_text)
            }
            _ => ("activityBarTop.dropBorder", colors.bright),
        };
        theme::named_color(cx, key, colors.chrome).unwrap_or(usual)
    }

    /// The icons of the activity bar are one below the other.
    fn bar_down(&self, side: Side) -> bool {
        side == Side::Primary && !self.activity_bar().inside()
    }

    /// Both halves of an icon or a name.
    fn item_targets(&self, id: &str, side: Side, cx: &mut Context<Self>) -> Vec<Div> {
        let own = Subject::Container(id.to_owned());
        if self.carried(cx).is_none_or(|carried| *carried == own) {
            return vec![];
        }
        let line = rgb(self.drop_line(side, cx));
        let down = self.bar_down(side);
        // The room between two names belongs to both of them.
        let gap = px(match side {
            Side::Panel => self.tab_gap() / 2.,
            Side::Secondary if !self.activity_bar().inside() && self.secondary_labels() => 7.,
            _ => 0.,
        });
        let half = |after: bool| {
            let spot = match after {
                true => Spot::After(id.to_owned()),
                false => Spot::Before(id.to_owned()),
            };
            div()
                .absolute()
                .map(|s| match (down, after) {
                    (true, false) => s.left_0().right_0().top_0().h(relative(0.5)),
                    (true, true) => s.left_0().right_0().bottom_0().h(relative(0.5)),
                    (false, false) => s.top_0().bottom_0().left(-gap).right(relative(0.5)),
                    (false, true) => s.top_0().bottom_0().right(-gap).left(relative(0.5)),
                })
                .drag_over::<Carry>(move |s, _, _, _| {
                    let s = s.border_color(line);
                    match (down, after) {
                        (true, false) => s.border_t_2(),
                        (true, true) => s.border_b_2(),
                        (false, false) => s.border_l_2(),
                        (false, true) => s.border_r_2(),
                    }
                })
                .on_drop(cx.listener(move |app, carry: &Carry, w, cx| {
                    app.drop_on_bar(carry, side, &spot, w, cx);
                }))
        };
        vec![half(false), half(true)]
    }

    /// An icon or a name that can be dragged, and that takes others beside it.
    pub(super) fn carried_item(
        &self,
        item: Stateful<Div>,
        id: &str,
        side: Side,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let item = item
            .relative()
            .children(self.item_targets(id, side, cx))
            .children(self.noted(format!("bar-{id}")))
            .map(|s| self.container_rests(s, id, cx));
        self.carried_title(item, id, cx)
    }

    /// The title of a side bar stands for its container.
    pub(super) fn carried_title(
        &self,
        title: Stateful<Div>,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let subject = Subject::Container(id.to_owned());
        source(title, subject, self.place_name(id), cx)
    }

    /// The header of a view. What Explorer and the like have of their own
    /// stays there.
    pub(super) fn carried_view(
        &self,
        head: Stateful<Div>,
        view: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let layout = &self.view_locations;
        if layout.contribution(view).is_none() || layout.fixed(view) {
            return head;
        }
        let head = head.children(self.noted(format!("head-{view}")));
        source(
            head,
            Subject::View(view.to_owned()),
            self.view_title(view),
            cx,
        )
    }

    /// The room behind the last icon or name.
    pub(super) fn bar_rest(&self, side: Side, cx: &mut Context<Self>) -> Option<Div> {
        self.carried(cx)?;
        let line = rgb(self.drop_line(side, cx));
        let down = self.bar_down(side);
        let rest = div()
            .flex_1()
            .self_stretch()
            .map(|s| match down {
                true => s.min_h(px(12.)),
                false => s.min_w(px(12.)),
            })
            .drag_over::<Carry>(move |s, _, _, _| {
                let s = s.border_color(line);
                if down { s.border_t_2() } else { s.border_l_2() }
            })
            .on_drop(cx.listener(move |app, carry: &Carry, w, cx| {
                app.drop_on_bar(carry, side, &Spot::End, w, cx);
            }));
        Some(
            rest.relative()
                .children(self.noted(format!("bar-rest-{side:?}"))),
        )
    }

    /// Workflows ask where something is.
    pub(super) fn noted(&self, _name: String) -> Option<gpui::AnyElement> {
        #[cfg(feature = "smoke")]
        {
            let all = self.view_locations.panes.bounds.clone();
            let note = move |bounds, _: &mut Window, _: &mut gpui::App| {
                all.borrow_mut().insert(_name.clone(), bounds);
            };
            let canvas = gpui::canvas(note, |_, _, _, _| {}).absolute().size_full();
            Some(canvas.into_any_element())
        }
        #[cfg(not(feature = "smoke"))]
        None
    }

    fn drop_color(side: Side, cx: &gpui::App) -> gpui::Rgba {
        let key = match side {
            Side::Panel => "panelSection.dropBackground",
            _ => "sideBar.dropBackground",
        };
        gpui::rgba(theme::ink(cx, key, 0x53595d80, 0x2677cb2e))
    }

    /// Where a view of a container takes others: before and after it. Without
    /// a view, the whole container takes them.
    pub(super) fn pane_targets(
        &self,
        place: &str,
        view: Option<&str>,
        across: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let Some(subject) = self.carried(cx).filter(|it| self.joins(it, place)) else {
            return vec![];
        };
        let spots = match (view, subject) {
            (Some(view), Subject::View(own)) if own == view => return vec![],
            (Some(view), _) => vec![Spot::Before(view.into()), Spot::After(view.into())],
            (None, Subject::View(own)) if self.view_locations.place(own) == place => {
                return vec![];
            }
            (None, _) => vec![Spot::End],
        };
        let back = Self::drop_color(self.view_locations.container_side(place), cx);
        let target = |spot: Spot| {
            let place = place.to_owned();
            div()
                .absolute()
                .map(|s| match (&spot, across) {
                    (Spot::End, _) => s.inset_0(),
                    (Spot::Before(_), true) => s.top_0().bottom_0().left_0().w(relative(0.5)),
                    (Spot::After(_), true) => s.top_0().bottom_0().right_0().w(relative(0.5)),
                    (Spot::Before(_), false) => s.left_0().right_0().top_0().h(relative(0.5)),
                    (Spot::After(_), false) => s.left_0().right_0().bottom_0().h(relative(0.5)),
                })
                .children(webview_cutout(cx))
                .drag_over::<Carry>(move |s, _, _, _| s.bg(back))
                .on_drop(cx.listener(move |app, carry: &Carry, w, cx| {
                    if carry.owner == cx.entity_id() {
                        app.drop_views(&carry.subject, &place, &spot, w, cx);
                    }
                }))
        };
        spots.into_iter().map(target).collect()
    }

    /// A part without containers takes everything.
    pub(super) fn empty_part(&self, side: Side, cx: &mut Context<Self>) -> Div {
        let back = Self::drop_color(side, cx);
        col()
            .flex_1()
            .size_full()
            .p(px(14.))
            .text_color(rgb(theme::palette(cx).dim))
            .text_size(px(12.))
            .child(say("Drag a view here to display."))
            .relative()
            .children(self.noted(format!("part-{side:?}")))
            .drag_over::<Carry>(move |s, _, _, _| s.bg(back))
            .on_drop(cx.listener(move |app, carry: &Carry, w, cx| {
                app.drop_on_bar(carry, side, &Spot::End, w, cx);
            }))
    }

    /// The containers in a side bar's row of icons.
    pub(super) fn bar_containers(&self, side: Side) -> impl Iterator<Item = Container> {
        self.bar(side).into_iter().map(Container::of)
    }
}
