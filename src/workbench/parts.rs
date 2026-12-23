//! The parts of the window, and how the keyboard moves between them.
use super::*;
use editor_layout::Direction::{self, Down, Left, Right, Up};
use gpui::{App, WeakFocusHandle};
use panel_position::Position;

mod bar;
#[cfg(test)]
mod tests;

pub(super) use bar::{Bar, Items, run};

/// Keys that work while the status bar has the keyboard.
pub(super) const STATUS_KEYS: [(&str, &str); 7] = [
    ("workbench.statusBar.focusPrevious", "left"),
    ("workbench.statusBar.focusPrevious", "up"),
    ("workbench.statusBar.focusNext", "right"),
    ("workbench.statusBar.focusNext", "down"),
    ("workbench.statusBar.focusFirst", "home"),
    ("workbench.statusBar.focusLast", "end"),
    ("workbench.statusBar.clearFocus", "escape"),
];

// The first three handles track descendants, including extension views.
pub(super) struct Parts {
    pub primary: FocusHandle,
    pub secondary: FocusHandle,
    pub panel: FocusHandle,
    pub activity: Bar,
    pub status: Bar,
    /// What had the keyboard before a list opened.
    pub previous: Option<WeakFocusHandle>,
}

impl Parts {
    pub fn new(cx: &App) -> Self {
        Self {
            primary: cx.focus_handle(),
            secondary: cx.focus_handle(),
            panel: cx.focus_handle(),
            activity: Bar::new(cx),
            status: Bar::new(cx),
            previous: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    Editor,
    Panel,
    Secondary,
    Status,
    Activity,
    Primary,
}

impl Part {
    /// The order in which F6 goes around the window.
    const RING: [Self; 6] = [
        Self::Editor,
        Self::Panel,
        Self::Secondary,
        Self::Status,
        Self::Activity,
        Self::Primary,
    ];

    fn after(self, back: bool, visible: impl Fn(Self) -> bool) -> Self {
        let count = Self::RING.len();
        let at = Self::RING.iter().position(|part| *part == self).unwrap();
        (1..count)
            .map(|step| Self::RING[(at + if back { count - step } else { step }) % count])
            .find(|part| *part == Self::Editor || visible(*part))
            .unwrap_or(self)
    }

    /// The visible part on one side of this one. `panel` is where the panel is,
    /// if it is open.
    fn beside(
        self,
        side: Direction,
        panel: Option<Position>,
        visible: impl Fn(Self) -> bool,
    ) -> Option<Self> {
        let panel_at = |at| (panel == Some(at)).then_some(Self::Panel);
        let seen = |part| visible(part).then_some(part);
        match (self, side) {
            (Self::Editor, Left) => panel_at(Position::Left).or_else(|| seen(Self::Primary)),
            (Self::Editor, Right) => panel_at(Position::Right).or_else(|| seen(Self::Secondary)),
            (Self::Editor, Up) => panel_at(Position::Top),
            (Self::Editor, Down) => panel_at(Position::Bottom),
            (Self::Primary, Right) => panel_at(Position::Left)
                .or_else(|| panel_at(Position::Top))
                .or(Some(Self::Editor)),
            (Self::Secondary, Left) => panel_at(Position::Right)
                .or_else(|| panel_at(Position::Top))
                .or(Some(Self::Editor)),
            (Self::Panel, side) => {
                let inside = match panel? {
                    Position::Left => Right,
                    Position::Right => Left,
                    Position::Top => Down,
                    Position::Bottom => Up,
                };
                match side {
                    side if side == inside => Some(Self::Editor),
                    Left => seen(Self::Primary),
                    Right => seen(Self::Secondary),
                    Up | Down => None,
                }
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Next,
    Previous,
    First,
    Last,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Cycle { back: bool },
    Show(Part),
    Hide(Part),
    Menus,
    Navigate(Direction),
    Switch { part: Part, back: bool },
    Item(Step),
    Leave,
}

fn action(id: &str) -> Option<Action> {
    use Action::*;
    if let Some(name) = id.strip_prefix("workbench.statusBar.") {
        return Some(match name {
            "focusPrevious" => Item(Step::Previous),
            "focusNext" => Item(Step::Next),
            "focusFirst" => Item(Step::First),
            "focusLast" => Item(Step::Last),
            "clearFocus" => Leave,
            _ => return None,
        });
    }
    if id == "workbench.actions.menubar.focus" {
        return Some(Menus);
    }
    let switch = |part, back| Switch { part, back };
    Some(match id.strip_prefix("workbench.action.")? {
        "focusNextPart" => Cycle { back: false },
        "focusPreviousPart" => Cycle { back: true },
        "focusSideBar" => Show(Part::Primary),
        "focusPanel" => Show(Part::Panel),
        "focusAuxiliaryBar" => Show(Part::Secondary),
        "focusActivityBar" => Show(Part::Activity),
        "focusStatusBar" => Show(Part::Status),
        "focusTitleBar" => Menus,
        "navigateLeft" => Navigate(Left),
        "navigateRight" => Navigate(Right),
        "navigateUp" => Navigate(Up),
        "navigateDown" => Navigate(Down),
        "nextSideBarView" => switch(Part::Primary, false),
        "previousSideBarView" => switch(Part::Primary, true),
        "nextPanelView" => switch(Part::Panel, false),
        "previousPanelView" => switch(Part::Panel, true),
        "nextAuxiliaryBarView" => switch(Part::Secondary, false),
        "previousAuxiliaryBarView" => switch(Part::Secondary, true),
        "closeSidebar" => Hide(Part::Primary),
        "closePanel" => Hide(Part::Panel),
        "closeAuxiliaryBar" => Hide(Part::Secondary),
        _ => return None,
    })
}

pub(super) fn handles(id: &str) -> bool {
    action(id).is_some()
}

/// The entry before or after the current one, starting over at either end.
fn turn(at: Option<usize>, len: usize, back: bool) -> Option<usize> {
    let last = len.checked_sub(1)?;
    Some(match (at, back) {
        (None, false) => 0,
        (None, true) => last,
        (Some(at), false) => (at + 1) % len,
        (Some(at), true) => at.checked_sub(1).unwrap_or(last),
    })
}

/// A view in the activity bar.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Container {
    Side(Sidebar),
    /// An extension's view that was moved here and has not started yet.
    Waiting(String),
}

impl Workbench {
    fn part_visible(&self, part: Part) -> bool {
        match part {
            Part::Editor => true,
            Part::Panel => self.bottom_visible,
            Part::Secondary => self.secondary.visible,
            Part::Status => self.status_height() > 0.,
            Part::Activity => self.activity_width() > 0.,
            Part::Primary => self.sidebar_visible,
        }
    }

    fn part_focus(&self, part: Part) -> Option<&FocusHandle> {
        Some(match part {
            Part::Editor => return None,
            Part::Panel => &self.parts.panel,
            Part::Secondary => &self.parts.secondary,
            Part::Status => &self.parts.status.focus,
            Part::Activity => &self.parts.activity.focus,
            Part::Primary => &self.parts.primary,
        })
    }

    /// The part with the keyboard. None if the menus have it.
    pub(super) fn focused_part(&self, w: &Window, cx: &App) -> Option<Part> {
        let has = |part: &Part| {
            self.part_visible(*part)
                && self
                    .part_focus(*part)
                    .is_some_and(|focus| focus.contains_focused(w, cx))
        };
        (Part::RING.into_iter().find(|part| has(part)))
            .or_else(|| (!self.menu_bar.active()).then_some(Part::Editor))
    }

    /// What key bindings can ask about the parts.
    pub(super) fn part_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let part = self.focused_part(w, cx);
        [
            ("sideBarFocus", part == Some(Part::Primary)),
            ("auxiliaryBarFocus", part == Some(Part::Secondary)),
            ("auxiliaryBarVisible", self.secondary.visible),
            ("statusBarFocused", part == Some(Part::Status)),
        ]
        .into_iter()
    }

    /// Give the keyboard to a view in one of the side bars.
    pub(super) fn focus_view(
        &self,
        side: Sidebar,
        secondary: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bar = match secondary {
            true => &self.parts.secondary,
            false => &self.parts.primary,
        };
        let focus = match side {
            Sidebar::Explorer => self.explorer.focus.clone(),
            Sidebar::Search => self.search.query.focus_handle(cx),
            Sidebar::Extensions if !self.disable_extensions => self.gallery.query.focus_handle(cx),
            Sidebar::Hierarchy => match &self.hierarchy {
                Some(view) => view.focus.clone(),
                None => bar.clone(),
            },
            #[cfg(any(target_os = "macos", windows))]
            Sidebar::Contributed(ix) => self.views[ix].panel.focus_handle(cx),
            _ => bar.clone(),
        };
        w.focus(&focus, cx);
    }

    fn focus_part(&mut self, part: Part, w: &mut Window, cx: &mut Context<Self>) {
        match part {
            Part::Editor => self.focus_editor(w, cx),
            Part::Panel => {
                self.show_bottom(self.bottom, w, cx);
                let silent = match self.bottom {
                    Bottom::Comments | Bottom::Tasks => true,
                    Bottom::Debug => !self.repl.enabled(),
                    Bottom::Problems | Bottom::Output | Bottom::Terminal => false,
                };
                if silent {
                    w.focus(&self.parts.panel, cx);
                }
            }
            Part::Secondary => match self.secondary_builtin() {
                Some(side) => self.focus_view(side, true, w, cx),
                None => self.focus_secondary(w, cx),
            },
            Part::Primary => self.focus_view(self.sidebar, false, w, cx),
            Part::Activity => {
                if !self.parts.activity.selected() {
                    let sides = self.containers();
                    let shown = Container::Side(self.sidebar);
                    let at = sides.iter().find(|side| **side == shown);
                    self.parts.activity.at = at.map(|side| self.container_id(side));
                }
                w.focus(&self.parts.activity.focus, cx);
            }
            Part::Status => w.focus(&self.parts.status.focus, cx),
        }
    }

    /// The keyboard goes back to where it was before a list opened. The caller
    /// has already given it to the editor.
    pub(super) fn focus_previous(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(focus) = self.parts.previous.take().and_then(|focus| focus.upgrade()) else {
            return;
        };
        let inside = |part: Part| {
            self.part_visible(part)
                && self
                    .part_focus(part)
                    .is_some_and(|part| part.contains(&focus, w))
        };
        if Part::RING.into_iter().any(inside) {
            w.focus(&focus, cx);
        }
    }

    pub(super) fn part_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = action(id) else {
            return;
        };
        match action {
            Action::Cycle { back } => {
                let next = self.focused_part(w, cx).map_or(Part::Editor, |part| {
                    part.after(back, |part| self.part_visible(part))
                });
                self.focus_part(next, w, cx);
            }
            Action::Show(part) => {
                match part {
                    Part::Primary if !self.sidebar_visible => self.command(&Cmd("sidebar"), w, cx),
                    Part::Secondary if !self.secondary.visible => {
                        return self.set_secondary(true, w, cx);
                    }
                    // Zen Mode can hide these two.
                    Part::Activity | Part::Status if !self.part_visible(part) => return,
                    _ => {}
                }
                self.focus_part(part, w, cx);
            }
            Action::Hide(part) if !self.part_visible(part) => {}
            Action::Hide(Part::Primary) => self.command(&Cmd("sidebar"), w, cx),
            Action::Hide(Part::Panel) => self.command(&Cmd("panel"), w, cx),
            Action::Hide(_) => self.set_secondary(false, w, cx),
            Action::Menus => self.focus_menus(w, cx),
            Action::Navigate(side) => self.navigate_part(side, w, cx),
            Action::Switch { part, back } => self.switch_view(part, back, w, cx),
            Action::Item(step) => {
                self.parts.status.step(step);
                w.focus(&self.parts.status.focus, cx);
            }
            Action::Leave => {
                if self.parts.status.selected() {
                    self.parts.status.at = None;
                } else {
                    self.focus_editor(w, cx);
                }
            }
        }
        cx.notify();
    }

    fn navigate_part(&mut self, side: Direction, w: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.focused_part(w, cx) else {
            return;
        };
        let focused = self.groups.focused();
        let extent = self.group_extent(w);
        let recent = self.groups.recent_groups();
        let group = |side| {
            let layout = &self.groups.layout;
            layout.directional_neighbor(focused, extent, side, false, &recent)
        };
        if from == Part::Editor
            && let Some(group) = group(side)
        {
            return self.focus_group_at(group, w, cx);
        }
        let panel = self.bottom_visible.then(|| self.panel_position());
        match from.beside(side, panel, |part| self.part_visible(part)) {
            // The last editor, unless there are others on the way to it.
            Some(Part::Editor) => match group(side.opposite()) {
                None => self.focus_group_at(focused, w, cx),
                Some(_) if side == Right => self.group_command("group.first", w, cx),
                Some(_) => self.group_command("group.last", w, cx),
            },
            Some(part) => self.focus_part(part, w, cx),
            None => {}
        }
    }

    /// The views in the activity bar from top to bottom.
    pub(super) fn containers(&self) -> Vec<Container> {
        let builtin = [
            Sidebar::Explorer,
            Sidebar::Search,
            Sidebar::Git,
            Sidebar::Debug,
            Sidebar::Extensions,
            Sidebar::Testing,
        ]
        .into_iter()
        .filter(|side| !self.moved_builtin(*side));
        let webviews = (self.views.iter().enumerate())
            .filter(|(_, view)| {
                let id = view.view_id.as_deref();
                id.is_some_and(|id| self.view_locations.in_primary(id))
            })
            .map(|(ix, _)| Sidebar::Contributed(ix));
        let trees = (self.trees.iter().enumerate())
            .filter(|(_, (tree, _))| self.view_locations.in_primary(&tree.id))
            .map(|(ix, _)| Sidebar::Tree(ix));
        let hierarchy = self.hierarchy.as_ref().map(|_| Sidebar::Hierarchy);
        // A moved contribution may not have a live provider yet after
        // restarting the window. Keep its activity entry available on demand.
        let waiting = (self.view_locations.promoted())
            .filter(|view| self.loaded_view(&view.view_id).is_none())
            .map(|view| Container::Waiting(view.view_id.clone()));
        (builtin.chain(webviews).chain(trees).chain(hierarchy))
            .map(Container::Side)
            .chain(waiting)
            .collect()
    }

    pub(super) fn container_id(&self, container: &Container) -> SharedString {
        match container {
            Container::Side(side) => match (self.view_id(*side), side) {
                (Some(id), _) => format!("view-{id}").into(),
                (None, side) => format!("view-{side:?}").into(),
            },
            Container::Waiting(id) => format!("moved-view-{id}").into(),
        }
    }

    pub(super) fn show_container(
        &mut self,
        container: &Container,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match container {
            Container::Side(side) => self.show_side(*side, w, cx),
            Container::Waiting(id) => self.present_view(id, false, w, cx),
        }
    }

    fn switch_view(&mut self, part: Part, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        match part {
            Part::Primary => {
                let views = self.containers();
                let shown = Container::Side(self.sidebar);
                let at = views.iter().position(|view| *view == shown);
                if let Some(next) = turn(at, views.len(), back) {
                    self.show_container(&views[next], w, cx);
                }
            }
            Part::Panel => {
                let views = self.panel_views();
                let at = views.iter().position(|view| *view == self.bottom);
                if let Some(next) = turn(at, views.len(), back) {
                    self.bottom = views[next];
                    self.focus_part(Part::Panel, w, cx);
                }
            }
            _ => {
                let builtin: Vec<_> = (self.view_locations.secondary_builtins())
                    .map(|view| view.sidebar())
                    .collect();
                let views = &self.secondary.views;
                let at = match (self.secondary_builtin(), &self.secondary.selected) {
                    (Some(side), _) => builtin.iter().position(|view| *view == side),
                    (None, Some(id)) => (views.iter().position(|view| view.view_id == *id))
                        .map(|at| builtin.len() + at),
                    (None, None) => None,
                };
                let Some(next) = turn(at, builtin.len() + views.len(), back) else {
                    return;
                };
                match builtin.get(next) {
                    Some(side) => self.show_side(*side, w, cx),
                    None => {
                        let id = views[next - builtin.len()].view_id.clone();
                        self.open_secondary(&id, w, cx);
                    }
                }
            }
        }
    }
}
