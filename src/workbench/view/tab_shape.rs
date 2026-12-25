//! The tabs of editors beside cards: the active one goes over into its editor,
//! or each of them is a pill.
use super::*;
use crate::workbench::cards::Tabs;
use gpui::{App, Bounds, PathBuilder, Pixels, Rgba, point};

/// Of the corners at the top, and of the curves beside the tab at the bottom.
const ROUND: f32 = 7.;
const LINE: f32 = 1.;
const GROUP: &str = "editor-tab";

/// What a tab needs to know about itself and the one before it.
#[derive(Clone, Copy)]
pub(super) struct Shape {
    pub tabs: Tabs,
    pub active: bool,
    /// One of several chosen tabs.
    pub chosen: bool,
    pub first: bool,
    /// The one before it is active or chosen.
    pub after_shape: bool,
    /// The tabs are in more than one row, where nothing is below most of them.
    pub wraps: bool,
}

/// The way around the active tab, open at the bottom.
fn around(bounds: Bounds<Pixels>, shape: Shape, by: f32, mut path: PathBuilder) -> PathBuilder {
    let (left, right) = (bounds.left() + px(by), bounds.right() - px(by));
    let (top, bottom) = (bounds.top() + px(by), bounds.bottom() - px(by));
    let round = point(px(ROUND), px(ROUND));
    let straight = |path: &mut PathBuilder, x: Pixels, y: Pixels| path.line_to(point(x, y));
    let curve = |path: &mut PathBuilder, clockwise: bool, x: Pixels, y: Pixels| {
        path.arc_to(round, px(0.), false, clockwise, point(x, y));
    };
    if shape.first || shape.wraps {
        path.move_to(point(left, bounds.bottom()));
    } else {
        path.move_to(point(left - px(ROUND), bottom));
        curve(&mut path, false, left, bottom - px(ROUND));
    }
    straight(&mut path, left, top + px(ROUND));
    curve(&mut path, true, left + px(ROUND), top);
    straight(&mut path, right - px(ROUND), top);
    curve(&mut path, true, right, top + px(ROUND));
    if shape.wraps {
        straight(&mut path, right, bounds.bottom());
    } else {
        straight(&mut path, right, bottom - px(ROUND));
        curve(&mut path, false, right + px(ROUND), bottom);
    }
    path
}

/// The active tab as a part of the editor below it.
fn connected(shape: Shape, back: Rgba, line: Rgba) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, _: (), w: &mut Window, _: &mut App| {
        let mut inside = around(bounds, shape, 0., PathBuilder::fill());
        inside.close();
        if let Ok(path) = inside.build() {
            w.paint_path(path, back);
        }
        if let Ok(path) = around(bounds, shape, LINE / 2., PathBuilder::stroke(px(LINE))).build() {
            w.paint_path(path, line);
        }
    };
    gpui::canvas(|_, _, _| (), paint).absolute().inset_0()
}

/// The color of the line below the tabs, and of the one around the active tab.
pub(super) fn line(tabs: Tabs, cx: &App) -> Rgba {
    match tabs {
        Tabs::Plain => theme::line(cx, "editorGroupHeader.tabsBorder"),
        Tabs::Connected => theme::first_line(
            cx,
            &[
                "modernPanel.border",
                "editorGroupHeader.tabsBorder",
                "tab.border",
            ],
        ),
        Tabs::Pill => Rgba::default(),
    }
}

/// The color behind the tabs.
pub(super) fn strip(tabs: Tabs) -> &'static str {
    match tabs {
        Tabs::Connected => "editorGroupHeader.connectedTabsBackground",
        _ => "editorGroupHeader.tabsBackground",
    }
}

/// Draws the tab without its text.
pub(super) fn draw(tab: Stateful<Div>, shape: Shape, look: &theme::Tab, cx: &App) -> Stateful<Div> {
    let colors = theme::palette(cx);
    let pill = shape.tabs == Tabs::Pill;
    let under = |name: &str, usual: u32| match pill {
        true => theme::color(cx, &format!("modernEditorTab.{name}"), colors.editor, usual),
        false => usual,
    };
    let hover = under("hoverBackground", colors.hover);
    let hover_text = under("hoverForeground", look.hover_text);
    let line = line(shape.tabs, cx);
    let surface = |color: u32| {
        div()
            .absolute()
            .left(px(2.))
            .right(px(2.))
            .top(px(4.))
            .bottom(px(4.))
            .rounded(px(4.))
            .bg(rgb(color))
    };
    // Several chosen tabs have a line each, at the top or around the pill.
    let lined = |place: Div| match pill {
        true => place.border_1().border_color(look.top),
        false => place.border_t_1().border_color(look.top),
    };
    let cap = || div().absolute().inset_0().rounded_t(px(ROUND));
    let tab = match (shape.active, pill) {
        (true, true) => tab
            .text_color(rgb(under("activeForeground", look.text)))
            .child(surface(under("activeBackground", look.back)).when(shape.chosen, &lined)),
        (true, false) => tab
            .child(connected(shape, rgb(look.back), line))
            .when(shape.chosen, |s| s.child(lined(cap()))),
        (false, true) if shape.chosen => tab.child(lined(surface(look.back))),
        (false, false) if shape.chosen => tab.child(lined(cap().bg(rgb(look.back)))),
        (false, _) => tab.hover(|s| s.text_color(rgb(hover_text))).child(
            surface(hover)
                .invisible()
                .group_hover(GROUP, |s| s.visible()),
        ),
    };
    let bare = !(shape.active || shape.chosen);
    let divided = !pill && bare && !shape.first && !shape.after_shape;
    tab.when(divided, |s| {
        s.child(
            div()
                .absolute()
                .left_0()
                .top(relative(0.3))
                .bottom(relative(0.3))
                .w(px(LINE))
                .bg(line),
        )
    })
    // The setting that marks tabs with changes.
    .when(look.marked, |s| {
        s.child(
            div()
                .absolute()
                .top_0()
                .left(px(ROUND))
                .right(px(ROUND))
                .h(px(2.))
                .bg(look.top),
        )
    })
}
