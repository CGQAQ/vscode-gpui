//! Draws a part of the window as a card.
use super::*;
use crate::workbench::cards::Card;
use gpui::{App, Bounds, Edges, PathBuilder, Pixels, Point, Rgba, point};
use panel_position::{Layout, Position};
use parts::Part;

/// What is outside of a round corner. Elements are only cut as rectangles, so
/// this covers it.
fn outside(corner: Point<Pixels>, [x, y]: [f32; 2], radius: f32) -> Option<gpui::Path> {
    let at = |dx: f32, dy: f32| point(corner.x + px(x * dx), corner.y + px(y * dy));
    let mut path = PathBuilder::fill();
    path.move_to(corner);
    path.line_to(at(radius, 0.));
    let round = point(px(radius), px(radius));
    path.arc_to(round, px(0.), false, x != y, at(0., radius));
    path.close();
    path.build().ok()
}

/// The corners and the line of a card, on top of what is in it.
fn cover(card: Card, back: Rgba, line: Rgba) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, _: (), w: &mut Window, _: &mut App| {
        let Card {
            margins,
            lines,
            corners,
        } = card;
        let bounds = Bounds::from_corners(
            point(
                bounds.left() + px(margins.left),
                bounds.top() + px(margins.top),
            ),
            point(
                bounds.right() - px(margins.right),
                bounds.bottom() - px(margins.bottom),
            ),
        );
        for (corner, to, radius) in [
            (bounds.origin, [1., 1.], corners.top_left),
            (bounds.top_right(), [-1., 1.], corners.top_right),
            (bounds.bottom_left(), [1., -1.], corners.bottom_left),
            (bounds.bottom_right(), [-1., -1.], corners.bottom_right),
        ] {
            if radius > 0.
                && let Some(path) = outside(corner, to, radius)
            {
                w.paint_path(path, back);
            }
        }
        w.paint_quad(gpui::quad(
            bounds,
            corners.map(|radius| px(*radius)),
            gpui::transparent_black(),
            lines.map(|line| px(*line)),
            line,
            gpui::BorderStyle::Solid,
        ));
    };
    gpui::canvas(|_, _, _| (), paint).absolute().inset_0()
}

/// The handle of an edge at one side of its part.
pub(super) fn at_side(handle: Stateful<Div>, side: Position, inset: f32) -> Stateful<Div> {
    let handle = match side.vertical() {
        true => handle.absolute().top_0().bottom_0(),
        false => handle.absolute().left_0().right_0(),
    };
    match side {
        Position::Left => handle.left(px(inset)),
        Position::Right => handle.right(px(inset)),
        Position::Top => handle.top(px(inset)),
        Position::Bottom => handle.bottom(px(inset)),
    }
}

impl Workbench {
    /// The side of a side bar where the editors are.
    pub(super) fn inner_side(&self, bar: Side) -> Position {
        match (bar == Side::Primary) == self.side_right() {
            true => Position::Left,
            false => Position::Right,
        }
    }

    /// The handle of a card, in the gap to the next one.
    fn in_gap(&self, handle: Stateful<Div>, side: Position, card: &Card) -> Stateful<Div> {
        let own = match side {
            Position::Left => card.margins.left,
            Position::Right => card.margins.right,
            Position::Top => card.margins.top,
            Position::Bottom => card.margins.bottom,
        };
        at_side(handle, side, own - self.sash_shift())
    }

    /// What is behind the cards.
    pub(super) fn shell(&self, w: &Window, cx: &App) -> u32 {
        let name = match w.is_window_active() {
            true => "modernUI.shellBackground",
            false => "modernUI.inactiveShellBackground",
        };
        let chrome = theme::palette(cx).chrome;
        theme::color(cx, name, chrome, chrome)
    }

    fn framed<C, E>(&self, cell: C, inside: E, part: Part, card: Card, w: &Window, cx: &App) -> C
    where
        C: Styled + ParentElement,
        E: Styled + IntoElement + 'static,
    {
        let own = match part {
            Part::Activity => "modernActivityBar.border",
            Part::Primary | Part::Secondary => "modernSideBar.border",
            Part::Panel => "modernPanel.border",
            _ => "editor.border",
        };
        let line = theme::first_line(cx, &[own, "surface.border", "widget.border"]);
        let side = matches!(part, Part::Primary | Part::Secondary);
        let editor = theme::palette(cx).editor;
        let back = side
            .then(|| theme::named_color(cx, "modernSideBar.background", editor))
            .flatten();
        let Edges {
            left,
            right,
            top,
            bottom,
        } = card.margins;
        let inside = inside
            .w_auto()
            .h_auto()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .border_l(px(card.lines.left))
            .border_r(px(card.lines.right))
            .border_t(px(card.lines.top))
            .border_b(px(card.lines.bottom))
            .border_color(line)
            .map(|s| match back {
                Some(back) => s.bg(rgb(back)),
                None => s,
            });
        cell.relative()
            .flex()
            .flex_row()
            .items_stretch()
            .min_w_0()
            .min_h_0()
            .pl(px(left))
            .pr(px(right))
            .pt(px(top))
            .pb(px(bottom))
            .child(inside)
            .child(cover(card, rgb(self.shell(w, cx)), line))
    }

    /// The activity bar or a side bar.
    pub(super) fn bar_card(
        &self,
        part: Part,
        bar: Stateful<Div>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(card) = self.card(part) else {
            return bar;
        };
        let edge = match part {
            Part::Primary => Some((self.primary_edge(cx), Side::Primary)),
            Part::Secondary if !self.secondary_maximized() => {
                Some((self.secondary_edge(cx), Side::Secondary))
            }
            _ => None,
        };
        let edge = edge.map(|(edge, bar)| self.in_gap(edge, self.inner_side(bar), &card));
        let width = match part {
            Part::Activity => Some(self.activity_width()),
            Part::Primary => Some(self.sidebar_width),
            _ if self.secondary_maximized() => None,
            _ => Some(self.secondary.width),
        };
        let cell = div().id(("card", part as usize)).map(|s| match width {
            Some(width) => s.w(px(width)).flex_shrink_0(),
            None => s.flex_1(),
        });
        self.framed(cell, bar, part, card, w, cx).children(edge)
    }

    pub(super) fn panel_card(
        &self,
        layout: Layout,
        panel: Stateful<Div>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(card) = self.card(Part::Panel) else {
            return panel;
        };
        let side = layout.position.opposite();
        let edge =
            (!layout.maximized).then(|| self.in_gap(self.panel_edge(layout, cx), side, &card));
        let cell = div()
            .id(("card", Part::Panel as usize))
            .flex_shrink_0()
            .map(|s| match layout.position.vertical() {
                true => s.w(px(layout.panel[0])),
                false => s.h(px(layout.panel[1])),
            });
        self.framed(cell, panel, Part::Panel, card, w, cx)
            .children(edge)
    }

    pub(super) fn editor_card(&self, editors: Div, w: &Window, cx: &App) -> Div {
        match self.card(Part::Editor) {
            Some(card) => {
                let editors = editors.overflow_hidden();
                self.framed(div().flex_1(), editors, Part::Editor, card, w, cx)
            }
            None => editors,
        }
    }
}
