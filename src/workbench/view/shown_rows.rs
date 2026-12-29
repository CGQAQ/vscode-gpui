//! A long list inside of an area that scrolls with other things in it. Only the
//! rows in sight are made.
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Style, Window, point, px, relative, size,
};
use std::ops::Range;

type Make = Box<dyn Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement>>;

pub(super) struct ShownRows {
    count: usize,
    height: Pixels,
    make: Make,
    made: Vec<AnyElement>,
}

/// `count` rows of the same height. `make` makes some of them.
pub(super) fn shown_rows(
    count: usize,
    height: Pixels,
    make: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
) -> ShownRows {
    ShownRows {
        count,
        height,
        make: Box::new(make),
        made: vec![],
    }
}

/// The rows that a part of the window shows. One more on each side is there
/// for the keyboard and for readers.
fn in_sight(
    count: usize,
    height: Pixels,
    list: Bounds<Pixels>,
    view: Bounds<Pixels>,
) -> Range<usize> {
    let row = |at: Pixels| ((at - list.top()) / height).max(0.);
    let first = (row(view.top()).floor() as usize).saturating_sub(1);
    let end = (row(view.bottom()).ceil() as usize + 1).min(count);
    first.min(end)..end
}

impl Element for ShownRows {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = (self.height * self.count as f32).into();
        style.flex_shrink = 0.;
        (w.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        let shown = in_sight(self.count, self.height, bounds, w.content_mask().bounds);
        let space = size(bounds.size.width, self.height).map(AvailableSpace::Definite);
        self.made = (self.make)(shown.clone(), w, cx);
        for (at, row) in shown.zip(&mut self.made) {
            row.layout_as_root(space, w, cx);
            row.prepaint_at(
                bounds.origin + point(px(0.), self.height * at as f32),
                w,
                cx,
            );
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        for row in &mut self.made {
            row.paint(w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn only_rows_in_sight_are_made() {
        let area = |top, height| Bounds::new(point(px(0.), px(top)), size(px(100.), px(height)));
        let shown = |top, view| in_sight(1000, px(20.), area(top, 20_000.), view);
        assert_eq!(shown(0., area(0., 100.)), 0..6);
        assert_eq!(shown(-1000., area(0., 100.)), 49..56);
        assert_eq!(shown(-19_950., area(0., 100.)), 996..1000);
        // Far above or below, there is at most the row beside it.
        assert_eq!(shown(500., area(0., 100.)), 0..1);
        assert!(shown(-30_000., area(0., 100.)).is_empty());
    }
}
