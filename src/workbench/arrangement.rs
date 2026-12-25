//! Where the parts around the editors are, and whether they show.
use super::*;
use parts::Part;
use settings::Settings;

pub(super) mod customize;
pub(super) mod named;
mod stored;
#[cfg(test)]
mod tests;

use stored::Stored;

pub(super) const SIDE: &str = "workbench.sideBar.location";
pub(super) const STATUS: &str = "workbench.statusBar.visible";
pub(super) const ACTIVITY: &str = "workbench.activityBar.location";
const COMPACT: &str = "workbench.activityBar.compact";
const AUTO_HIDE: &str = "workbench.activityBar.autoHide";
const CLICK: &str = "workbench.activityBar.iconClickBehavior";
const CONTROL: &str = "workbench.layoutControl.type";
const OPENS: &str = "workbench.panel.opensMaximized";
const NOTICES: &str = "workbench.notifications.position";
const PANEL_LABELS: &str = "workbench.panel.showLabels";
const SECONDARY_LABELS: &str = "workbench.secondarySideBar.showLabels";
/// Names in the files of profiles.
const ALIGNMENT: &str = "workbench.panel.alignment";
const ACCOUNTS: &str = "workbench.activity.showAccounts";

pub(super) const TOGGLE_ACTIVITY: &str = "workbench.action.toggleActivityBarVisibility";
pub(super) const ICONS_DEFAULT: &str = "workbench.action.activityBar.size.default";
pub(super) const ICONS_COMPACT: &str = "workbench.action.activityBar.size.compact";
pub(super) const TOGGLE_SIDE: &str = "workbench.action.toggleSidebarPosition";
pub(super) const SIDE_LEFT: &str = "workbench.action.moveSideBarLeft";
pub(super) const SIDE_RIGHT: &str = "workbench.action.moveSideBarRight";
pub(super) const TOGGLE_STATUS: &str = "workbench.action.toggleStatusbarVisibility";
pub(super) const TOGGLE_EDITOR: &str = "workbench.action.toggleEditorVisibility";
pub(super) const MAXIMIZE: &str = "workbench.action.toggleMaximizedPanel";
pub(super) const CUSTOMIZE: &str = "workbench.action.customizeLayout";
pub(super) const TOGGLE_PANEL_LABELS: &str = "workbench.action.panel.toggleShowLabels";
pub(super) const TOGGLE_SECONDARY_LABELS: &str = "workbench.action.auxiliarybar.toggleShowLabels";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum ActivityBar {
    /// At the edge of the window, beside the side bar.
    #[default]
    Side,
    /// Inside both side bars.
    Top,
    Bottom,
    Hidden,
}

impl ActivityBar {
    pub const MENU: [(&'static str, &'static str, Self); 4] = [
        (
            "Default",
            "workbench.action.activityBarLocation.default",
            Self::Side,
        ),
        ("Top", "workbench.action.activityBarLocation.top", Self::Top),
        (
            "Bottom",
            "workbench.action.activityBarLocation.bottom",
            Self::Bottom,
        ),
        (
            "Hidden",
            "workbench.action.activityBarLocation.hide",
            Self::Hidden,
        ),
    ];

    fn read(value: Option<&str>) -> Self {
        match value {
            Some("top") => Self::Top,
            Some("bottom") => Self::Bottom,
            Some("hidden") => Self::Hidden,
            _ => Self::Side,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Side => "default",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Hidden => "hidden",
        }
    }

    /// Whether the icons are in the side bars.
    pub fn inside(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
}

/// How far a panel above or below the editors goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Alignment {
    Left,
    Right,
    #[default]
    Center,
    Justify,
}

impl Alignment {
    pub const MENU: [(&'static str, &'static str, Self); 4] = [
        ("Center", "workbench.action.alignPanelCenter", Self::Center),
        (
            "Justify",
            "workbench.action.alignPanelJustify",
            Self::Justify,
        ),
        ("Left", "workbench.action.alignPanelLeft", Self::Left),
        ("Right", "workbench.action.alignPanelRight", Self::Right),
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Center => "center",
            Self::Justify => "justify",
        }
    }

    /// Whether the panel takes room from the side bar at the left and at the
    /// right edge.
    fn under(self) -> [bool; 2] {
        [
            matches!(self, Self::Left | Self::Justify),
            matches!(self, Self::Right | Self::Justify),
        ]
    }
}

/// What the layout buttons in the title bar are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Controls {
    Both,
    Toggles,
    Menu,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Activity(ActivityBar),
    ToggleActivity,
    Icons {
        compact: bool,
    },
    Side {
        right: Option<bool>,
    },
    Status,
    Maximize,
    Align(Alignment),
    Customize,
    /// The setting for names or icons.
    Labels(&'static str),
    Density {
        compact: bool,
    },
}

fn action(id: &str) -> Option<Action> {
    use Action::*;
    Some(match id {
        TOGGLE_ACTIVITY => ToggleActivity,
        ICONS_DEFAULT => Icons { compact: false },
        ICONS_COMPACT => Icons { compact: true },
        TOGGLE_SIDE => Side { right: None },
        SIDE_LEFT => Side { right: Some(false) },
        SIDE_RIGHT => Side { right: Some(true) },
        TOGGLE_STATUS => Status,
        // Without editors the panel has all the room.
        MAXIMIZE | TOGGLE_EDITOR => Maximize,
        CUSTOMIZE => Customize,
        TOGGLE_PANEL_LABELS => Labels(PANEL_LABELS),
        TOGGLE_SECONDARY_LABELS => Labels(SECONDARY_LABELS),
        cards::DEFAULT => Density { compact: false },
        cards::COMPACT => Density { compact: true },
        id => {
            let place = ActivityBar::MENU.iter().find(|entry| entry.1 == id);
            let alignment = Alignment::MENU.iter().find(|entry| entry.1 == id);
            return (place.map(|entry| Activity(entry.2)))
                .or_else(|| alignment.map(|entry| Align(entry.2)));
        }
    })
}

pub(super) fn handles(id: &str) -> bool {
    action(id).is_some()
}

/// The widths beside the editors. The first of each pair is at the left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Columns {
    /// The activity bar.
    pub rail: [f32; 2],
    /// The side bars.
    pub bars: [f32; 2],
    /// Whether the panel goes on above or below the side bar.
    pub under: [bool; 2],
}

impl Columns {
    fn new(right: bool, rail: f32, bars: [f32; 2], panel: Option<Alignment>) -> Self {
        let [primary, secondary] = bars;
        Self {
            rail: if right { [0., rail] } else { [rail, 0.] },
            bars: if right {
                [secondary, primary]
            } else {
                [primary, secondary]
            },
            under: panel.map_or([false; 2], Alignment::under),
        }
    }

    /// What is beside both the editors and the panel.
    pub fn outer(&self) -> [f32; 2] {
        [0, 1].map(|at| self.rail[at] + if self.under[at] { 0. } else { self.bars[at] })
    }

    /// What is beside the editors only.
    pub fn inner(&self) -> [f32; 2] {
        [0, 1].map(|at| if self.under[at] { self.bars[at] } else { 0. })
    }
}

/// What all windows of a profile share. The rest is in the settings and in
/// the session.
#[derive(Default)]
pub(super) struct Arrangement {
    pub(super) stored: Stored,
    /// Whether the panel was open when the window was last drawn.
    panel_open: Option<bool>,
    named: named::Named,
}

impl Arrangement {
    pub fn load() -> Self {
        let stored = settings::profile().and_then(|dir| stored::read(&dir));
        Self {
            stored: stored.unwrap_or_default(),
            panel_open: None,
            named: Default::default(),
        }
    }
}

impl Settings {
    fn on(&self, key: &str) -> bool {
        self.get(key, "") == true
    }
}

impl Workbench {
    /// Whether the primary side bar is at the right edge.
    pub(super) fn side_right(&self) -> bool {
        self.settings.get(SIDE, "") == "right"
    }

    pub(super) fn activity_bar(&self) -> ActivityBar {
        ActivityBar::read(self.settings.get(ACTIVITY, "").as_str())
    }

    /// Small icons are for the bar at the edge of the window.
    pub(super) fn compact_icons(&self) -> bool {
        self.activity_bar() == ActivityBar::Side && self.settings.on(COMPACT)
    }

    /// Whether a bar with this many views would say nothing.
    pub(super) fn hides_bar(&self, views: usize) -> bool {
        views <= 1 && self.settings.on(AUTO_HIDE)
    }

    /// Whether a click on the icon of the shown view closes the side bar.
    pub(super) fn icon_closes(&self) -> bool {
        self.activity_bar() == ActivityBar::Side && self.settings.get(CLICK, "") != "focus"
    }

    pub(super) fn status_shown(&self) -> bool {
        self.settings.get(STATUS, "") != false
    }

    pub(super) fn layout_controls(&self) -> Controls {
        match self.settings.get(CONTROL, "").as_str() {
            Some("toggles") => Controls::Toggles,
            Some("menu") => Controls::Menu,
            _ => Controls::Both,
        }
    }

    /// Whether the views of the panel have names, not icons.
    pub(super) fn panel_labels(&self) -> bool {
        self.settings.get(PANEL_LABELS, "") != false
    }

    pub(super) fn secondary_labels(&self) -> bool {
        self.settings.get(SECONDARY_LABELS, "") != false
    }

    /// Whether messages are at the top and at the left.
    pub(super) fn notice_corner(&self) -> [bool; 2] {
        match self.settings.get(NOTICES, "").as_str() {
            Some("bottom-left") => [false, true],
            Some("top-right") => [true, false],
            _ => [false, false],
        }
    }

    pub(super) fn alignment(&self) -> Alignment {
        self.arrangement.stored.alignment
    }

    pub(super) fn columns(&self) -> Columns {
        let shown = |visible: bool, width: f32| if visible { width } else { 0. };
        let level = self.bottom_visible && !self.panel_position().vertical();
        Columns::new(
            self.side_right(),
            self.activity_width(),
            [
                shown(self.sidebar_visible, self.sidebar_width),
                shown(self.secondary.visible, self.secondary.width),
            ],
            level.then(|| self.alignment()),
        )
    }

    /// Whether the panel can take the room of the editors.
    pub(super) fn can_maximize(&self) -> bool {
        self.panel_position().vertical() || self.alignment() == Alignment::Center
    }

    /// Whether the panel hides the editors.
    pub(super) fn panel_maximized(&self) -> bool {
        self.bottom_visible && self.panel_placement.maximized && self.can_maximize()
    }

    /// An editor is about to show.
    pub(super) fn reveal_editors(&mut self) {
        if self.panel_maximized() {
            self.panel_placement.maximized = false;
        }
        self.uncover_parts();
    }

    /// Give the keyboard to the panel in place of the editors behind it.
    pub(super) fn focus_maximized(&self, w: &mut Window, cx: &mut Context<Self>) {
        let focus = match self.bottom {
            Bottom::Terminal => self.active_terminal().map(|shell| shell.focus_handle(cx)),
            Bottom::Problems => Some(self.problem_view.focus.clone()),
            Bottom::Debug if self.repl.enabled() => Some(self.repl.input.focus_handle(cx)),
            Bottom::Views => (self.side_view(view_locations::Side::Panel))
                .and_then(|view| self.view_locations.panes.focus(view))
                .map(|focus| focus.body.clone()),
            _ => None,
        };
        w.focus(&focus.unwrap_or_else(|| self.parts.panel.clone()), cx);
    }

    /// Call this while drawing, because the panel can open from many places. It
    /// may hide the editor that has the keyboard.
    pub(super) fn sync_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let was = self.arrangement.panel_open.replace(self.bottom_visible);
        if !self.bottom_visible || was == Some(true) {
            return;
        }
        // The panel of the last session comes back as it was.
        if was.is_some() {
            match self.settings.get(OPENS, "").as_str() {
                Some("always") if self.can_maximize() => self.panel_placement.maximized = true,
                Some("never") => self.panel_placement.maximized = false,
                _ => {}
            }
        }
        if self.panel_maximized() && self.focused_part(w, cx) == Some(Part::Editor) {
            cx.defer_here(w, |app, w, cx| {
                if app.panel_maximized() {
                    app.focus_maximized(w, cx);
                }
            });
        }
    }

    fn maximize_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_maximize() {
            let text = "Maximizing the panel is only supported when it is center aligned.";
            return self.message("warn", text, cx);
        }
        let editors = self.focused_part(w, cx) == Some(Part::Editor);
        self.panel_placement.maximized = !self.panel_maximized();
        self.open_panel();
        // The setting is for a panel that opens in another way.
        self.arrangement.panel_open = Some(true);
        if editors && self.panel_maximized() {
            self.focus_editor(w, cx);
        }
    }

    /// Show the panel as it is, without giving it the keyboard.
    pub(super) fn open_panel(&mut self) {
        self.resizing = None;
        if !self.bottom_visible {
            self.bottom_visible = true;
            self.sync_terminal_selection();
        }
    }

    fn align_panel(&mut self, alignment: Alignment, cx: &mut Context<Self>) {
        if self.panel_position().vertical() {
            self.position_panel(panel_position::BOTTOM, cx);
        }
        self.uncover_parts();
        if alignment != Alignment::Center {
            self.panel_placement.maximized = false;
        }
        self.resizing = None;
        self.change_arrangement(|stored| stored.alignment = alignment, cx);
    }

    fn change_arrangement(&mut self, change: impl Fn(&mut Stored), cx: &mut Context<Self>) {
        match settings::profile().and_then(|dir| stored::change(&dir, &change)) {
            Ok(stored) => self.arrangement.stored = stored,
            Err(error) => {
                change(&mut self.arrangement.stored);
                self.message("warn", format!("The layout was not saved: {error:#}"), cx);
            }
        }
        cx.notify();
    }

    /// What all windows share, by the names that VS Code has for it.
    pub(super) fn add_arrangement(&self, look: &mut profiles::Look) {
        let stored = &self.arrangement.stored;
        let accounts = stored.accounts().to_string();
        look.insert(ALIGNMENT.into(), stored.alignment.key().into());
        look.insert(ACTIVITY.into(), stored.activity_bar().into());
        look.insert(ACCOUNTS.into(), accounts);
    }

    /// Take it from an imported profile.
    pub(super) fn take_arrangement(&mut self, look: &profiles::Look, cx: &mut Context<Self>) {
        let key = look.get(ALIGNMENT);
        let alignment = Alignment::MENU.iter().map(|entry| entry.2);
        let alignment = alignment
            .into_iter()
            .find(|it| key.is_some_and(|key| key == it.key()));
        let place = look.get(ACTIVITY).filter(|place| *place != "hidden");
        let accounts = look.get(ACCOUNTS).map(|shown| shown != "false");
        if alignment.is_none() && place.is_none() && accounts.is_none() {
            return;
        }
        self.change_arrangement(
            |stored| {
                stored.alignment = alignment.unwrap_or(stored.alignment);
                if let Some(place) = place {
                    stored.set_activity_bar(place);
                }
                stored.set_accounts(accounts.unwrap_or(stored.accounts()));
            },
            cx,
        );
    }

    pub(super) fn show_accounts(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.change_arrangement(|stored| stored.set_accounts(shown), cx);
    }

    /// A hidden activity bar comes back where it was.
    pub(super) fn remember_activity_bar(&mut self, cx: &mut Context<Self>) {
        let place = self.activity_bar();
        if place != ActivityBar::Hidden && place.key() != self.arrangement.stored.activity_bar() {
            self.change_arrangement(|stored| stored.set_activity_bar(place.key()), cx);
        }
    }

    pub(super) fn restore_activity_bar(&mut self, cx: &mut Context<Self>) {
        if self.activity_bar() == ActivityBar::Hidden {
            let place = json!(self.arrangement.stored.activity_bar());
            self.set_layout(ACTIVITY, place, cx);
        }
    }

    /// Change a setting where it is set, or else for this user.
    fn set_layout(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        let workspace = self.settings.workspace.get(key).is_some();
        self.set_preference(workspace, key, value, cx);
    }

    /// Whether the palette offers the command. The menus always do.
    pub(super) fn layout_available(&self, id: &str) -> bool {
        match action(id) {
            Some(Action::Activity(place)) => place != self.activity_bar(),
            Some(
                Action::Icons { .. }
                | Action::ToggleActivity
                | Action::Side { right: Some(_) }
                | Action::Labels(_)
                | Action::Density { .. },
            ) => false,
            Some(Action::Maximize) => self.can_maximize(),
            Some(Action::Align(alignment)) => alignment != self.alignment(),
            _ => true,
        }
    }

    /// Whether a menu shows the command with a check mark.
    pub(super) fn layout_checked(&self, id: &str) -> bool {
        match action(id) {
            Some(Action::Activity(place)) => place == self.activity_bar(),
            Some(Action::ToggleActivity) => self.activity_bar() != ActivityBar::Hidden,
            Some(Action::Icons { compact }) => compact == self.compact_icons(),
            Some(Action::Side { right: Some(right) }) => right == self.side_right(),
            Some(Action::Status) => self.status_shown(),
            Some(Action::Maximize) => self.panel_maximized(),
            Some(Action::Align(alignment)) => alignment == self.alignment(),
            Some(Action::Density { compact }) => compact == self.is_compact(),
            _ => false,
        }
    }

    pub(super) fn layout_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = action(id) else {
            return;
        };
        match action {
            Action::Activity(place) => self.set_layout(ACTIVITY, json!(place.key()), cx),
            Action::ToggleActivity if self.activity_bar() == ActivityBar::Hidden => {
                self.restore_activity_bar(cx);
            }
            Action::ToggleActivity => {
                self.set_layout(ACTIVITY, json!(ActivityBar::Hidden.key()), cx);
            }
            Action::Icons { compact } => self.set_layout(COMPACT, json!(compact), cx),
            Action::Side { right } => {
                self.resizing = None;
                let right = right.unwrap_or(!self.side_right());
                self.set_layout(SIDE, json!(if right { "right" } else { "left" }), cx);
            }
            Action::Status => self.set_layout(STATUS, json!(!self.status_shown()), cx),
            Action::Maximize => self.maximize_panel(w, cx),
            Action::Align(alignment) => self.align_panel(alignment, cx),
            Action::Customize => self.customize_layout(w, cx),
            Action::Labels(key) => {
                let shown = self.settings.get(key, "") != false;
                self.set_layout(key, json!(!shown), cx);
            }
            Action::Density { compact } => {
                let density = if compact { "compact" } else { "default" };
                self.set_layout(cards::DENSITY, json!(density), cx);
            }
        }
        cx.notify();
    }

    /// Dragging the inner edge of a side bar.
    pub(super) fn drag_side_bar(&mut self, side: view_locations::Side, x: f32, w: &Window) {
        let primary = side == view_locations::Side::Primary;
        let width = f32::from(w.viewport_size().width);
        let at_right = self.side_right() == primary;
        let edge = if at_right { width - x } else { x };
        if primary {
            self.sidebar_width = (edge - self.activity_width()).max(155.);
        } else {
            self.secondary.width = edge.max(260.);
        }
    }
}
