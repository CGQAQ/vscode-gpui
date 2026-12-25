//! The workbench panel has one live body, regardless of its dock edge.
//! Requested width and height are remembered separately from the fitted size.
use super::*;
use serde::{Deserialize, Serialize};
use view_locations::Side;

#[cfg(feature = "smoke")]
pub(super) mod probe;
#[cfg(test)]
mod tests;

pub(super) const TOP: &str = "workbench.action.positionPanelTop";
pub(super) const LEFT: &str = "workbench.action.positionPanelLeft";
pub(super) const RIGHT: &str = "workbench.action.positionPanelRight";
pub(super) const BOTTOM: &str = "workbench.action.positionPanelBottom";
pub(super) const RESET: &str = "codeGPUI.action.resetPanelPosition";
pub(super) const SETTING: &str = "workbench.panel.defaultLocation";
pub(super) const DEFAULT_HEIGHT: f32 = 245.;
pub(super) const MIN_HEIGHT: f32 = 95.;
const DEFAULT_WIDTH: f32 = 350.;
const MIN_WIDTH: f32 = 240.;

pub(super) fn handles(id: &str) -> bool {
    matches!(id, TOP | LEFT | RIGHT | BOTTOM | RESET)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Position {
    Top,
    Left,
    Right,
    Bottom,
}

impl Position {
    pub fn opposite(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Bottom => Self::Top,
        }
    }

    pub const MENU: [(&'static str, &'static str, Position); 4] = [
        ("Top", TOP, Self::Top),
        ("Left", LEFT, Self::Left),
        ("Right", RIGHT, Self::Right),
        ("Bottom", BOTTOM, Self::Bottom),
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Left => "left",
            Self::Right => "right",
            Self::Bottom => "bottom",
        }
    }

    pub fn vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    fn axis(self) -> usize {
        usize::from(!self.vertical())
    }

    fn before(self) -> bool {
        matches!(self, Self::Top | Self::Left)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Placement {
    // None tracks the preference. An explicit move belongs to this workspace.
    pub position: Option<Position>,
    pub width: f32,
    /// The panel hides the editors whenever it is open.
    #[serde(default)]
    pub maximized: bool,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            position: None,
            width: DEFAULT_WIDTH,
            maximized: false,
        }
    }
}

impl Placement {
    pub fn validated(mut self) -> Self {
        self.width = self.width.clamp(MIN_WIDTH, 8192.);
        self
    }

    fn resolve(self, configured: Option<&str>) -> Position {
        self.position.unwrap_or(match configured {
            Some("top") => Position::Top,
            Some("left") => Position::Left,
            Some("right") => Position::Right,
            _ => Position::Bottom,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub position: Position,
    pub origin: [f32; 2],
    pub editor: [f32; 2],
    pub panel: [f32; 2],
    minimum: f32,
    maximum: f32,
    pub maximized: bool,
}

impl Layout {
    /// Editors that have a window for themselves, below its title bar.
    pub fn whole(top: f32, size: [f32; 2]) -> Self {
        let none = [0.; 2];
        Self::fit(Position::Bottom, false, [0., top], size, none, none)
    }

    pub fn fit(
        position: Position,
        visible: bool,
        mut origin: [f32; 2],
        mut extent: [f32; 2],
        editor_min: [f32; 2],
        requested: [f32; 2],
    ) -> Self {
        let axis = position.axis();
        let (preferred_min, editor_floor) = if position.vertical() {
            (MIN_WIDTH, 315.)
        } else {
            (MIN_HEIGHT, 158.)
        };
        let mut panel = extent;
        // Preserve room for the editor even when a narrow window cannot
        // accommodate both nominal minima. Never resize the stored preference.
        let maximum = (extent[axis] - editor_min[axis].max(editor_floor))
            .max(preferred_min)
            .min(extent[axis] * 0.7);
        let minimum = preferred_min.min(maximum);
        panel[axis] = if visible {
            requested[axis].clamp(minimum, maximum)
        } else {
            0.
        };
        extent[axis] -= panel[axis];
        if position.before() {
            origin[axis] += panel[axis];
        }
        Self {
            position,
            origin,
            editor: extent,
            panel,
            minimum,
            maximum,
            maximized: false,
        }
    }

    /// Side bars next to the editors that the panel goes along.
    pub fn between(mut self, bars: [f32; 2]) -> Self {
        self.origin[0] += bars[0];
        self.editor[0] = (self.editor[0] - bars[0] - bars[1]).max(0.);
        self
    }

    /// The editors have less room as a card. The size of the panel is with the
    /// gaps around it.
    fn carded(mut self, card: cards::Card) -> Self {
        [self.origin, self.editor] = card.inside(self.origin, self.editor);
        self
    }

    /// The panel takes all the room. The editors keep their size behind it.
    fn filled(mut self) -> Self {
        let axis = self.position.axis();
        self.panel[axis] += self.editor[axis];
        self.maximized = true;
        self
    }

    /// `stored` has the sizes that the panel gets back when it opens again.
    pub fn drag(self, pointer: [f32; 2], stored: [f32; 2]) -> Drag {
        let axis = self.position.axis();
        Drag {
            position: self.position,
            start: pointer[axis],
            size: self.panel[axis],
            before: stored[axis],
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    position: Position,
    start: f32,
    size: f32,
    before: f32,
}

impl Drag {
    fn extent(self, pointer: [f32; 2]) -> f32 {
        let delta = pointer[self.position.axis()] - self.start;
        if self.position.before() {
            self.size + delta
        } else {
            self.size - delta
        }
    }
}

impl Workbench {
    pub(super) fn panel_position(&self) -> Position {
        self.panel_placement
            .resolve(self.settings.get(SETTING, "").as_str())
    }

    pub(super) fn panel_layout(&self, w: &Window) -> Layout {
        let size = w.viewport_size();
        let columns = self.columns();
        let [left, right] = columns.outer();
        let origin = [left, self.window_top()];
        let extent = [
            (f32::from(size.width) - left - right).max(0.),
            (f32::from(size.height) - origin[1] - self.status_height()).max(0.),
        ];
        let layout = Layout::fit(
            self.panel_position(),
            self.bottom_visible,
            origin,
            extent,
            self.editor_minimum(),
            [self.panel_placement.width, self.bottom_height],
        )
        .between(columns.inner());
        let layout = match self.card(parts::Part::Editor) {
            Some(card) => layout.carded(card),
            None => layout,
        };
        if self.panel_maximized() {
            layout.filled()
        } else {
            layout
        }
    }

    pub(super) fn position_panel(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == RESET {
            self.panel_placement = Default::default();
            self.bottom_height = DEFAULT_HEIGHT;
        } else if let Some((_, _, position)) =
            Position::MENU.iter().find(|(_, command, _)| *command == id)
        {
            self.panel_placement.position = Some(*position);
            self.panel_placement.maximized &= self.can_maximize();
        } else {
            return;
        }
        // Reuse the current panel, selection and focus handle. show_bottom
        // would move focus and could start a shell for an empty terminal.
        self.open_panel();
        cx.notify();
    }

    pub(super) fn set_panel_size(&mut self, layout: Layout, size: f32) -> f32 {
        let fitted = size.clamp(layout.minimum, layout.maximum);
        let change = fitted - layout.panel[layout.position.axis()];
        if change != 0. {
            if layout.position.vertical() {
                self.panel_placement.width = fitted;
            } else {
                self.bottom_height = fitted;
            }
        }
        change
    }

    pub(super) fn resize_panel_by(&mut self, step: f32, w: &Window) -> f32 {
        let layout = self.panel_layout(w);
        if layout.maximized {
            return 0.;
        }
        self.set_panel_size(layout, layout.panel[layout.position.axis()] + step)
    }

    pub(super) fn drag_panel(
        &mut self,
        drag: Drag,
        pointer: [f32; 2],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let layout = self.panel_layout(w);
        if layout.maximized || drag.position != layout.position {
            self.resizing = None;
            return;
        }
        let size = drag.extent(pointer);
        if view::edges::stays(size, layout.minimum) {
            self.set_panel_size(layout, size);
            self.snap(Side::Panel, true, w, cx);
        } else {
            if layout.position.vertical() {
                self.panel_placement.width = drag.before;
            } else {
                self.bottom_height = drag.before;
            }
            self.snap(Side::Panel, false, w, cx);
        }
    }
}
