//! The order of the bars, containers that someone hid there, and their numbers.
use super::*;
use gpui::App;
use std::time::Duration;

/// How long someone waits above an icon until it opens.
const HOVER: Duration = Duration::from_millis(800);

impl Locations {
    pub(in crate::workbench) fn pinned(&self, container: &str) -> bool {
        self.places.pinned(container)
    }

    /// Whether a container shows a number.
    pub(in crate::workbench) fn counts(&self, container: &str) -> bool {
        self.places.counts(container)
    }

    /// The numbers by which VS Code sorts a container into another bar. One
    /// that was made for a view has none.
    pub(super) fn ranks(&self) -> BTreeMap<String, usize> {
        let mut next =
            BTreeMap::from([(Side::Primary, 7), (Side::Panel, 6), (Side::Secondary, 101)]);
        let added = self.containers.iter().filter_map(|container| {
            let next = next.get_mut(&self.usual_side(&container.id))?;
            let rank = *next;
            *next += 1;
            Some((container.id.clone(), rank))
        });
        let builtin = Builtin::ALL.map(|kind| (kind.container().to_owned(), kind.rank()));
        let tabs = Bottom::TABS.into_iter();
        let tabs = tabs.filter_map(|tab| Some((tab.container().to_owned(), tab.rank()?)));
        let mut ranks: BTreeMap<_, _> = added.chain(builtin).chain(tabs).collect();
        if let Some(rank) = ranks.get_mut(REMOTE) {
            *rank = 5;
        }
        ranks
    }
}

impl Workbench {
    /// The containers of a part in the order that its bar has at first.
    pub(super) fn usual_places(&self, side: Side) -> Vec<String> {
        let builtin = self.view_locations.builtins_at(side);
        let builtin = builtin.map(|kind| kind.container().to_owned());
        let stacks = self.stacks(side).into_iter().map(|stack| stack.id);
        match side {
            Side::Panel => {
                let (tabs, others): (Vec<_>, Vec<_>) =
                    stacks.partition(|id| Bottom::named(id).is_some());
                tabs.into_iter().chain(builtin).chain(others).collect()
            }
            _ => {
                // Remote Explorer has its place among the containers of Code itself.
                let (remote, others): (Vec<_>, Vec<_>) = stacks.partition(|id| id == REMOTE);
                let (first, last): (Vec<_>, Vec<_>) =
                    builtin.partition(|id| id != Builtin::Testing.container());
                (first.into_iter().chain(remote))
                    .chain(last)
                    .chain(others)
                    .collect()
            }
        }
    }

    /// The containers of a part in the order of its bar, also hidden ones.
    pub(in crate::workbench) fn places(&self, side: Side) -> Vec<String> {
        let usual = self.usual_places(side);
        self.view_locations.places.in_bar(side, usual)
    }

    /// What the bar of a part shows. A hidden container is there as long as it
    /// is open.
    pub(in crate::workbench) fn bar(&self, side: Side) -> Vec<String> {
        let shown = self.shown_place(side).filter(|_| self.side_open(side));
        let mut all = self.places(side);
        all.retain(|id| self.view_locations.pinned(id) || shown.as_ref() == Some(id));
        all
    }

    /// The container that a part opens if it doesn't know a better one.
    pub(in crate::workbench) fn first_place(&self, side: Side) -> Option<String> {
        let first = self.bar(side).into_iter().next();
        first.or_else(|| self.places(side).into_iter().next())
    }

    /// The last icon of a bar has to stay.
    pub(in crate::workbench) fn can_unpin(&self, id: &str) -> bool {
        let side = self.view_locations.container_side(id);
        let mut others = self.places(side).into_iter().filter(|other| other != id);
        others.any(|other| self.view_locations.pinned(&other))
    }

    /// Show a container in its part, which may be closed, and leave the
    /// keyboard in that part if it was there.
    pub(super) fn turn_to(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let side = self.view_locations.container_side(id);
        let keyboard = self.side_focus(side).contains_focused(w, cx);
        self.choose_container(side, Some(id));
        self.reveal_secondary_tab();
        self.sync_terminal_selection();
        self.load_views();
        self.sync_panels();
        if keyboard {
            w.focus(&self.side_focus(side).clone(), cx);
        }
        cx.notify();
    }

    /// What the part goes on with when its container is hidden from the bar.
    /// VS Code prefers these two.
    fn after_hidden(&self, side: Side, id: &str) -> Option<String> {
        let usual = match side {
            Side::Primary => Builtin::Explorer.container(),
            Side::Panel => Bottom::Terminal.container(),
            Side::Secondary => "",
        };
        let mut bar = self.bar(side);
        bar.retain(|other| other != id);
        let at = bar.iter().position(|other| other == usual).unwrap_or(0);
        (at < bar.len()).then(|| bar.swap_remove(at))
    }

    pub(super) fn hide_container(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_unpin(id) {
            return;
        }
        let side = self.view_locations.container_side(id);
        let shown = self.shown_place(side).as_deref() == Some(id);
        self.change_places(|places| places.pin(id, false), w, cx);
        if shown && let Some(next) = self.after_hidden(side, id) {
            self.turn_to(&next, w, cx);
        }
    }

    pub(super) fn keep_container(&mut self, id: &str, w: &Window, cx: &mut Context<Self>) {
        self.change_places(|places| places.pin(id, true), w, cx);
    }

    /// Someone waits with a view above an icon. Show what is behind it.
    pub(in crate::workbench) fn hover_container(
        &mut self,
        id: &str,
        inside: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let hover = &mut self.view_locations.panes.hover;
        let here = hover.as_ref().is_some_and(|(at, _)| at == id);
        if !inside {
            if here {
                *hover = None;
            }
            return;
        }
        let side = self.view_locations.container_side(id);
        let shown = self.side_open(side) && self.shown_place(side).as_deref() == Some(id);
        if here || shown {
            return;
        }
        let at = id.to_owned();
        let wait = cx.spawn_in(w, async move |app, cx| {
            cx.background_executor().timer(HOVER).await;
            let _ = app.update_here(cx, |app, w, cx| {
                if cx.has_active_drag() {
                    let side = app.view_locations.container_side(&at);
                    app.open_side(side, true);
                    app.turn_to(&at, w, cx);
                }
            });
        });
        self.view_locations.panes.hover = Some((id.to_owned(), wait));
    }

    /// The views that someone drags, if they can join a container.
    pub(in crate::workbench) fn joins(&self, subject: &Subject, place: &str) -> bool {
        let layout = &self.view_locations;
        let fits = match subject {
            Subject::View(_) => true,
            Subject::Container(id) => id != place && Builtin::named(id).is_none(),
        };
        fits && layout.takes_views(place)
    }

    /// Something was dropped among the views of a container.
    pub(in crate::workbench) fn drop_views(
        &mut self,
        subject: &Subject,
        place: &str,
        spot: &Spot,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.joins(subject, place) {
            return;
        }
        let views = match subject {
            Subject::View(id) if self.view_locations.place(id) == place => {
                return self.sort_view(id, spot, w, cx);
            }
            Subject::View(id) => vec![id.clone()],
            Subject::Container(id) => self.view_locations.stack(id).views,
        };
        let to = To::Container(place.to_owned());
        self.move_views(&views, &to, spot, w, cx);
    }

    /// Move a view among the others in its container.
    fn sort_view(&mut self, view: &str, spot: &Spot, w: &mut Window, cx: &mut Context<Self>) {
        let place = self.view_locations.place(view);
        let now = self.view_locations.stack(&place).views;
        self.change_places(|places| places.sort(view, &place, spot, &now), w, cx);
        self.sync_panels();
    }

    /// The keys that move the view with the keyboard.
    pub(in crate::workbench) fn step_view(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.view_locations.panes.focused.clone() else {
            return;
        };
        let place = self.view_locations.place(&view);
        let shown = (self.view_locations).shown(&self.view_locations.stack(&place));
        let Some(at) = shown.iter().position(|other| *other == view) else {
            return;
        };
        let back = matches!(id, MOVE_UP | MOVE_LEFT);
        let spot = match back {
            true => (at.checked_sub(1)).map(|at| Spot::Before(shown[at].clone())),
            false => shown.get(at + 1).cloned().map(Spot::After),
        };
        if let Some(spot) = spot {
            self.sort_view(&view, &spot, w, cx);
        }
    }

    /// What someone drags at this moment.
    pub(in crate::workbench) fn carried(&self, cx: &App) -> Option<&Subject> {
        let carried = self.view_locations.panes.carried.as_ref();
        carried.filter(|_| cx.has_active_drag())
    }
}
