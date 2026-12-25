//! The side bars, the panel and the editors as cards with gaps between them,
//! as VS Code has them in its Modern UI.
use super::*;
use gpui::{Corners, Edges};
use panel_position::Position;
use parts::Part;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub(super) const MODERN: &str = "workbench.experimental.modernUI";
pub(super) const DENSITY: &str = "window.density.layout";
pub(super) const DEFAULT: &str = "workbench.action.setLayoutDensity.default";
pub(super) const COMPACT: &str = "workbench.action.setLayoutDensity.compact";
pub(super) const SIZES: &str = "workbench.sizeCustomizations";
pub(super) const CAPITALS: &str = "workbench.experimental.modernUIUppercaseViewHeaders";
pub(super) const TABS: &str = "workbench.experimental.modernUIEditorTabStyle";
/// Names of the time before the one setting.
const PANELS: &str = "workbench.experimental.floatingPanels";
const OVERRIDES: &str = "workbench.experimental.styleOverrides";

/// The gap at the edges of the window, and the usual one between cards.
const GAP: f32 = 4.;
const RADIUS: f32 = 8.;
/// The line around a card.
const LINE: f32 = 1.;

static IN_CAPITALS: AtomicBool = AtomicBool::new(true);

/// The title of a view or the name of a tab, in capitals unless the look of
/// the window is without them.
pub(super) fn heading(text: &str) -> String {
    match IN_CAPITALS.load(Relaxed) {
        true => text.to_uppercase(),
        false => text.to_owned(),
    }
}

/// How the tabs of editors look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Tabs {
    Plain,
    /// The active one is part of the editor below it.
    Connected,
    Pill,
}

/// What decides about the gaps.
#[derive(Clone, Copy, Debug)]
struct Plan {
    compact: bool,
    spacing: f32,
    /// The activity bar and the primary side bar are at the right edge.
    right: bool,
    rail: bool,
    primary: bool,
    secondary: bool,
    editors: bool,
    panel: Option<Position>,
    /// Whether the panel goes on above or below the side bars.
    under: [bool; 2],
    /// There is no bar above the cards.
    open_top: bool,
}

impl Plan {
    fn gap(&self) -> f32 {
        if self.compact { 0. } else { self.spacing }
    }

    fn edge(&self) -> f32 {
        if self.compact { 0. } else { GAP }
    }

    fn level(&self) -> bool {
        self.panel.is_some_and(|panel| !panel.vertical())
    }

    /// The parts between both edges of the window.
    fn order(&self) -> Vec<Part> {
        let mut first = vec![(Part::Activity, self.rail), (Part::Primary, self.primary)];
        let mut last = vec![(Part::Secondary, self.secondary)];
        if self.right {
            first.reverse();
            std::mem::swap(&mut first, &mut last);
        }
        let panel = |at| (Part::Panel, self.panel == Some(at));
        first.push(panel(Position::Left));
        first.push((Part::Editor, self.editors));
        first.push(panel(Position::Right));
        let all = first.into_iter().chain(last);
        all.filter_map(|(part, shown)| shown.then_some(part))
            .collect()
    }

    /// At which side of the window a side bar is.
    fn side(&self, part: Part) -> usize {
        usize::from((part == Part::Primary) == self.right)
    }

    /// Whether a part is the first one at the left and at the right.
    fn ends(&self, part: Part) -> [bool; 2] {
        if part == Part::Panel && self.level() {
            let rail = [self.rail && !self.right, self.rail && self.right];
            let bars = match self.right {
                true => [self.secondary, self.primary],
                false => [self.primary, self.secondary],
            };
            return [0, 1].map(|at| !rail[at] && (!bars[at] || self.under[at]));
        }
        let order = self.order();
        [order.first() == Some(&part), order.last() == Some(&part)]
    }

    /// Whether the panel is above and below a part, in its columns.
    fn beside_panel(&self, part: Part) -> [bool; 2] {
        let meets = match part {
            Part::Editor => true,
            Part::Primary | Part::Secondary => self.under[self.side(part)],
            _ => false,
        };
        [Position::Top, Position::Bottom].map(|at| meets && self.panel == Some(at))
    }

    /// The activity bar and the side bar next to it look like one card.
    fn joined(&self, part: Part) -> bool {
        self.rail && self.primary && matches!(part, Part::Activity | Part::Primary)
    }

    fn margins(&self, part: Part) -> Edges<f32> {
        let (gap, edge) = (self.gap(), self.edge());
        let [first, last] = self.ends(part);
        // A card has the gap at its left side. The right activity bar has the
        // side bar there.
        let left = match part {
            _ if first => edge,
            Part::Primary if self.joined(part) && !self.right => 0.,
            Part::Activity if self.joined(part) => 0.,
            _ => gap,
        };
        let at_rail = part == Part::Panel
            && self.level()
            && self.right
            && self.rail
            && self.primary
            && self.under[1];
        let right = match last {
            true => edge,
            false if at_rail => gap,
            false => 0.,
        };
        let [above, below] = self.beside_panel(part);
        let editors = |at| part == Part::Panel && self.editors && self.panel == Some(at);
        let top = match () {
            _ if above || editors(Position::Bottom) => gap,
            _ if self.open_top => edge,
            _ => 0.,
        };
        let bottom = match below || editors(Position::Top) {
            true => 0.,
            false => edge,
        };
        Edges {
            left,
            right,
            top,
            bottom,
        }
    }

    /// Which sides of a card have a line.
    fn lines(&self, part: Part) -> Edges<bool> {
        let mut lines = Edges::all(true);
        // The activity bar has the one between them.
        if part == Part::Primary && self.joined(part) {
            match self.right {
                true => lines.right = false,
                false => lines.left = false,
            }
        }
        if self.compact {
            // Each card has the line to the next one.
            let [first, _] = self.ends(part);
            let [above, _] = self.beside_panel(part);
            lines.left &= first || part == Part::Activity && self.joined(part);
            lines.top = !above
                && !(part == Part::Panel && self.editors && self.panel == Some(Position::Bottom));
        }
        lines
    }

    fn corners(&self, part: Part, radius: f32) -> Corners<f32> {
        let mut corners = Corners::all(if self.compact { 0. } else { radius });
        if !self.joined(part) {
            return corners;
        }
        let rail = part == Part::Activity;
        // A panel over the whole width makes the side bar shorter.
        let [above, below] = self.beside_panel(Part::Primary);
        let inner = |free: bool, radius: f32| if rail && free { radius } else { 0. };
        // The side where both meet.
        match rail != self.right {
            true => {
                corners.top_right = inner(above, corners.top_right);
                corners.bottom_right = inner(below, corners.bottom_right);
            }
            false => {
                corners.top_left = inner(above, corners.top_left);
                corners.bottom_left = inner(below, corners.bottom_left);
            }
        }
        corners
    }
}

/// How a part of the window is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Card {
    /// The gaps around it.
    pub margins: Edges<f32>,
    pub lines: Edges<f32>,
    pub corners: Corners<f32>,
}

impl Card {
    /// What the gap and the line leave of a place and a size.
    pub fn inside(&self, [x, y]: [f32; 2], [width, height]: [f32; 2]) -> [[f32; 2]; 2] {
        let Edges {
            left,
            right,
            top,
            bottom,
        } = self.margins;
        let (left, top) = (left + self.lines.left, top + self.lines.top);
        let (right, bottom) = (right + self.lines.right, bottom + self.lines.bottom);
        [
            [x + left, y + top],
            [
                (width - left - right).max(0.),
                (height - top - bottom).max(0.),
            ],
        ]
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Cards {
    plan: Plan,
    /// Of the activity bar, both side bars, the panel and the editors.
    radii: [f32; 5],
}

/// The first of these sizes that somebody chose. Others than whole numbers
/// up to a limit don't count.
fn size(sizes: &Value, names: &[&str], most: f64) -> Option<f32> {
    let chosen = |name: &&str| {
        let size = sizes[*name].as_f64()?;
        (size.fract() == 0. && (0.0..=most).contains(&size)).then_some(size as f32)
    };
    names.iter().find_map(chosen)
}

fn radii(sizes: &Value) -> [f32; 5] {
    [
        &["activityBar.cornerRadius", "primarySideBar.cornerRadius"][..],
        &["primarySideBar.cornerRadius"],
        &["secondarySideBar.cornerRadius"],
        &["toolsPanel.cornerRadius"],
        &["editorArea.cornerRadius"],
    ]
    .map(|names| {
        size(sizes, names, 8.)
            .or_else(|| size(sizes, &["panels.cornerRadius"], 8.))
            .unwrap_or(RADIUS)
    })
}

impl Cards {
    pub fn card(&self, part: Part) -> Card {
        let radius = match part {
            Part::Activity => self.radii[0],
            Part::Primary => self.radii[1],
            Part::Secondary => self.radii[2],
            Part::Panel => self.radii[3],
            _ => self.radii[4],
        };
        let lines = self.plan.lines(part);
        let line = |shown| if shown { LINE } else { 0. };
        Card {
            margins: self.plan.margins(part),
            lines: Edges {
                left: line(lines.left),
                right: line(lines.right),
                top: line(lines.top),
                bottom: line(lines.bottom),
            },
            corners: self.plan.corners(part, radius),
        }
    }
}

/// Whether somebody asks for cards or for none. An old name counts if the new
/// one isn't set.
fn asks<'a>(chosen: impl Fn(&str) -> Option<&'a Value>) -> Option<bool> {
    let on = chosen(MODERN).and_then(Value::as_bool);
    let old = || {
        let overrides = chosen(OVERRIDES).and_then(Value::as_array);
        chosen(PANELS).is_some_and(|on| *on == true) || overrides.is_some_and(|all| !all.is_empty())
    };
    on.or_else(|| old().then_some(true))
}

impl Workbench {
    pub(super) fn is_modern(&self) -> bool {
        let settings = &self.settings;
        let chosen = |key: &str| {
            settings
                .workspace
                .get(key)
                .or_else(|| settings.user.get(key))
        };
        asks(chosen).unwrap_or_else(|| settings.get(MODERN, "") == true)
    }

    pub(super) fn is_compact(&self) -> bool {
        self.settings.get(DENSITY, "") == "compact"
    }

    /// None if the parts have only lines between them.
    pub(super) fn cards(&self) -> Option<Cards> {
        if !self.is_modern() {
            return None;
        }
        let full = self.secondary_maximized();
        let sizes = self.settings.get(SIZES, "");
        Some(Cards {
            plan: Plan {
                compact: self.is_compact(),
                spacing: size(sizes, &["panels.spacing"], 16.).unwrap_or(GAP),
                right: self.side_right(),
                rail: self.activity_width() > 0.,
                primary: self.sidebar_visible,
                secondary: self.secondary.visible,
                editors: !full && !self.panel_maximized(),
                panel: (self.bottom_visible && !full).then(|| self.panel_position()),
                under: self.columns().under,
                open_top: self.window_top() <= 0.,
            },
            radii: radii(sizes),
        })
    }

    pub(super) fn card(&self, part: Part) -> Option<Card> {
        self.cards().map(|cards| cards.card(part))
    }

    /// How far the handle of an edge begins outside of its card. It is in the
    /// middle of the gap, or as much of it as doesn't reach the next card.
    pub(super) fn sash_shift(&self) -> f32 {
        let gap = self.cards().map_or(0., |cards| cards.plan.gap());
        gap.min((gap + self.sash_size()) / 2.)
    }

    /// What the activity bar needs in addition to its icons.
    pub(super) fn rail_room(&self) -> f32 {
        if !self.is_modern() {
            return 0.;
        }
        if self.is_compact() {
            return 4.;
        }
        // At the right edge it follows the side bar or has a gap.
        let gap = match self.side_right() && !self.sidebar_visible {
            true => {
                let sizes = self.settings.get(SIZES, "");
                size(sizes, &["panels.spacing"], 16.).unwrap_or(GAP)
            }
            false => 0.,
        };
        GAP + 8. + gap
    }

    pub(super) fn editor_tabs(&self) -> Tabs {
        match self.is_modern() {
            false => Tabs::Plain,
            true if self.settings.get(TABS, "") == "pill" => Tabs::Pill,
            true => Tabs::Connected,
        }
    }

    pub(super) fn read_headings(&self) {
        let capitals = !self.is_modern() || self.settings.get(CAPITALS, "") == true;
        IN_CAPITALS.store(capitals, Relaxed);
    }

    /// Both densities, while there are cards.
    pub(super) fn densities(&self) -> Vec<(&'static str, &'static str, bool)> {
        if !self.is_modern() {
            return vec![];
        }
        let compact = self.is_compact();
        vec![
            ("Default", DEFAULT, !compact),
            ("Compact", COMPACT, compact),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Part::*;

    /// The window as it is at first, with the panel open.
    const USUAL: Plan = Plan {
        compact: false,
        spacing: 6.,
        right: false,
        rail: true,
        primary: true,
        secondary: true,
        editors: true,
        panel: Some(Position::Bottom),
        under: [false; 2],
        open_top: false,
    };

    fn margins(plan: Plan, part: Part) -> [f32; 4] {
        let edges = plan.margins(part);
        [edges.left, edges.right, edges.top, edges.bottom]
    }

    #[test]
    fn cards_have_one_gap_between_them_and_one_to_the_window() {
        assert_eq!(margins(USUAL, Activity), [4., 0., 0., 4.]);
        assert_eq!(margins(USUAL, Primary), [0., 0., 0., 4.]);
        assert_eq!(margins(USUAL, Editor), [6., 0., 0., 0.]);
        assert_eq!(margins(USUAL, Panel), [6., 0., 6., 4.]);
        assert_eq!(margins(USUAL, Secondary), [6., 4., 0., 4.]);
    }

    #[test]
    fn the_first_card_without_the_others_is_at_the_edge() {
        let alone = Plan {
            rail: false,
            primary: false,
            secondary: false,
            panel: None,
            open_top: true,
            ..USUAL
        };
        assert_eq!(margins(alone, Editor), [4., 4., 4., 4.]);
        let sides = Plan {
            panel: Some(Position::Right),
            ..alone
        };
        assert_eq!(margins(sides, Editor), [4., 0., 4., 4.]);
        assert_eq!(margins(sides, Panel), [6., 4., 4., 4.]);
        let full = Plan {
            editors: false,
            ..sides
        };
        assert_eq!(margins(full, Panel), [4., 4., 4., 4.]);
    }

    #[test]
    fn an_activity_bar_at_the_right_belongs_to_its_side_bar() {
        let right = Plan {
            right: true,
            under: [true, true],
            ..USUAL
        };
        assert_eq!(right.order(), [Secondary, Editor, Primary, Activity]);
        assert_eq!(margins(right, Primary), [6., 0., 0., 0.]);
        assert_eq!(margins(right, Activity), [0., 4., 0., 4.]);
        assert_eq!(margins(right, Panel), [4., 6., 6., 4.]);
        let closed = Plan {
            primary: false,
            ..right
        };
        assert_eq!(margins(closed, Activity), [6., 4., 0., 4.]);
        assert_eq!(margins(closed, Panel), [4., 0., 6., 4.]);
    }

    #[test]
    fn both_parts_of_one_card_have_corners_only_outside() {
        let corners = |plan: Plan, part| {
            let all = plan.corners(part, 8.);
            [
                all.top_left,
                all.top_right,
                all.bottom_left,
                all.bottom_right,
            ]
        };
        assert_eq!(corners(USUAL, Activity), [8., 0., 8., 0.]);
        assert_eq!(corners(USUAL, Primary), [0., 8., 0., 8.]);
        assert_eq!(corners(USUAL, Editor), [8.; 4]);
        let under = Plan {
            under: [true, false],
            ..USUAL
        };
        assert_eq!(corners(under, Activity), [8., 0., 8., 8.]);
        let right = Plan {
            right: true,
            ..USUAL
        };
        assert_eq!(corners(right, Activity), [0., 8., 0., 8.]);
        assert_eq!(corners(right, Primary), [8., 0., 8., 0.]);
        let closed = Plan {
            primary: false,
            ..USUAL
        };
        assert_eq!(corners(closed, Activity), [8.; 4]);
        assert!(!USUAL.lines(Primary).left && USUAL.lines(Activity).right);
        assert!(!right.lines(Primary).right && right.lines(Activity).left);
    }

    #[test]
    fn a_compact_window_has_lines_in_place_of_gaps() {
        let compact = Plan {
            compact: true,
            ..USUAL
        };
        for part in [Activity, Primary, Editor, Panel, Secondary] {
            assert_eq!(margins(compact, part), [0.; 4]);
            assert_eq!(compact.corners(part, 8.), Corners::all(0.));
            let lines = compact.lines(part);
            assert!(lines.right && lines.bottom);
            assert_eq!(lines.left, part == Activity);
            assert_eq!(lines.top, part != Panel);
        }
    }

    #[test]
    fn sizes_have_limits_and_a_common_one() {
        assert_eq!(radii(&Value::Null), [8.; 5]);
        assert_eq!(radii(&json!({"panels.cornerRadius": 2})), [2.; 5]);
        let own = json!({
            "panels.cornerRadius": 3,
            "primarySideBar.cornerRadius": 0,
            "toolsPanel.cornerRadius": 9,
            "editorArea.cornerRadius": 1.5,
        });
        assert_eq!(radii(&own), [0., 0., 3., 3., 3.]);
        let spacing = |value| size(&json!({"panels.spacing": value}), &["panels.spacing"], 16.);
        assert_eq!(spacing(json!(16)), Some(16.));
        assert_eq!(spacing(json!(17)), None);
        assert_eq!(spacing(json!("4")), None);
    }

    #[test]
    fn old_names_count_until_the_new_one_is_set() {
        let modern = |settings: Value| asks(|key| settings.get(key));
        assert_eq!(modern(json!({})), None);
        assert_eq!(modern(json!({ MODERN: true })), Some(true));
        assert_eq!(modern(json!({ PANELS: true })), Some(true));
        assert_eq!(modern(json!({ PANELS: false })), None);
        assert_eq!(modern(json!({ OVERRIDES: ["padding"] })), Some(true));
        assert_eq!(modern(json!({ OVERRIDES: [] })), None);
        assert_eq!(modern(json!({ MODERN: false, PANELS: true })), Some(false));
    }

    #[test]
    fn a_card_leaves_the_rest_to_what_is_inside() {
        let card = Card {
            margins: USUAL.margins(Panel),
            lines: Edges::all(1.),
            corners: Default::default(),
        };
        assert_eq!(
            card.inside([100., 200.], [300., 50.]),
            [[107., 207.], [292., 38.]]
        );
    }
}
