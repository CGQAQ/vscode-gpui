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

    pub fn title(self) -> &'static str {
        match self {
            Self::Explorer => "Explorer",
            Self::Search => "Search",
            Self::Git => "Source Control",
            Self::Debug => "Run and Debug",
            Self::Extensions => "Extensions",
            Self::Testing => "Testing",
        }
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
    pub moved: BTreeSet<Builtin>,
    pub primary: Option<Builtin>,
    pub secondary: Option<Builtin>,
    pub last: Option<Builtin>,
}

impl Builtins {
    pub(super) fn normalize(&mut self) {
        self.primary = self.primary.filter(|v| !self.moved.contains(v));
        self.secondary = self.secondary.filter(|v| self.moved.contains(v));
    }

    pub(super) fn side(&self, view: Builtin) -> Side {
        if self.moved.contains(&view) {
            Side::Secondary
        } else {
            Side::Primary
        }
    }

    pub(super) fn fallback(&self, preferred: Sidebar) -> Sidebar {
        if preferred != Sidebar::Empty
            && preferred.builtin().is_none_or(|v| !self.moved.contains(&v))
        {
            return preferred;
        }
        Builtin::ALL
            .into_iter()
            .find(|v| !self.moved.contains(v))
            .map_or(Sidebar::Empty, Builtin::sidebar)
    }
}

impl Locations {
    pub(in crate::workbench) fn secondary_builtins(&self) -> impl Iterator<Item = Builtin> + '_ {
        self.native.moved.iter().copied()
    }

    pub(in crate::workbench) fn primary_or_fallback(&self, preferred: Sidebar) -> Sidebar {
        self.native.fallback(preferred)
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

    pub(super) fn select_panel(&mut self) {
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

    pub(in crate::workbench) fn moved_builtin(&self, side: Sidebar) -> bool {
        side.builtin()
            .is_some_and(|kind| self.view_locations.native.moved.contains(&kind))
    }

    pub(in crate::workbench) fn side_visible(&self, side: Sidebar) -> bool {
        if self.moved_builtin(side) {
            self.secondary.visible && self.secondary_builtin() == Some(side)
        } else {
            self.sidebar_visible && self.sidebar == side
        }
    }

    pub(in crate::workbench) fn side_width(&self, side: Sidebar) -> f32 {
        if self.moved_builtin(side) {
            self.secondary.width
        } else {
            self.sidebar_width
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
        self.refresh_git(cx);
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
