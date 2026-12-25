//! Draws the tests of a file as buttons beside its line numbers.
use super::*;
use crate::workbench::{
    decorations::Icons,
    fonts::Letters,
    test_marks::{Look, Placed, on},
};
use decoration_layer::COLUMN;
use gpui::{AnyElement, AvailableSpace, Bounds, EntityId, Pixels, canvas, point, size};
use std::{collections::HashMap, rc::Rc};

/// Where the buttons of an editor are.
pub(in crate::workbench) struct Lane {
    pub left: Pixels,
    pub wide: Pixels,
    pub height: Pixels,
    pub area: Bounds<Pixels>,
    /// The rows on the screen that have a test, and where they start.
    pub rows: Vec<(usize, Pixels)>,
}

impl Workbench {
    pub(super) fn test_marks_layer(
        &self,
        state: &Entity<EditorState>,
        letters: &Letters,
        lines: lines::Lines,
        icons: Icons,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let marks = self.tests_beside(state.entity_id())?.clone();
        if icons == Icons::Hidden || marks.is_empty() {
            return None;
        }
        let (owner, state, letters) = (cx.entity(), state.clone(), letters.clone());
        let buttons = canvas(
            move |place, w, cx| {
                let editor = state.read(cx);
                let height = editor.line_height()?;
                let wide = height * COLUMN;
                let left = match icons {
                    Icons::Beside => place.left(),
                    _ => lines::numbers_left(editor, &lines, &letters, w)? - wide,
                };
                let visible = guide_layer::visible_rows(editor, editor.visible_row_range()?);
                let rows = visible.filter(|row| on(&marks, *row).is_some());
                let rows = rows.filter_map(|row| Some((row, editor.row_bounds(row)?.top())));
                let lane = Lane {
                    left,
                    wide,
                    height,
                    area: editor.input_bounds(),
                    rows: rows.collect(),
                };
                let (id, corner) = (state.entity_id(), point(lane.left, lane.area.top()));
                let room = size(wide, lane.area.size.height).map(AvailableSpace::Definite);
                let mut buttons =
                    owner.update(cx, |app, cx| app.test_buttons(id, &marks, &lane, cx));
                buttons.prepaint_as_root(corner, room, w, cx);
                Some(buttons)
            },
            |_, buttons: Option<AnyElement>, w, cx| {
                if let Some(mut buttons) = buttons {
                    buttons.paint(w, cx);
                }
            },
        );
        Some(buttons.absolute().inset_0().size_full())
    }

    fn test_picture(&self, look: Look) -> Vec<u8> {
        let mut names = look.names.iter();
        let own = names.find_map(|name| self.product_icons.lookup(name));
        let own = own.map(<[u8]>::to_vec);
        own.or_else(|| icons::codicon(look.glyph))
            .unwrap_or_else(|| testing::RUN.to_vec())
    }

    /// One button for each line, also in a comparison.
    pub(in crate::workbench) fn test_buttons(
        &mut self,
        editor: EntityId,
        marks: &Rc<[Placed]>,
        lane: &Lane,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        #[cfg(feature = "smoke")]
        for (row, top) in &lane.rows {
            let middle = point(lane.left + lane.wide / 2., *top + lane.height / 2.);
            self.test_marks.places.insert((editor, *row), middle);
        }
        let (_, setting) = self.test_click(false);
        let (alt, side) = (self.alt_held(), f32::from(lane.height).min(16.));
        let (click, _) = self.test_click(alt);
        let surface = theme::palette(cx).editor;
        let mut pictures = HashMap::<Look, Vec<u8>>::new();
        let mut buttons = div()
            .id(("test-marks", editor))
            .relative()
            .w(lane.wide)
            .h(lane.area.size.height)
            .overflow_hidden();
        for &(line, top) in &lane.rows {
            let Some(placed) = on(marks, line) else {
                continue;
            };
            let look = placed.mark.look(setting, alt);
            let picture = pictures
                .entry(look)
                .or_insert_with(|| self.test_picture(look));
            let picture = icon(picture, side, theme::named(cx, look.color, surface));
            let press = cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                if event.button == MouseButton::Middle {
                    return;
                }
                w.prevent_default();
                cx.stop_propagation();
                app.click_tests(editor, line, event, w, cx);
            });
            buttons = buttons.child(
                row()
                    .id(line)
                    .named(Role::Button, placed.mark.words())
                    .absolute()
                    .left_0()
                    .top(top - lane.area.top())
                    .w(lane.wide)
                    .h(lane.height)
                    .justify_center()
                    .cursor_pointer()
                    .tooltip(move |w, cx| Tooltip::new(click.tip()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
                    .child(picture)
                    .on_any_mouse_down(press),
            );
        }
        buttons.into_any_element()
    }
}
