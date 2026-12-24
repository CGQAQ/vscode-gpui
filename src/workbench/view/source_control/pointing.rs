//! Where the card of a commit is, and how long. It is beside its list, so that
//! the pointer can go on to other rows, or into the card.
use super::{commit_card::CommitCard, *};
use crate::workbench::{source_control::cards::Subject, view::hover_card::Look};
use gpui::{Anchor, anchored, deferred};

/// The way from a row to its card can take this long.
const STAY: Duration = Duration::from_millis(300);

/// A list, and the commit of a row in it.
type Spot = (&'static str, SharedString);

#[derive(Default)]
pub(in crate::workbench) struct Pointing {
    card: Option<(Spot, Entity<CommitCard>)>,
    /// The list is at the right edge of the window.
    is_left: bool,
    on_row: bool,
    on_card: bool,
    next: Option<(Spot, Task<()>)>,
    leaves: Option<Task<()>>,
}

impl Workbench {
    fn point_at_commit(
        &mut self,
        spot: Spot,
        find: impl Fn(&Self) -> Option<Subject> + 'static,
        entered: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.git_api.cards.pointing;
        let is_own = state.card.as_ref().is_some_and(|(own, _)| *own == spot);
        state.on_row = entered && is_own;
        if !entered || is_own {
            // This row can say that the pointer left after the next one has said
            // that it came.
            state.next.take_if(|(next, _)| entered || *next == spot);
            return self.settle_card(cx);
        }
        // From one card to the next there is nothing to wait for.
        let wait = match state.card {
            Some(_) => Duration::ZERO,
            None => tip_delay::delay(),
        };
        let place = spot.clone();
        let show = cx.spawn_in(w, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update_here(cx, |app, w, cx| {
                let card = find(app).map(|subject| CommitCard::new(subject, app, cx));
                app.git_api.cards.pointing = Pointing {
                    card: card.map(|card| (place, card)),
                    is_left: w.mouse_position().x * 2. > w.viewport_size().width,
                    on_row: true,
                    ..Default::default()
                };
                cx.notify();
            });
        });
        state.next = Some((spot, show));
        self.settle_card(cx);
    }

    /// Take the card away when the pointer is neither there nor on its row.
    fn settle_card(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.git_api.cards.pointing;
        if state.card.is_none() || state.on_row || state.on_card {
            state.leaves = None;
        } else if state.leaves.is_none() {
            state.leaves = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STAY).await;
                let _ = this.update(cx, |app, cx| {
                    app.git_api.cards.pointing.card = None;
                    cx.notify();
                });
            }));
        }
    }

    pub(in crate::workbench) fn hide_card(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.git_api.cards.pointing;
        if state.card.is_some() || state.next.is_some() {
            *state = Default::default();
            cx.notify();
        }
    }

    /// Show a card beside the list while the pointer rests on this row.
    pub(in crate::workbench) fn card_beside(
        &self,
        line: Stateful<Div>,
        spot: (&'static str, SharedString),
        find: impl Fn(&Self) -> Option<Subject> + Clone + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let state = &self.git_api.cards.pointing;
        let card = state.card.as_ref().filter(|(own, _)| *own == spot);
        let card = card.map(|(_, card)| {
            let look = Look::new(cx);
            let frame = div()
                .id("commit-card-frame")
                .occlude()
                .children(webview_cutout(cx))
                .on_hover(cx.listener(|app, entered: &bool, _, cx| {
                    app.git_api.cards.pointing.on_card = *entered;
                    app.settle_card(cx);
                }))
                .px(px(8.))
                .border_1()
                .border_color(rgb(look.border))
                .rounded(px(5.))
                .bg(rgb(look.back))
                .raised(theme::palette(cx))
                .child(card.clone());
            let anchor = match state.is_left {
                true => Anchor::TopRight,
                false => Anchor::TopLeft,
            };
            let place = anchored().anchor(anchor);
            let place = place.snap_to_window_with_margin(px(4.)).child(frame);
            div()
                .absolute()
                .top_0()
                .map(|s| match state.is_left {
                    true => s.left_0(),
                    false => s.right_0(),
                })
                .child(deferred(place).with_priority(2))
        });
        line.on_hover(cx.listener(move |app, entered: &bool, w, cx| {
            app.point_at_commit(spot.clone(), find.clone(), *entered, w, cx);
        }))
        // Before a menu opens.
        .capture_any_mouse_down(cx.listener(|app, _, _, cx| app.hide_card(cx)))
        .on_scroll(cx.listener(|app, _, _, cx| app.hide_card(cx)))
        .children(card)
    }
}
