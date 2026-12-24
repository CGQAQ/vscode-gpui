//! Stable native containers are separate from extension IDs and live handles.
//! Each container renders its original controls and state on exactly one side.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(in crate::workbench) enum Builtin {
    Explorer,
    Search,
    Git,
    Debug,
    Extensions,
    Testing,
}

impl Builtin {
    pub const ALL: [Self; 6] = [
        Self::Explorer,
        Self::Search,
        Self::Git,
        Self::Debug,
        Self::Extensions,
        Self::Testing,
    ];

    /// Its number in VS Code. Remote Explorer would be 5.
    pub fn rank(self) -> usize {
        match self {
            Self::Explorer => 0,
            Self::Search => 1,
            Self::Git => 2,
            Self::Debug => 3,
            Self::Extensions => 4,
            Self::Testing => 6,
        }
    }

    pub fn title(self) -> &'static str {
        say(match self {
            Self::Explorer => "Explorer",
            Self::Search => "Search",
            Self::Git => "Source Control",
            Self::Debug => "Run and Debug",
            Self::Extensions => "Extensions",
            Self::Testing => "Testing",
        })
    }

    pub fn sidebar(self) -> Sidebar {
        match self {
            Self::Explorer => Sidebar::Explorer,
            Self::Search => Sidebar::Search,
            Self::Git => Sidebar::Git,
            Self::Debug => Sidebar::Debug,
            Self::Extensions => Sidebar::Extensions,
            Self::Testing => Sidebar::Testing,
        }
    }
}

impl Sidebar {
    pub(in crate::workbench) fn builtin(self) -> Option<Builtin> {
        Builtin::ALL.into_iter().find(|kind| kind.sidebar() == self)
    }
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Builtins {
    /// Where earlier versions kept containers in the secondary side bar.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub moved: BTreeSet<Builtin>,
    pub primary: Option<Builtin>,
    pub secondary: Option<Builtin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<Builtin>,
    pub last: Option<Builtin>,
}

impl Locations {
    pub(in crate::workbench) fn builtin_side(&self, kind: Builtin) -> Side {
        self.container_side(kind.container())
    }

    pub(in crate::workbench) fn builtins_at(&self, side: Side) -> impl Iterator<Item = Builtin> {
        (Builtin::ALL.into_iter()).filter(move |kind| self.builtin_side(*kind) == side)
    }

    pub(in crate::workbench) fn primary_or_fallback(&self, preferred: Sidebar) -> Sidebar {
        let stays = |kind| self.builtin_side(kind) == Side::Primary;
        if preferred != Sidebar::Empty && preferred.builtin().is_none_or(stays) {
            return preferred;
        }
        (self.builtins_at(Side::Primary).next()).map_or(Sidebar::Empty, Builtin::sidebar)
    }

    /// A container can be shown only where it is.
    pub(super) fn settle_builtins(&self, chosen: &mut Builtins) {
        let at = |side| move |kind: &Builtin| self.builtin_side(*kind) == side;
        chosen.primary = chosen.primary.filter(at(Side::Primary));
        chosen.secondary = chosen.secondary.filter(at(Side::Secondary));
        chosen.panel = chosen.panel.filter(at(Side::Panel));
    }

    pub(in crate::workbench) fn select_primary(&mut self) {
        self.primary = None;
        if let Some(waiting) = &mut self.waiting {
            waiting.primary = None;
        }
    }

    pub(in crate::workbench) fn select_secondary(&mut self, view: Option<Builtin>) {
        self.native.secondary = view;
        if let Some(waiting) = &mut self.waiting {
            waiting.secondary = None;
        }
    }

    pub(in crate::workbench) fn select_panel(&mut self, view: Option<Builtin>) {
        self.native.panel = view;
        if let Some(waiting) = &mut self.waiting {
            waiting.panel = None;
        }
    }
}

impl Workbench {
    pub(in crate::workbench) fn secondary_builtin(&self) -> Option<Sidebar> {
        if self.secondary.selected.is_some() {
            return None;
        }
        self.view_locations.native.secondary.map(Builtin::sidebar)
    }

    /// Where the content of a side bar is now.
    pub(in crate::workbench) fn sidebar_place(&self, side: Sidebar) -> Side {
        let kind = side.builtin();
        kind.map_or(Side::Primary, |kind| self.view_locations.builtin_side(kind))
    }

    pub(in crate::workbench) fn side_visible(&self, side: Sidebar) -> bool {
        match self.sidebar_place(side) {
            Side::Primary => self.sidebar_visible && self.sidebar == side,
            Side::Secondary => self.secondary.visible && self.secondary_builtin() == Some(side),
            Side::Panel => self.bottom_visible && self.shown_builtin(Side::Panel) == side.builtin(),
        }
    }

    pub(in crate::workbench) fn side_width(&self, side: Sidebar) -> f32 {
        match self.sidebar_place(side) {
            Side::Primary => self.sidebar_width,
            Side::Secondary => self.secondary.width,
            Side::Panel => self.view_locations.panes.strip.panel_width(),
        }
    }

    pub(in crate::workbench) fn refresh_side(&mut self, side: Sidebar, cx: &mut Context<Self>) {
        let tree = (self
            .side_view(Side::Primary)
            .filter(|_| side == Sidebar::Views))
        .filter(|id| matches!(self.loaded_view(id), Some(Loaded::Tree(_))));
        if let Some(id) = tree {
            self.send(json!({"type":"treeAction","action":"refresh","id":id}));
            return;
        }
        self.workspace.refresh();
        if side == Sidebar::Explorer {
            self.refresh_timeline(false, cx);
        }
        self.read_git(cx);
        if side == Sidebar::Search {
            self.refresh_results(cx);
        }
        cx.notify();
    }

    pub(in crate::workbench) fn focused_side(&self) -> Sidebar {
        self.view_locations
            .native
            .last
            .map(Builtin::sidebar)
            .filter(|side| self.side_visible(*side))
            .unwrap_or(self.sidebar)
    }
}
