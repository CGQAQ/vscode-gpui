//! Horizontal editor sizes in logical pixels. Measure only the editor area,
//! excluding the activity bar and both sidebars. As in Code - OSS's
//! CenteredViewLayout, sashes overlay the margins without consuming space.
use super::{Resize, Tab, Workbench, groups};
use serde::{Deserialize, Serialize};

pub(super) const TOGGLE: &str = "workbench.action.toggleCenteredLayout";

#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Mode {
    pub enabled: bool,
    pub state: State,
}

impl groups::Layout {
    fn has_columns(&self) -> bool {
        match self {
            Self::Leaf => false,
            Self::Split {
                stacked, children, ..
            } => !stacked || children.iter().any(Self::has_columns),
        }
    }
}

impl Workbench {
    pub(super) fn centered_widths(&self, available: f32) -> Option<Widths> {
        // Other windows are never centered.
        if !self.centered.enabled || self.groups.front_window() != groups::MAIN {
            return None;
        }
        if self
            .settings
            .get("workbench.editor.centeredLayoutAutoResize", "")
            != false
            && ((!self.groups.maximized() && self.groups.layout.has_columns())
                || (self.groups.grid())
                    .filter(|&g| !self.groups.hides(g))
                    .any(|group| {
                        matches!(
                            self.groups.selected(group).and_then(|ix| self.tabs.get(ix)),
                            Some(Tab::Diff(..) | Tab::Images(_) | Tab::Changes(_))
                        )
                    }))
        {
            return None;
        }
        if let Some(Resize::Center(drag)) = self.resizing
            && (drag.current.left + drag.current.editor + drag.current.right - available).abs() < 1.
        {
            return Some(drag.current);
        }
        let fixed = self
            .settings
            .get("workbench.editor.centeredLayoutFixedWidth", "")
            == true;
        Some(
            self.centered
                .state
                .layout(available, self.editor_minimum()[0], fixed),
        )
    }
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    side: Side,
    start: Widths,
    current: Widths,
    origin: f32,
    last: f32,
    alt: bool,
}

impl Drag {
    pub(super) fn new(side: Side, start: Widths, x: f32, alt: bool) -> Self {
        Self {
            side,
            start,
            current: start,
            origin: x,
            last: x,
            alt,
        }
    }

    pub(super) fn update(&mut self, x: f32, min: f32, alt: bool) -> State {
        if self.alt != alt {
            self.start = self.current;
            self.origin = self.last;
            self.alt = alt;
        }
        self.current = self.start.drag(self.side, x - self.origin, min, alt);
        self.last = x;
        self.current.remember()
    }
}

const MARGIN: f32 = 60.;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct State {
    target_width: f32,
    left_margin_ratio: f32,
    right_margin_ratio: f32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            target_width: 900.,
            left_margin_ratio: 0.1909,
            right_margin_ratio: 0.1909,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Widths {
    pub left: f32,
    pub editor: f32,
    pub right: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Side {
    Left,
    Right,
}

impl State {
    /// Window resizing must not overwrite a saved width or an asymmetric split.
    pub(super) fn layout(self, available: f32, min_editor: f32, fixed: bool) -> Widths {
        let width = available.max(0.);
        let min = min_editor.max(0.).min(width);
        // On a narrow window shrink both margins before clipping the editor.
        if width <= min + 2. * MARGIN {
            let side = (width - min) / 2.;
            return Widths {
                left: side,
                editor: min,
                right: side,
            };
        }
        let (left, editor) = if fixed {
            let target = if self.target_width.is_finite() && self.target_width > 0. {
                self.target_width
            } else {
                Self::default().target_width
            };
            let editor = target.clamp(min, width - 2. * MARGIN);
            (((width - editor) / 2.).floor(), editor)
        } else {
            let (l, r) = (self.left_margin_ratio, self.right_margin_ratio);
            if !(l >= 0. && r >= 0. && l + r < 1.) {
                return Self::default().layout(width, min, false);
            }
            // SplitView rounds proportional sizes and gives any remaining
            // pixel to the rightmost view first.
            let left = (l * width).round().clamp(MARGIN, width - min - MARGIN);
            let editor = ((1. - l - r) * width)
                .round()
                .clamp(min, width - left - MARGIN);
            (left, editor)
        };
        Widths {
            left,
            editor,
            right: width - left - editor,
        }
    }
}

impl Widths {
    /// Use the widths and pointer position from mouse-down, rebasing both
    /// if Alt changes during the drag. Positive delta_x always points right.
    pub(super) fn drag(self, side: Side, delta_x: f32, min_editor: f32, alt: bool) -> Self {
        let slack = self.editor - min_editor.max(0.);
        if self.left < MARGIN || self.right < MARGIN || slack < 0. || !delta_x.is_finite() {
            return self;
        }
        let (near, far, inward) = match side {
            Side::Left => (self.left, self.right, delta_x),
            Side::Right => (self.right, self.left, -delta_x),
        };
        // Inverse Alt behavior. Normally both margins move together.
        // With Alt the far edge moves only after the editor reaches minimum.
        let (a, b) = if alt {
            let a = inward.clamp(MARGIN - near, slack + (far - MARGIN));
            (a, (slack - a).min(0.))
        } else {
            let a = inward.clamp(MARGIN - near, slack / 2.);
            (a, a.max(MARGIN - far))
        };
        let (l, r) = match side {
            Side::Left => (a, b),
            Side::Right => (b, a),
        };
        Self {
            left: self.left + l,
            editor: self.editor - a - b,
            right: self.right + r,
        }
    }

    /// Save after a drag, or before switching the fixed-width preference.
    /// Reset either sash by replacing the saved state with State::default().
    pub(super) fn remember(self) -> State {
        let width = self.left + self.editor + self.right;
        if width <= 0. {
            return State::default();
        }
        State {
            target_width: self.editor,
            left_margin_ratio: self.left / width,
            right_margin_ratio: self.right / width,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifier_switch_rebases_and_nested_columns_suspend_centering() {
        let start = State::default().layout(1000., 190., false);
        let mut drag = Drag::new(Side::Left, start, 191., false);
        drag.update(201., 190., false);
        let current = drag.current;
        assert_eq!(current.left, start.left + 10.);
        assert_eq!(current.right, start.right + 10.);
        drag.update(221., 190., true);
        assert_eq!(drag.current.left, current.left + 20.);
        assert_eq!(drag.current.right, current.right);
        let mut layout = groups::Layout::Split {
            stacked: true,
            fraction: 0.5,
            children: Box::default(),
        };
        assert!(!layout.has_columns());
        if let groups::Layout::Split { children, .. } = &mut layout {
            children[1] = groups::Layout::Split {
                stacked: false,
                fraction: 0.5,
                children: Box::default(),
            };
        }
        assert!(layout.has_columns());
    }

    fn widths(left: f32, editor: f32, right: f32) -> Widths {
        Widths {
            left,
            editor,
            right,
        }
    }

    #[test]
    fn resize_preserves_fixed_target_or_proportional_margins() {
        let state = State::default();
        let sizing = state.layout(1000., 190., false);
        assert_eq!(sizing, widths(191., 618., 191.));
        assert_eq!(state.layout(2000., 190., false).editor, 1236.);
        assert_eq!(state.layout(1301., 190., true), widths(200., 900., 201.));
        assert_eq!(state.layout(850., 190., true).editor, 730.);
        assert_eq!(state.layout(1301., 190., true).editor, 900.);
        assert_eq!(sizing.remember().layout(1200., 190., true).editor, 618.);
    }

    #[test]
    fn drag_both_sashes_with_and_without_alt() {
        let start = State::default().layout(1000., 190., false);
        let inward = start.drag(Side::Left, 40., 190., false);
        assert_eq!(inward, start.drag(Side::Right, -40., 190., false));
        assert_eq!(inward, widths(231., 538., 231.));
        let asymmetric = start.drag(Side::Right, 40., 190., true);
        assert_eq!(asymmetric, widths(191., 658., 151.));
        let state: State =
            serde_json::from_str(&serde_json::to_string(&asymmetric.remember()).unwrap()).unwrap();
        assert_eq!(state.layout(2000., 190., false), widths(382., 1316., 302.));
        assert_eq!(state.layout(2000., 190., true), widths(671., 658., 671.));
        assert_eq!(
            asymmetric.drag(Side::Left, -120., 190., false),
            widths(71., 869., 60.)
        );
        assert_eq!(
            start.drag(Side::Left, 900., 190., true),
            widths(750., 190., 60.)
        );
    }

    #[test]
    fn preserve_the_minimum_editor_before_margins_on_small_windows() {
        for fixed in [false, true] {
            for width in [0., 90., 190., 224., 310., 311., 400., 1280.] {
                for minimum in [190., 380.] {
                    let start = State::default().layout(width, minimum, fixed);
                    for side in [Side::Left, Side::Right] {
                        for alt in [false, true] {
                            for dx in [-2000., 0., 2000.] {
                                let sizes = start.drag(side, dx, minimum, alt);
                                assert_eq!(sizes.left + sizes.editor + sizes.right, width);
                                assert!(sizes.editor >= minimum.min(width));
                                let margin = MARGIN.min(((width - minimum) / 2.).max(0.));
                                assert!(sizes.left >= margin && sizes.right >= margin);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn malformed_persisted_values_cannot_invert_the_layout() {
        let bad: State = serde_json::from_str(
            r#"{"targetWidth":-1,"leftMarginRatio":0.9,"rightMarginRatio":0.8}"#,
        )
        .unwrap();
        for fixed in [false, true] {
            assert_eq!(
                bad.layout(1300., 190., fixed),
                State::default().layout(1300., 190., fixed)
            );
        }
        assert_eq!(
            serde_json::from_str::<State>("{}").unwrap(),
            State::default()
        );
    }
}
