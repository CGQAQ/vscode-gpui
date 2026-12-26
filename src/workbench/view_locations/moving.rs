//! Moving views and containers: what the parts go on with, the lists to pick
//! from, and the commands.
use super::*;
use gpui::App;

pub(in crate::workbench) const MOVE: &str = "workbench.action.moveView";
pub(in crate::workbench) const FOCUSED: &str = "workbench.action.moveFocusedView";
pub(in crate::workbench) const RESET: &str = "workbench.action.resetViewLocations";
pub(in crate::workbench) const RESET_FOCUSED: &str = "workbench.action.resetFocusedViewLocation";
pub(in crate::workbench) const PANEL_TO_SECONDARY: &str =
    "workbench.action.movePanelToSecondarySideBar";
pub(in crate::workbench) const SECONDARY_TO_PANEL: &str =
    "workbench.action.moveSecondarySideBarToPanel";
pub(in crate::workbench) const MOVE_UP: &str = "views.moveViewUp";
pub(in crate::workbench) const MOVE_DOWN: &str = "views.moveViewDown";
pub(in crate::workbench) const MOVE_LEFT: &str = "views.moveViewLeft";
pub(in crate::workbench) const MOVE_RIGHT: &str = "views.moveViewRight";

/// What moves. The content of Explorer and the like goes with its container.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Subject {
    View(String),
    Container(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum To {
    /// A place of its own.
    New(Side),
    Container(String),
}

pub(in crate::workbench) struct Entry<T> {
    value: T,
    title: String,
    group: String,
}

pub(in crate::workbench) enum Menu {
    Sources(Vec<Entry<Subject>>),
    Target(Subject, Vec<Entry<To>>),
}

impl Menu {
    pub fn prompt(&self) -> &str {
        match self {
            Self::Sources(_) => "Select a View to Move",
            Self::Target(..) => "Select a Destination for the View",
        }
    }

    fn rows(&self) -> Vec<(&str, &str)> {
        fn row<T>(entry: &Entry<T>) -> (&str, &str) {
            (&entry.title, &entry.group)
        }
        match self {
            Self::Sources(items) => items.iter().map(row).collect(),
            Self::Target(_, items) => items.iter().map(row).collect(),
        }
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (ix, (title, _)) in self.rows().into_iter().enumerate() {
            add(ix, title, "");
        }
    }

    /// The heading above a row, if it is the first one of its group.
    pub fn group(&self, row: usize) -> Option<String> {
        let rows = self.rows();
        let (_, group) = rows.get(row)?;
        let before = row.checked_sub(1).map(|row| rows[row].1);
        (!group.is_empty() && before != Some(group)).then(|| group.to_string())
    }

    pub fn submit(
        self,
        index: Option<usize>,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let Some(row) = index else { return };
        match self {
            Self::Sources(items) => {
                if let Some(item) = items.into_iter().nth(row) {
                    app.ask_place(item.value, w, cx);
                }
            }
            Self::Target(subject, items) => {
                if let Some(item) = items.into_iter().nth(row) {
                    app.relocate(&subject, &item.value, w, cx);
                }
            }
        }
    }
}

impl Workbench {
    /// The container that a part shows, or comes back to.
    pub(in crate::workbench) fn shown_place(&self, side: Side) -> Option<String> {
        if let Some(view) = self.side_view(side) {
            return Some(self.view_locations.place(view));
        }
        if side == Side::Panel && self.bottom != Bottom::Views {
            return Some(self.bottom.container().to_owned());
        }
        self.shown_builtin(side)
            .map(|kind| kind.container().to_owned())
    }

    pub(in crate::workbench) fn open_side(&mut self, side: Side, open: bool) {
        match side {
            Side::Primary => self.sidebar_visible = open,
            Side::Secondary => self.secondary.visible = open,
            Side::Panel => self.bottom_visible = open,
        }
    }

    /// Nothing is left in a part. It doesn't come back after Zen Mode either.
    pub(super) fn close_side(&mut self, side: Side) {
        self.open_side(side, false);
        if let Some(before) = &mut self.zen.before {
            match side {
                Side::Primary => before.sidebar = false,
                Side::Secondary => before.secondary = false,
                Side::Panel => before.bottom = false,
            }
        }
    }

    /// Select a container in a part, which may be closed.
    pub(super) fn choose_container(&mut self, side: Side, id: Option<&str>) {
        let kind = id.and_then(Builtin::named);
        let stack = id
            .filter(|_| kind.is_none())
            .map(|id| self.stack_named(id).unwrap_or_else(|| Stack::alone(id)));
        let view = stack.and_then(|stack| self.view_locations.entry(&stack));
        match side {
            Side::Primary => {
                self.sidebar = match kind {
                    Some(kind) => kind.sidebar(),
                    None if view.is_some() => Sidebar::Views,
                    None => Sidebar::Empty,
                };
            }
            Side::Secondary => self.view_locations.native.secondary = kind,
            Side::Panel => {
                let tab = id.and_then(Bottom::named);
                let tab = tab.filter(|tab| self.view_locations.plain(*tab));
                self.view_locations.native.panel = kind;
                self.bottom = tab.unwrap_or(Bottom::Views);
            }
        }
        self.choose_view(side, view);
    }

    /// After a change of places, each part goes on with what it showed. If
    /// that has left, it shows its first container, or closes without any.
    pub(super) fn rearrange(
        &mut self,
        change: impl FnOnce(&mut Locations),
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let before = Side::ALL.map(|side| self.shown_place(side));
        change(&mut self.view_locations);
        for kind in Builtin::ALL {
            self.view_locations.panes.add(kind.content(), cx);
        }
        for record in &self.view_locations.available {
            self.view_locations.panes.add(&record.key.id, cx);
        }
        for (side, shown) in Side::ALL.into_iter().zip(before) {
            if side == Side::Primary && self.sidebar == Sidebar::Hierarchy {
                continue;
            }
            // A part may have shown nothing yet, or wait for an extension.
            let waits = self.view_locations.waiting.is_some();
            if shown.is_none() && (waits || !self.side_open(side)) {
                continue;
            }
            let places = self.places(side);
            let kept = shown.filter(|id| places.contains(id));
            let next = kept.or_else(|| self.first_place(side));
            let keyboard = self.side_focus(side).contains_focused(w, cx);
            self.choose_container(side, next.as_deref());
            if next.is_none() && !waits {
                self.close_side(side);
                if keyboard {
                    cx.defer_here(w, |app, w, cx| app.focus_editor(w, cx));
                }
            }
        }
        let layout = &self.view_locations;
        self.secondary.views = (layout.available.iter())
            .filter(|record| layout.side(&record.key.id) == Side::Secondary)
            .map(|record| record.view.clone())
            .collect();
        self.reveal_secondary_tab();
        self.sync_terminal_selection();
        cx.notify();
    }

    /// Check what the parts show, for example after a folder was opened.
    pub(in crate::workbench) fn rearrange_views(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.rearrange(|_| {}, w, cx);
    }

    fn part_name(&self, side: Side, place: &str) -> String {
        format!("{} / {place}", side.label())
    }

    /// Everything that can move, by its place.
    fn sources(&self) -> Vec<Entry<Subject>> {
        let mut items = vec![];
        for side in [Side::Primary, Side::Panel, Side::Secondary] {
            for id in self.places(side) {
                let name = self.place_name(&id);
                if Builtin::named(&id).is_some() {
                    items.push(Entry {
                        value: Subject::Container(id.clone()),
                        title: name.clone(),
                        group: side.label().into(),
                    });
                }
                let kind = Builtin::named(&id);
                for inner in kind
                    .iter()
                    .flat_map(|kind| self.view_locations.inside(*kind))
                    .filter(|inner| !inner.fixed())
                {
                    items.push(Entry {
                        value: Subject::View(inner.view().into()),
                        title: inner.title().into(),
                        group: self.part_name(side, &name),
                    });
                }
                for view in self.view_locations.stack(&id).views {
                    let layout = &self.view_locations;
                    if layout.record(&view).is_some() && !layout.fixed(&view) {
                        items.push(Entry {
                            title: self.view_title(&view),
                            value: Subject::View(view),
                            group: self.part_name(side, &name),
                        });
                    }
                }
            }
        }
        items
    }

    /// Where a view can go. New places come first, as in VS Code.
    fn targets(&self, subject: &Subject) -> Vec<Entry<To>> {
        let layout = &self.view_locations;
        let (current, alone) = match subject {
            Subject::View(view) => {
                let place = layout.place(view);
                let alone =
                    Builtin::named(&place).is_none() && layout.stack(&place).views.len() < 2;
                (place, alone)
            }
            Subject::Container(id) => (id.clone(), true),
        };
        let now = layout.container_side(&current);
        let mut items = vec![];
        for (side, title) in [
            (Side::Panel, "New Panel Entry"),
            (Side::Primary, "New Side Bar Entry"),
            (Side::Secondary, "New Secondary Side Bar Entry"),
        ] {
            if !(alone && now == side) {
                items.push(Entry {
                    value: To::New(side),
                    title: title.into(),
                    group: String::new(),
                });
            }
        }
        if matches!(subject, Subject::Container(_)) {
            return items;
        }
        for side in [Side::Primary, Side::Panel, Side::Secondary] {
            for id in self.places(side) {
                if id != current && layout.takes_views(&id) {
                    items.push(Entry {
                        title: self.place_name(&id),
                        value: To::Container(id),
                        group: side.label().into(),
                    });
                }
            }
        }
        items
    }

    pub(super) fn ask_place(&mut self, subject: Subject, w: &mut Window, cx: &mut Context<Self>) {
        let targets = self.targets(&subject);
        let menu = Menu::Target(subject, targets);
        self.pick(Picker::ViewLocation(Box::new(menu)), w, cx);
    }

    fn relocate(&mut self, subject: &Subject, to: &To, w: &mut Window, cx: &mut Context<Self>) {
        match (subject, to) {
            (Subject::Container(id), To::New(side)) => self.move_container(id, *side, w, cx),
            (Subject::Container(_), To::Container(_)) => {}
            (Subject::View(view), to) => {
                self.move_views(std::slice::from_ref(view), to, &Spot::End, w, cx);
            }
        }
    }

    /// The views go to the same place, one after the other. `spot` is among
    /// the containers of a bar or the views of a container.
    pub(in crate::workbench) fn move_views(
        &mut self,
        views: &[String],
        to: &To,
        spot: &Spot,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let layout = &self.view_locations;
        let gone = matches!(to, To::Container(to) if !layout.takes_views(to));
        let homes: Option<Vec<_>> = (views.iter())
            .map(|id| Some((id, layout.home(layout.record(id)?).to_owned())))
            .collect();
        let homes = homes.filter(|homes| !homes.is_empty());
        let Some(homes) = homes.filter(|_| !gone && !self.folder_changes.pending) else {
            return self.message("info", "This view changed. Select it again.", cx);
        };
        if !views.iter().all(|id| self.may_show(id, cx)) {
            return;
        }
        let usual = match to {
            To::New(side) => self.usual_places(*side),
            To::Container(id) => self.view_locations.stack(id).views,
        };
        let change = |places: &mut Places| {
            let place = match to {
                To::New(side) => places.make(*side),
                To::Container(id) => id.clone(),
            };
            let mut spot = spot.clone();
            for (id, home) in &homes {
                places.move_view(id, &place, home);
                // Home, it returns to where it usually is.
                if let To::Container(_) = to
                    && (spot != Spot::End || place != *home)
                {
                    places.sort(id, &place, &spot, &usual);
                    spot = Spot::After(id.to_string());
                }
            }
            if let To::New(side) = to {
                places.put(&place, *side, &spot, &usual);
            }
        };
        self.change_places(change, w, cx);
        for id in &views[1..] {
            self.hide_view(id, false, cx);
            self.view_locations.collapse(id, false);
        }
        self.present_view(&views[0], false, w, cx);
    }

    /// Return a view to its own container.
    pub(super) fn reset_view(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let layout = &self.view_locations;
        if !layout.moved_away(id) || !self.may_show(id, cx) {
            return;
        }
        let layout = &self.view_locations;
        let home = layout
            .record(id)
            .map(|record| layout.home(record).to_owned());
        let Some(home) = home else { return };
        // Nobody can see where an empty container is. It starts again too.
        let empty =
            Builtin::named(&home).is_none() && layout.shown(&layout.stack(&home)).is_empty();
        let usual = layout.usual_side(&home);
        let change = |places: &mut Places| {
            if empty {
                places.move_container(&home, usual, usual);
            }
            places.move_view(id, &home, &home);
        };
        self.change_places(change, w, cx);
        self.present_view(id, false, w, cx);
    }

    pub(in crate::workbench) fn move_container(
        &mut self,
        id: &str,
        to: Side,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let layout = &self.view_locations;
        if self.folder_changes.pending || layout.container_side(id) == to {
            return;
        }
        self.put_container(id, to, None, w, cx);
    }

    /// Put a container among the others of a bar, and open it. Without a spot
    /// it goes where VS Code puts it, or to where it was at first.
    pub(in crate::workbench) fn put_container(
        &mut self,
        id: &str,
        to: Side,
        spot: Option<Spot>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.folder_changes.pending {
            return;
        }
        let usual_side = self.view_locations.usual_side(id);
        let usual = self.usual_places(to);
        let ranks = self.view_locations.ranks();
        let change = |places: &mut Places| {
            places.move_container(id, to, usual_side);
            match &spot {
                Some(spot) => places.put(id, to, spot, &usual),
                None if to == usual_side => places.unplace(id),
                None => places.enter(id, to, &usual, &ranks),
            }
        };
        self.change_places(change, w, cx);
        self.show_stack(id, w, cx);
    }

    /// The view that is alone in a place that isn't its own.
    fn guest_alone(&self, container: &str) -> Option<String> {
        let views = self.view_locations.stack(container).views;
        let [view] = views.as_slice() else {
            return None;
        };
        (self.view_locations.moved_away(view) && Builtin::named(container).is_none())
            .then(|| view.clone())
    }

    pub(in crate::workbench) fn can_reset(&self, container: &str) -> bool {
        let layout = &self.view_locations;
        self.guest_alone(container).is_some()
            || (layout.takes_views(container) || Builtin::named(container).is_some())
                && !layout.places.is_made(container)
                && layout.container_side(container) != layout.usual_side(container)
    }

    pub(super) fn reset_container(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match self.guest_alone(id) {
            Some(view) => self.reset_view(&view, w, cx),
            None => self.move_container(id, self.view_locations.usual_side(id), w, cx),
        }
    }

    /// All containers of one part go to another one.
    fn move_side(&mut self, from: Side, to: Side, w: &mut Window, cx: &mut Context<Self>) {
        let layout = &self.view_locations;
        let mut all = layout.all_places();
        all.extend(Builtin::ALL.map(Builtin::container));
        let here: Vec<_> = (all.into_iter())
            .filter(|id| layout.container_side(id) == from)
            .map(|id| (id.to_owned(), layout.usual_side(id)))
            .collect();
        if here.is_empty() || self.folder_changes.pending {
            return;
        }
        let shown = self.shown_place(from).filter(|_| self.side_open(from));
        let first = self.places(to).is_empty();
        let bar = self.usual_places(to);
        let ranks = self.view_locations.ranks();
        let change = |places: &mut Places| {
            for (id, usual) in &here {
                places.move_container(id, to, *usual);
                match *usual == to {
                    true => places.unplace(id),
                    false => places.enter(id, to, &bar, &ranks),
                }
            }
        };
        self.change_places(change, w, cx);
        self.open_side(to, true);
        match shown.filter(|_| first) {
            Some(shown) => self.show_stack(&shown, w, cx),
            None => {
                self.rearrange(|_| {}, w, cx);
                self.load_views();
                self.sync_panels();
            }
        }
    }

    /// What someone works with, or the last one that is still on the screen.
    fn focused_subject(&self, w: &Window, cx: &App) -> Option<Subject> {
        if let Some(inner) = self.focused_inner(w, cx) {
            return Some(Subject::View(inner.view().into()));
        }
        let shown = self.shown_subjects();
        let with = |side| self.side_focus(side).contains_focused(w, cx);
        let here = shown.iter().rfind(|(side, _)| with(*side));
        here.or(shown.last()).map(|(_, subject)| subject.clone())
    }

    /// The views on the screen. The one that was used last is at the end.
    fn shown_subjects(&self) -> Vec<(Side, Subject)> {
        let layout = &self.view_locations;
        let mut shown = vec![];
        for side in Side::ALL.into_iter().filter(|side| self.side_open(*side)) {
            if let Some(kind) = self.shown_builtin(side) {
                shown.push((side, Subject::Container(kind.container().into())));
                let guest = self.last_guest(kind).map(str::to_owned);
                shown.extend(guest.map(|view| (side, Subject::View(view))));
            } else {
                let tab = (side == Side::Panel && self.bottom != Bottom::Views)
                    .then(|| self.bottom.view());
                let view = self.side_view(side).or(tab);
                let view = view.filter(|view| layout.record(view).is_some());
                shown.extend(view.map(|view| (side, Subject::View(view.into()))));
            }
        }
        shown.sort_by_key(|(_, subject)| match subject {
            Subject::Container(id) => {
                (layout.native.last).is_some_and(|kind| kind.container() == id)
            }
            Subject::View(id) => layout.last.as_ref().is_some_and(|key| key.id == *id),
        });
        shown
    }

    fn show_subject(
        &mut self,
        subject: &Subject,
        preserve: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match subject {
            Subject::View(id) => self.present_view(id, preserve, w, cx),
            Subject::Container(id) if preserve => {
                let side = self.view_locations.container_side(id);
                self.choose_container(side, Some(id));
                self.open_side(side, true);
            }
            Subject::Container(id) => self.show_stack(id, w, cx),
        }
    }

    fn reset_places(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.folder_changes.pending {
            return;
        }
        let focused = self.focused_subject(w, cx);
        let shown = self.shown_subjects();
        if let Some(saved) = &mut self.view_locations.waiting {
            *saved = Default::default();
        }
        self.change_places(Places::clear, w, cx);
        // What was on the screen stays there. If two of them share a part
        // again, the one with the keyboard wins. The extensions hear about
        // the views just once.
        self.view_locations.batching = true;
        let side = |app: &Self, subject: &Subject| match subject {
            Subject::View(id) => app.view_locations.side(id),
            Subject::Container(id) => app.view_locations.container_side(id),
        };
        let last = focused.as_ref().map(|subject| side(self, subject));
        for (_, subject) in shown {
            if last != Some(side(self, &subject)) {
                self.show_subject(&subject, true, w, cx);
            }
        }
        if let Some(subject) = focused {
            self.show_subject(&subject, false, w, cx);
        }
        self.view_locations.batching = false;
        self.load_views();
        self.sync_panels();
        cx.notify();
    }

    pub(in crate::workbench) fn view_location_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            RESET => self.reset_places(w, cx),
            MOVE => {
                let menu = Menu::Sources(self.sources());
                self.pick(Picker::ViewLocation(Box::new(menu)), w, cx);
            }
            MOVE_UP | MOVE_DOWN | MOVE_LEFT | MOVE_RIGHT => self.step_view(id, w, cx),
            FOCUSED | RESET_FOCUSED => match self.focused_subject(w, cx) {
                None => self.message("info", "There is no view currently focused.", cx),
                Some(Subject::View(view)) if id == FOCUSED && self.view_locations.fixed(&view) => {
                    self.message("error", "The currently focused view is not movable.", cx)
                }
                Some(subject) if id == FOCUSED => self.ask_place(subject, w, cx),
                Some(Subject::View(view)) if self.view_locations.moved_away(&view) => {
                    self.reset_view(&view, w, cx)
                }
                Some(Subject::View(_)) => {}
                Some(Subject::Container(id)) => self.reset_container(&id, w, cx),
            },
            PANEL_TO_SECONDARY => self.move_side(Side::Panel, Side::Secondary, w, cx),
            SECONDARY_TO_PANEL => self.move_side(Side::Secondary, Side::Panel, w, cx),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heading_stands_above_the_first_row_of_its_group() {
        let entry = |title: &str, group: &str| Entry {
            value: To::Container(title.into()),
            title: title.into(),
            group: group.into(),
        };
        let menu = Menu::Target(
            Subject::View("one".into()),
            vec![
                entry("New Panel Entry", ""),
                entry("Explorer", "Side Bar"),
                entry("Search", "Side Bar"),
                entry("Terminal", "Panel"),
            ],
        );
        let groups: Vec<_> = (0..4)
            .map(|row| menu.group(row).unwrap_or_default())
            .collect();
        assert_eq!(groups, ["", "Side Bar", "", "Panel"]);
        let mut rows = vec![];
        menu.choices(|ix, title, _| rows.push(format!("{ix} {title}")));
        assert_eq!(rows[3], "3 Terminal");
    }
}
