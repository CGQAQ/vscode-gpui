//! Where the parts of the window are, for frames around them.
use super::*;
use arrangement::Columns;
use panel_position::{Layout, Position};
use parts::Part;

/// The left and the top edge, the width and the height.
pub type Area = [f32; 4];

struct Plan<'a> {
    window: [f32; 2],
    /// The height of the bars above.
    top: f32,
    status: f32,
    /// The primary side bar is at the right edge.
    right: bool,
    columns: &'a Columns,
    panel: &'a Layout,
}

impl Plan<'_> {
    fn area(&self, part: Part) -> Area {
        let [width, height] = self.window;
        let top = self.top;
        let Columns { rail, bars, under } = self.columns;
        let high = (height - top - self.status).max(0.);
        let [left, right] = self.columns.outer();
        let wide = (width - left - right).max(0.);
        let Layout { origin, editor, .. } = self.panel;
        let bar = |at: usize| {
            let x = match at {
                0 => rail[0],
                _ => width - rail[1] - bars[1],
            };
            let [y, high] = match under[at] {
                true => [origin[1], editor[1]],
                false => [top, high],
            };
            [x, y, bars[at], high]
        };
        match part {
            Part::Editor => [origin[0], origin[1], editor[0], editor[1]],
            Part::Status => [0., height - self.status, width, self.status],
            Part::Activity if rail[0] > 0. => [0., top, rail[0], high],
            Part::Activity => [width - rail[1], top, rail[1], high],
            Part::Primary => bar(usize::from(self.right)),
            Part::Secondary => bar(usize::from(!self.right)),
            Part::Panel if self.panel.maximized => [left, top, wide, high],
            Part::Panel => {
                let [w, h] = self.panel.panel;
                match self.panel.position {
                    Position::Left => [left, top, w, high],
                    Position::Right => [left + wide - w, top, w, high],
                    Position::Top => [left, top, wide, h],
                    Position::Bottom => [left, top + high - h, wide, h],
                }
            }
        }
    }
}

fn holds([x, y, w, h]: Area, [left, top]: [f32; 2]) -> bool {
    left >= x && left < x + w && top >= y && top < y + h
}

impl Workbench {
    pub(super) fn area_of(&self, part: Part, w: &Window) -> Area {
        let size = w.viewport_size();
        let area = Plan {
            window: [size.width.into(), size.height.into()],
            top: self.window_top(),
            status: self.status_height(),
            right: self.side_right(),
            columns: &self.columns(),
            panel: &self.panel_layout(w),
        }
        .area(part);
        // The one of the editors is without the gaps already.
        if matches!(part, Part::Editor | Part::Status) {
            return area;
        }
        let [x, y, width, height] = area;
        self.card(part).map_or(area, |card| {
            let [[x, y], [width, height]] = card.inside([x, y], [width, height]);
            [x, y, width, height]
        })
    }

    /// The part of the window at a place. None for the title bar.
    pub(super) fn part_at(&self, at: [f32; 2], w: &Window) -> Option<Part> {
        Part::RING
            .into_iter()
            .find(|part| self.part_visible(*part) && holds(self.area_of(*part, w), at))
    }

    /// What has the keyboard: a text field of an editor or a part of the
    /// window.
    pub(super) fn focused_area(&self, w: &Window, cx: &App) -> Area {
        let editor = self.tabs.get(self.active).and_then(Tab::editor);
        if let Some(editor) = editor.filter(|e| e.focus_handle(cx).is_focused(w)) {
            let bounds = editor.read(cx).input_bounds();
            return [
                bounds.left().into(),
                bounds.top().into(),
                bounds.size.width.into(),
                bounds.size.height.into(),
            ];
        }
        match self.focused_part(w, cx) {
            Some(part) => self.area_of(part, w),
            None => {
                let size = w.viewport_size();
                [0., 0., size.width.into(), size.height.into()]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOP: f32 = 35.;

    fn plan(position: Position, under: [bool; 2]) -> (Columns, Layout) {
        let columns = Columns {
            rail: [48., 0.],
            bars: [200., 100.],
            under,
        };
        let [left, right] = columns.outer();
        let layout = Layout::fit(
            position,
            true,
            [left, TOP],
            [1000. - left - right, 600. - TOP - 22.],
            [100.; 2],
            [200.; 2],
        )
        .between(columns.inner());
        (columns, layout)
    }

    fn area(part: Part, right: bool, (columns, panel): &(Columns, Layout)) -> Area {
        Plan {
            window: [1000., 600.],
            top: TOP,
            status: 22.,
            right,
            columns,
            panel,
        }
        .area(part)
    }

    #[test]
    fn parts_fill_the_window_without_a_gap() {
        for (position, under) in [
            (Position::Bottom, [false; 2]),
            (Position::Bottom, [true, false]),
            (Position::Top, [true; 2]),
            (Position::Left, [false; 2]),
            (Position::Right, [false; 2]),
        ] {
            let plan = plan(position, under);
            let size: f32 = (Part::RING.iter())
                .map(|part| area(*part, false, &plan))
                .map(|[_, _, w, h]| w * h)
                .sum();
            assert_eq!(size, 1000. * (600. - TOP), "{position:?} {under:?}");
            for x in [10., 100., 300., 500., 950.] {
                for y in [40., 200., 400., 590.] {
                    let found = (Part::RING.iter())
                        .filter(|part| holds(area(**part, false, &plan), [x, y]))
                        .count();
                    assert_eq!(found, 1, "{position:?} {under:?} {x} {y}");
                }
            }
        }
    }

    #[test]
    fn side_bars_follow_their_side_and_the_panel() {
        let below = plan(Position::Bottom, [true, false]);
        assert_eq!(area(Part::Primary, false, &below), [48., 35., 200., 343.]);
        assert_eq!(
            area(Part::Secondary, false, &below),
            [900., 35., 100., 543.]
        );
        assert_eq!(area(Part::Panel, false, &below), [48., 378., 852., 200.]);
        assert_eq!(area(Part::Editor, false, &below), [248., 35., 652., 343.]);
        // The first column is the secondary side bar now.
        assert_eq!(area(Part::Secondary, true, &below)[0], 48.);
        assert_eq!(area(Part::Primary, true, &below)[0], 900.);
    }
}
