//! The parts of the window, and how the keyboard moves between them.
use super::*;
use editor_layout::Direction::{self, Down, Left, Right, Up};
use gpui::{App, Bounds, Pixels, WeakFocusHandle};
use panel_position::Position;
use std::{cell::Cell, rc::Rc};
use view_locations::Side;

pub(super) mod banner;
mod bar;
mod headings;
mod links;
#[cfg(test)]
mod tests;
pub(crate) mod toolbar;

pub(super) use bar::{Bar, Items, Lit, run};
pub(super) use headings::Heading;
pub(super) use links::{ByKey, header_id, ring};
pub(super) use toolbar::{holds_presses, tool_row_in};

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
    pub banner: Bar,
    /// The names or icons of the panel and of the secondary side bar.
    pub tabs: Bar,
    pub others: Bar,
    pub links: links::Links,
    pub headings: headings::Headings,
    /// Where the empty group is that has the keyboard.
    pub empty: Rc<Cell<Bounds<Pixels>>>,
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
            banner: Bar::new(cx),
            tabs: Bar::new(cx),
            others: Bar::new(cx),
            links: Default::default(),
            headings: Default::default(),
            empty: Default::default(),
            previous: None,
        }
    }
}

/// Where the parts are that can move.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    /// None while the panel is closed.
    panel: Option<Position>,
    /// The panel hides the editors.
    maximized: bool,
    /// The primary side bar is at the right edge.
    right: bool,
    /// The panel goes on along the side bar at the left and at the right.
    under: [bool; 2],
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
    pub const RING: [Self; 6] = [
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

    /// The visible part on one side of this one. Of several it is the first one
    /// from the top or from the left.
    fn beside(self, side: Direction, place: Place, visible: impl Fn(Self) -> bool) -> Option<Self> {
        let panel_at = |at| (place.panel == Some(at)).then_some(Self::Panel);
        let bars = match place.right {
            false => [Self::Primary, Self::Secondary],
            true => [Self::Secondary, Self::Primary],
        };
        let bar = |at: usize| visible(bars[at]).then_some(bars[at]);
        match (self, side) {
            (Self::Editor, Left) => panel_at(Position::Left).or_else(|| bar(0)),
            (Self::Editor, Right) => panel_at(Position::Right).or_else(|| bar(1)),
            (Self::Editor, Up) => panel_at(Position::Top),
            (Self::Editor, Down) => panel_at(Position::Bottom),
            (Self::Primary | Self::Secondary, side) => {
                let at = usize::from(self == bars[1]);
                let (inside, near) = match at {
                    0 => (Right, Position::Left),
                    _ => (Left, Position::Right),
                };
                let above = panel_at(Position::Top);
                match side {
                    side if side == inside => (panel_at(near))
                        .or(above.filter(|_| !place.under[at]))
                        .or(Some(match place.maximized {
                            true => Self::Panel,
                            false => Self::Editor,
                        })),
                    Up if place.under[at] => above,
                    Down if place.under[at] => panel_at(Position::Bottom),
                    _ => None,
                }
            }
            (Self::Panel, side) => {
                let inside = match place.panel? {
                    Position::Left => Right,
                    Position::Right => Left,
                    Position::Top => Down,
                    Position::Bottom => Up,
                };
                match side {
                    side if side == inside && !place.maximized => {
                        let first = bar(0).filter(|_| place.under[0]);
                        first.or(Some(Self::Editor))
                    }
                    Left if !place.under[0] => bar(0),
                    Right if !place.under[1] => bar(1),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    Next,
    Previous,
    First,
    Last,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    Cycle { back: bool },
    Show(Part),
    Hide(Part),
    Menus,
    Navigate(Direction),
    Switch { part: Part, back: bool },
    Item(Step),
    Leave,
    Title,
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
        "focusTitleBar" => Title,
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

/// Commands that also mean the parts of another window.
pub(super) fn about_window(id: &str) -> bool {
    use Action::*;
    matches!(
        action(id),
        Some(Cycle { .. } | Show(Part::Status) | Navigate(_) | Item(_) | Leave | Title)
    )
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

/// A tab of the panel.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum PanelTab {
    Own(Bottom),
    /// Views of extensions that share a tab.
    Views(String),
}

/// A view in the activity bar.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Container {
    Side(Sidebar),
    /// Views of extensions that share an icon.
    Views(String),
}

impl Container {
    pub fn of(id: String) -> Self {
        match view_locations::Builtin::named(&id) {
            Some(kind) => Self::Side(kind.sidebar()),
            None => Self::Views(id),
        }
    }
}

impl Workbench {
    pub(super) fn part_visible(&self, part: Part) -> bool {
        match part {
            Part::Editor => !self.editors_covered(),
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
        if let Some(id) = self.number_of(w) {
            return Some(self.window_part(id, w, cx));
        }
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
            ("bannerFocused", self.parts.banner.focus.is_focused(w)),
            ("isWorkspaceTrustEnabled", !self.trust.off),
            ("isWorkspaceTrusted", self.is_trusted()),
        ]
        .into_iter()
    }

    /// Give the keyboard to the content of a side bar, wherever it is.
    pub(super) fn focus_view(
        &mut self,
        side: Sidebar,
        place: Side,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bar = self.side_focus(place);
        let focus = match side {
            Sidebar::Explorer => self.explorer.focus.clone(),
            Sidebar::Search => self.search.query.focus_handle(cx),
            Sidebar::Extensions if !self.disable_extensions => self.gallery.query.focus_handle(cx),
            Sidebar::Hierarchy => match &self.hierarchy {
                Some(view) => view.focus.clone(),
                None => bar.clone(),
            },
            Sidebar::Testing if !self.testing.items.is_empty() => self.test_tree.focus.clone(),
            Sidebar::Views => {
                if let Some(view) = self.view_locations.primary.clone() {
                    self.focus_extension_view(&view, w, cx);
                }
                return;
            }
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
                    Bottom::Views => self.shown_place(Side::Panel).is_none(),
                    Bottom::Problems
                    | Bottom::Output
                    | Bottom::Terminal
                    | Bottom::Ports
                    | Bottom::TestResults
                    | Bottom::RefactorPreview => false,
                };
                if silent {
                    w.focus(&self.parts.panel, cx);
                }
            }
            Part::Secondary => match self.secondary_builtin() {
                Some(side) => self.focus_view(side, Side::Secondary, w, cx),
                None => self.focus_secondary(w, cx),
            },
            Part::Primary => self.focus_view(self.sidebar, Side::Primary, w, cx),
            Part::Activity => w.focus(&self.parts.activity.focus, cx),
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
        if Part::RING.into_iter().any(inside) || self.in_accessible_view(&focus, cx) {
            w.focus(&focus, cx);
        }
    }

    pub(super) fn part_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = action(id) else {
            return;
        };
        if let Some(id) = self.number_of(w) {
            return self.window_part_command(id, action, w, cx);
        }
        match action {
            Action::Cycle { back } => {
                let after = |part: Part| part.after(back, |part| self.part_visible(part));
                let mut next = self.focused_part(w, cx).map_or(Part::Editor, after);
                if next == Part::Editor && self.editors_covered() {
                    next = after(next);
                }
                self.focus_part(next, w, cx);
            }
            Action::Show(part) => {
                match part {
                    Part::Primary if !self.sidebar_visible => self.command(&Cmd("sidebar"), w, cx),
                    Part::Secondary if !self.secondary.visible => {
                        return self.set_secondary(true, w, cx);
                    }
                    Part::Activity => self.restore_activity_bar(cx),
                    _ => {}
                }
                match part {
                    // The icons are in the side bar.
                    Part::Activity if self.sidebar_visible && self.activity_bar().inside() => {}
                    // Zen Mode and the settings can hide these two.
                    Part::Activity | Part::Status if !self.part_visible(part) => return,
                    _ => {}
                }
                self.focus_part(part, w, cx);
            }
            Action::Hide(part) if !self.part_visible(part) => {}
            Action::Hide(Part::Primary) => self.command(&Cmd("sidebar"), w, cx),
            Action::Hide(Part::Panel) => self.command(&Cmd("panel"), w, cx),
            Action::Hide(_) => self.set_secondary(false, w, cx),
            Action::Menus => {
                self.focus_menus(w, cx);
            }
            Action::Title => self.focus_title_bar(w, cx),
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
        let group = |side| self.groups.toward(focused, extent, side, false);
        if from == Part::Editor
            && let Some(group) = group(side)
        {
            return self.focus_group_at(group, w, cx);
        }
        let place = Place {
            panel: self.bottom_visible.then(|| self.panel_position()),
            maximized: self.panel_maximized(),
            right: self.side_right(),
            under: self.columns().under,
        };
        match from.beside(side, place, |part| self.part_visible(part)) {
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
        let hierarchy = self.hierarchy.as_ref().map(|_| Sidebar::Hierarchy);
        (self.bar(Side::Primary).into_iter().map(Container::of))
            .chain(hierarchy.map(Container::Side))
            .collect()
    }

    /// The one that the primary side bar shows, also while the bar is closed.
    pub(super) fn shown_container(&self) -> Container {
        match self.shown_stack(Side::Primary) {
            Some(stack) => Container::Views(stack.id),
            None => Container::Side(self.sidebar),
        }
    }

    pub(super) fn container_id(&self, container: &Container) -> SharedString {
        match container {
            Container::Side(side) => format!("view-{side:?}").into(),
            Container::Views(id) => format!("view-{id}").into(),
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
            Container::Views(id) => self.show_stack(id, w, cx),
        }
    }

    fn switch_view(&mut self, part: Part, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        match part {
            Part::Primary => {
                let views = self.containers();
                let shown = self.shown_container();
                let at = views.iter().position(|view| *view == shown);
                if let Some(next) = turn(at, views.len(), back) {
                    self.show_container(&views[next], w, cx);
                }
            }
            Part::Panel => {
                let tabs = self.panel_containers();
                let shown = self.shown_panel_tab();
                let at = tabs.iter().position(|tab| *tab == shown);
                match turn(at, tabs.len(), back).map(|next| &tabs[next]) {
                    Some(PanelTab::Own(tab)) => {
                        self.bottom = *tab;
                        self.focus_part(Part::Panel, w, cx);
                    }
                    Some(tab) => self.show_panel_tab(tab, w, cx),
                    None => {}
                }
            }
            _ => {
                let places = self.bar(Side::Secondary);
                if let Some(next) = turn(self.secondary_tab(), places.len(), back) {
                    self.show_stack(&places[next], w, cx);
                }
            }
        }
    }
}
