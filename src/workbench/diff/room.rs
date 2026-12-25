//! The space around the lines of a comparison in a tab, and its scroll bars.
//! They follow the settings for editors.
use super::*;
use crate::workbench::scrolling::{self, Space};
use gpui::{App, Bounds, Size, point, size};
use gpui_kit::component::scroll::ScrollbarHandle;

/// The scroll bar that the room beside the texts was made for.
const USUAL: f32 = 14.;
/// The rows of a comparison that has no height yet.
const GUESS: f32 = 100.;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Room {
    above: Pixels,
    /// What a wide scroll bar needs more than others.
    pub beside: Pixels,
}

impl Room {
    fn new(space: Option<Space>) -> Self {
        space.map_or_else(Self::default, |space| Self {
            above: px(space.top),
            beside: px((space.edge() - USUAL).max(0.)),
        })
    }

    /// The place of the lines.
    pub fn inside(self, mut all: Bounds<Pixels>) -> Bounds<Pixels> {
        all.origin.y += self.above;
        all.size.height = (all.size.height - self.above).max(px(0.));
        all.size.width = (all.size.width - self.beside).max(px(0.));
        all
    }
}

impl State {
    pub(super) fn room(&self) -> Room {
        Room::new(self.options.get().space)
    }

    /// The empty rows after the last line, if nothing else changes.
    pub(super) fn rows_after(&self, style: &Style) -> usize {
        let Some(space) = self.options.get().space else {
            return 0;
        };
        let height = match f32::from(self.height.get()) {
            0. => GUESS * style.tall,
            height => height,
        };
        space.rows(height, style.tall, style.max_x(self) > px(0.))
    }

    /// Put the lines into their place, with the scroll bars over them, and the
    /// marks between both.
    pub(super) fn framed(
        self: &Rc<Self>,
        body: impl IntoElement,
        overview: Option<impl IntoElement + Styled>,
        style: Style,
        key: usize,
        cx: &mut Context<Workbench>,
    ) -> Div {
        let Room { above, beside } = self.room();
        let frame = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .pt(above)
            .pr(beside)
            .children(style.gap(above).map(|gap| gap.top_0().pr(beside)))
            .child(body);
        let Some(space) = self.options.get().space else {
            return frame;
        };
        let of = |way| Way {
            state: self.clone(),
            style,
            space,
            way,
        };
        let across = Side::BOTH.map(|side| (of(Some(side)), false));
        let shown = match style.layout {
            _ if style.wrap => 0,
            Layout::Split => 2,
            Layout::Unified => 1,
        };
        let ways = across.into_iter().rev().take(shown);
        let ways = ways.chain([(of(None), true)]).collect();
        let owner = cx.weak_entity();
        let moved = move |cx: &mut App| {
            let _ = owner.update(cx, |_, cx| cx.notify());
        };
        let overview = overview.filter(|_| space.edge() > 0.);
        frame
            .children(overview.map(|marks| marks.top(above)))
            .child(scrolling::over(space, key, ways, moved, cx))
    }
}

impl Style {
    /// Empty space above or below the lines, with the line between the sides.
    pub fn gap(&self, height: Pixels) -> Option<Div> {
        let gap = row().absolute().left_0().w_full().h(height);
        let sides = || div().h_full();
        (height > px(0.)).then(|| match self.layout {
            Layout::Split => self.columns(gap, sides(), sides()),
            Layout::Unified => gap,
        })
    }
}

/// How the comparison scrolls down, or how the text of a side goes across.
#[derive(Clone)]
struct Way {
    state: Rc<State>,
    style: Style,
    space: Space,
    way: Option<Side>,
}

impl ScrollbarHandle for Way {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        let mut area = self.state.scroll.0.borrow().base_handle.bounds();
        let right = area.right() + self.state.room().beside;
        let Some(side) = self.way else {
            area.size.width = right - area.left();
            return area;
        };
        let style = &self.style;
        let text = |gutter: Pixels| gutter + px(line::SIGN);
        let end = right - px(self.space.edge());
        let [old, new] = style.panes(area.size.width);
        let (from, to) = match (style.layout, side) {
            (Layout::Unified, _) => (area.left() + text(style.old_gutter + style.gutter), end),
            (Layout::Split, Side::Old) => (area.left() + text(style.gutter), area.left() + old),
            (Layout::Split, Side::New) => (area.right() - new + text(style.gutter), end),
        };
        Bounds::from_corners(point(from, area.top()), point(to.max(from), area.bottom()))
    }

    fn offset(&self) -> Point<Pixels> {
        match self.way {
            Some(_) => point(-self.state.horizontal.get(), px(0.)),
            None => self.state.scroll.offset(),
        }
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        if self.way.is_none() {
            return self.state.scroll.set_offset(offset);
        }
        let most = self.style.max_x(&self.state);
        self.state.horizontal.set((-offset.x).clamp(px(0.), most));
    }

    fn content_size(&self) -> Size<Pixels> {
        if self.way.is_none() {
            return self.state.scroll.content_size();
        }
        let view = self.viewport_bounds().size;
        size(view.width + self.style.max_x(&self.state), view.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::settings::Settings;
    use serde_json::json;

    fn space(user: serde_json::Value) -> Option<Space> {
        let settings = Settings {
            user,
            ..Default::default()
        };
        Some(settings.space(None, ""))
    }

    #[test]
    fn lines_give_way_to_the_padding_and_to_a_wide_bar() {
        let all = Bounds::new(point(px(5.), px(10.)), size(px(300.), px(200.)));
        let inside = |user| Room::new(space(user)).inside(all);
        assert_eq!(inside(json!({})), all);
        assert_eq!(Room::new(None), Room::default());
        let user = json!({
            "editor.padding.top": 30, "editor.scrollbar.verticalScrollbarSize": 24,
        });
        let next = Bounds::new(point(px(5.), px(40.)), size(px(290.), px(170.)));
        assert_eq!(inside(user), next);
        // Without the bar its size does not matter.
        let user = json!({
            "editor.scrollbar.vertical": "hidden", "editor.scrollbar.verticalScrollbarSize": 24,
        });
        assert_eq!(inside(user), all);
    }
}
