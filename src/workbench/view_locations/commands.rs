use super::*;

pub(in crate::workbench) const MOVE: &str = "workbench.action.moveView";
pub(in crate::workbench) const FOCUSED: &str = "workbench.action.moveFocusedView";
pub(in crate::workbench) const RESET: &str = "workbench.action.resetViewLocations";

/// What the menu of a view does.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) enum PaneAction {
    /// Show or hide it.
    Toggle(String),
    Move(String, Side),
    /// Return it to the place that its extension chose.
    Reset(String),
}

#[derive(Clone)]
enum Subject {
    Builtin(Builtin),
    Extension(Key),
}

#[derive(Clone)]
pub(in crate::workbench) struct Choice {
    subject: Subject,
    side: Side,
    title: String,
}

pub(in crate::workbench) enum Menu {
    Sources(Vec<Choice>),
    Target(Choice),
}

impl Menu {
    pub fn prompt(&self) -> &str {
        match self {
            Self::Sources(_) => "Select a View to Move",
            Self::Target(_) => "Select a Destination for the View",
        }
    }
    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        match self {
            Self::Sources(items) => {
                for (i, item) in items.iter().enumerate() {
                    let origin = match &item.subject {
                        Subject::Builtin(_) => "Built-in".to_owned(),
                        Subject::Extension(key) => format!("{} · {}", key.owner, key.id),
                    };
                    add(i, &item.title, &format!("{} · {origin}", item.side.label()));
                }
            }
            Self::Target(item) => {
                for (i, side) in item.destinations().into_iter().enumerate() {
                    add(i, side.label(), &item.title);
                }
            }
        }
    }
    pub fn submit(
        self,
        index: Option<usize>,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        match (self, index) {
            (Self::Sources(items), Some(i)) => {
                if let Some(item) = items.into_iter().nth(i) {
                    app.pick(Picker::ViewLocation(Box::new(Self::Target(item))), w, cx);
                }
            }
            (Self::Target(item), Some(i)) => {
                if let Some(side) = item.destinations().get(i) {
                    item.relocate(*side, app, w, cx);
                }
            }
            _ => {}
        }
    }
}

impl Choice {
    /// Where the view can go. The panel has room for views of extensions.
    pub fn destinations(&self) -> Vec<Side> {
        let extension = matches!(self.subject, Subject::Extension(_));
        (Side::ALL.into_iter())
            .filter(|side| *side != self.side && (extension || *side != Side::Panel))
            .collect()
    }

    pub fn relocate(
        &self,
        to: Side,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let current = match &self.subject {
            Subject::Builtin(view) => app.view_locations.native.side(*view) == self.side,
            Subject::Extension(key) => app.view_locations.matching(key, self.side),
        };
        if !current || app.folder_changes.pending {
            app.message("info", "This view changed. Select it again.", cx);
            return;
        }
        match &self.subject {
            Subject::Builtin(view) => {
                if self.side == Side::Primary {
                    app.view_locations.native.moved.insert(*view);
                    app.sidebar = app.view_locations.primary_or_fallback(app.sidebar);
                    if app.sidebar == Sidebar::Empty {
                        app.sidebar_visible = false;
                    }
                } else {
                    app.view_locations.native.moved.remove(view);
                    if app.secondary_builtin() == Some(view.sidebar()) {
                        app.view_locations.select_secondary(None);
                        app.secondary.visible = false;
                    } else {
                        app.reveal_secondary_tab();
                    }
                }
                app.show_side(view.sidebar(), w, cx);
            }
            Subject::Extension(key) => {
                app.place_view(key.clone(), to, w, cx);
            }
        }
    }

    fn after_reset(&self, layout: &Locations) -> Side {
        match &self.subject {
            Subject::Extension(key) => layout.side(&key.id),
            Subject::Builtin(_) => Side::Primary,
        }
    }

    fn show(
        &self,
        app: &mut Workbench,
        preserve: bool,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        match &self.subject {
            Subject::Extension(key) => app.present_view(&key.id, preserve, w, cx),
            Subject::Builtin(view) if preserve => {
                app.view_locations.select_primary();
                app.sidebar = view.sidebar();
                app.sidebar_visible = true;
            }
            Subject::Builtin(view) => app.show_side(view.sidebar(), w, cx),
        }
    }
}

impl Workbench {
    fn place_view(&mut self, key: Key, side: Side, w: &mut Window, cx: &mut Context<Self>) {
        if !self.require_trust(cx) {
            return;
        }
        let id = key.id.clone();
        let leaving_secondary = self.secondary.selected.as_ref() == Some(&id);
        let before = Side::ALL.map(|side| self.shown_stack(side));
        self.view_locations.assign(key, side);
        self.keep_stacks(before);
        self.reconcile_sides();
        if leaving_secondary && self.secondary.selected.is_none() {
            self.secondary.visible = false;
        }
        self.present_view(&id, false, w, cx);
    }

    pub(in crate::workbench) fn pane_action(
        &mut self,
        action: &PaneAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            PaneAction::Toggle(view) if self.view_locations.hidden(view) => {
                self.present_view(view, false, w, cx);
            }
            PaneAction::Toggle(view) if self.can_hide(view) => {
                let focused = self.view_locations.panes.focused.as_ref() == Some(view);
                self.hide_view(view, true, cx);
                if focused && let Some(kind) = self.view_locations.within(view) {
                    let secondary = self.view_locations.secondary(view);
                    self.focus_view(kind.sidebar(), secondary, w, cx);
                }
            }
            PaneAction::Toggle(_) => {}
            PaneAction::Move(view, side) => {
                if let Some(choice) = self.view_move_choice(view) {
                    choice.relocate(*side, self, w, cx);
                }
            }
            PaneAction::Reset(view) => {
                let layout = &self.view_locations;
                if let Some(record) = layout.record(view).filter(|record| layout.away(record)) {
                    let (key, side) = (record.key.clone(), layout.usual(record));
                    self.place_view(key, side, w, cx);
                }
            }
        }
    }

    /// Every view of an extension has these commands.
    pub(in crate::workbench) fn view_command(
        &mut self,
        view: &str,
        op: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hidden = self.view_locations.hidden(view);
        let name = view.to_owned();
        match op {
            "toggleVisibility" => self.pane_action(&PaneAction::Toggle(name), w, cx),
            "removeView" if !hidden => self.pane_action(&PaneAction::Toggle(name), w, cx),
            "resetViewLocation" => self.pane_action(&PaneAction::Reset(name), w, cx),
            _ => {}
        }
    }

    pub(in crate::workbench) fn view_move_choice(&self, id: &str) -> Option<Choice> {
        let layout = &self.view_locations;
        let record = layout.record(id)?;
        Some(Choice {
            subject: Subject::Extension(record.key.clone()),
            side: layout.current(record),
            title: self.view_title(id),
        })
    }

    pub(in crate::workbench) fn builtin_move_choice(&self, view: Builtin) -> Choice {
        Choice {
            subject: Subject::Builtin(view),
            side: self.view_locations.native.side(view),
            title: view.title().into(),
        }
    }

    fn visible_choices(&self) -> Vec<Choice> {
        let mut result = Vec::new();
        if self.bottom_visible {
            let view = self.side_view(Side::Panel);
            result.extend(view.and_then(|id| self.view_move_choice(id)));
        }
        let guest = |kind| self.view_move_choice(self.last_guest(kind)?);
        if self.sidebar_visible {
            if let Some(view) = self.sidebar.builtin() {
                result.push(self.builtin_move_choice(view));
                result.extend(guest(view));
            } else if let Some(choice) = self
                .side_view(Side::Primary)
                .and_then(|id| self.view_move_choice(id))
            {
                result.push(choice);
            }
        }
        if self.secondary.visible {
            if let Some(view) = self.secondary_builtin().and_then(Sidebar::builtin) {
                result.push(self.builtin_move_choice(view));
                result.extend(guest(view));
            } else if let Some(choice) = self
                .secondary
                .selected
                .as_deref()
                .and_then(|id| self.view_move_choice(id))
            {
                result.push(choice);
            }
        }
        result.sort_by_key(|choice| match &choice.subject {
            Subject::Builtin(view) => self.view_locations.native.last == Some(*view),
            Subject::Extension(key) => self.view_locations.last.as_ref() == Some(key),
        });
        result
    }

    fn reset_views(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.folder_changes.pending {
            return;
        }
        let mut visible = self.visible_choices();
        let secondary = self.secondary.selected.is_some() || self.secondary_builtin().is_some();
        self.view_locations.native = Builtins::default();
        self.view_locations.moved.clear();
        self.sidebar = self.view_locations.primary_or_fallback(self.sidebar);
        if let Some(saved) = &mut self.view_locations.waiting {
            *saved = Default::default();
        }
        self.reconcile_sides();
        if secondary && self.secondary.selected.is_none() {
            self.secondary.visible = false;
        }
        // When both bars are being restored, the most recently focused view
        // wins if they share a default location.
        if let Some(active) = visible.pop() {
            // Send the final set of visible providers once, even after a swap.
            self.view_locations.batching = true;
            let destination = active.after_reset(&self.view_locations);
            for choice in visible {
                if choice.after_reset(&self.view_locations) != destination {
                    choice.show(self, true, w, cx);
                }
            }
            active.show(self, false, w, cx);
            self.view_locations.batching = false;
        }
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
        let menu = match id {
            RESET => return self.reset_views(w, cx),
            MOVE => {
                let mut choices: Vec<_> = self
                    .view_locations
                    .available
                    .iter()
                    .filter_map(|record| self.view_move_choice(&record.key.id))
                    .collect();
                choices.extend(Builtin::ALL.map(|view| self.builtin_move_choice(view)));
                choices.sort_by_cached_key(|entry| entry.title.to_lowercase());
                Menu::Sources(choices)
            }
            FOCUSED => {
                let Some(item) = self.visible_choices().pop() else {
                    return self.message("info", "There is no view currently focused.", cx);
                };
                Menu::Target(item)
            }
            _ => return,
        };
        self.pick(Picker::ViewLocation(Box::new(menu)), w, cx);
    }
}
