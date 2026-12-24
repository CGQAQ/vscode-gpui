//! How far the rows of a tree go in, and the lines beside what a row contains.
use super::*;
use crate::{
    host::Preference,
    workbench::{fonts, list_commands::List},
};
use gpui::{AnyElement, App, Bounds, Pixels, Point, UniformList, UniformListDecoration};
use std::ops::Range;

mod model;

const INDENT: &str = "workbench.tree.indent";
const GUIDES: &str = "workbench.tree.renderIndentGuides";
/// A tree with this group shows its lines while the mouse is over it.
pub(super) const GROUP: &str = "tree-lines";
/// The arrow in front of a row.
const ARROW: f32 = 16.;

/// Where the arrows of the top rows start.
fn edge(list: List) -> f32 {
    match list {
        List::Files | List::Outline => 10.,
        List::Changes | List::Tests | List::Listed(_) => 4.,
        _ => 8.,
    }
}

/// The lines of one tree.
pub(super) struct Guides {
    /// How deep each row is.
    depths: Vec<usize>,
    /// The row whose line is always visible.
    bright: Option<usize>,
    edge: f32,
    step: f32,
    always: bool,
}

impl Workbench {
    /// How far a row goes in for the rows that it is in.
    pub(in crate::workbench) fn indent_of(&self, depth: usize) -> f32 {
        let step = self.settings.get(INDENT, "").as_f64();
        step.map_or(8., |step| step.clamp(4., 40.) as f32) * depth as f32
    }

    /// The lines for rows of these depths. `at` is the selected row.
    pub(super) fn tree_guides(
        &self,
        edge: f32,
        depths: Vec<usize>,
        at: Option<usize>,
    ) -> Option<Guides> {
        let mode = self.settings.get(GUIDES, "");
        if mode == "none" || depths.iter().all(|depth| *depth == 0) {
            return None;
        }
        let at = at.filter(|at| *at < depths.len());
        Some(Guides {
            bright: at.and_then(|at| model::owner(&depths, at)),
            depths,
            edge,
            step: self.indent_of(1),
            always: mode == "always",
        })
    }

    pub(in crate::workbench) fn list_guides(&self, list: List, rows: UniformList) -> UniformList {
        let (lines, at) = self.lines(list);
        let depths = lines.into_iter().map(|line| line.depth).collect();
        with_guides(rows, self.tree_guides(edge(list), depths, at))
    }

    /// The lines beside one row of any height.
    pub(super) fn row_guides(&self, edge: f32, depth: usize, cx: &App) -> Vec<Div> {
        let guides = self.tree_guides(edge, vec![depth], None);
        let lines = guides.into_iter().flat_map(|guides| {
            let line = |depth| guides.line(depth, false, cx).top_0().bottom_0();
            (0..depth).map(line).collect::<Vec<_>>()
        });
        lines.collect()
    }
}

pub(super) fn with_guides(rows: UniformList, guides: Option<Guides>) -> UniformList {
    match guides {
        Some(guides) => rows.group(GROUP).with_decoration(guides),
        None => rows,
    }
}

impl Guides {
    /// The line for what a row of this depth contains, below its arrow.
    fn line(&self, depth: usize, bright: bool, cx: &App) -> Div {
        let color = theme::ink(cx, "tree.indentGuidesStroke", 0x5858_58ff, 0xa9a9_a9ff);
        let faint = theme::ink(
            cx,
            "tree.inactiveIndentGuidesStroke",
            0x5858_5866,
            0xa9a9_a966,
        );
        div()
            .absolute()
            .left(px(self.edge + self.step * depth as f32 + ARROW / 2.))
            .w(px(1.))
            .bg(gpui::rgba(if bright { color } else { faint }))
            .when(!bright && !self.always, |s| {
                s.invisible().group_hover(GROUP, |s| s.visible())
            })
    }

    /// The lines beside some of the rows.
    pub fn draw(&self, shown: Range<usize>, height: Pixels, cx: &App) -> Vec<Div> {
        let found = model::guides(&self.depths, shown).into_iter();
        let lines = found.map(|guide| {
            self.line(guide.depth, self.bright == Some(guide.parent), cx)
                .top(height * guide.rows.start)
                .h(height * guide.rows.len())
        });
        lines.collect()
    }
}

impl UniformListDecoration for Guides {
    fn compute(
        &self,
        shown: Range<usize>,
        _: Bounds<Pixels>,
        _: Point<Pixels>,
        height: Pixels,
        _: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let lines = self.draw(shown, height, cx);
        div().size_full().children(lines).into_any_element()
    }
}

pub(super) fn preferences() -> impl Iterator<Item = Preference> {
    let numbers = vec![(
        INDENT,
        "Workbench · Tree: Indent",
        "How many pixels a row in a tree goes in from the row that contains it.",
        json!(8),
        Some((4., 40.)),
    )];
    let choices = ["onHover", "always", "none"].map(Value::from);
    fonts::typed(numbers).chain([Preference {
        key: GUIDES.into(),
        title: "Workbench · Tree: Render Indent Guides".into(),
        help: "Show lines beside the rows of an open folder while the pointer is over the tree, always, or never. The line of the selected row's folder also shows without the pointer.".into(),
        default: choices[0].clone(),
        choices: choices.into(),
        kind: "native".into(),
        scope: "window".into(),
        ..Default::default()
    }])
}
