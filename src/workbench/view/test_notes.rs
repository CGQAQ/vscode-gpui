//! Draws what test runs say behind the lines of a file.
use super::*;
use crate::workbench::{
    fonts::Letters,
    test_notes::{self, Home},
};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, PathBuilder, Pixels, Point, canvas, fill,
    point, size,
};
use gpui_kit::base::Scrollbar;
use gpui_kit::component::input::RopeExt;

const HEIGHT: f32 = 20.;
/// Between the text and the box of an error, whose arrow goes into it.
const GAP: f32 = 20.;
const ARROW: f32 = 10.;
const RIGHT: f32 = 20.;

/// Where a message starts, how wide it may be, and the height of its line.
pub(in crate::workbench) struct Spot {
    row: usize,
    at: Point<Pixels>,
    wide: Pixels,
    height: Pixels,
}

/// The place of a message behind the end of its line, if there is room.
pub(in crate::workbench) fn spot(
    row: usize,
    is_error: bool,
    end: Point<Pixels>,
    height: Pixels,
    letters: Pixels,
    clip: Bounds<Pixels>,
) -> Option<Spot> {
    let (gap, high) = match is_error {
        true => (px(GAP - ARROW), px(HEIGHT).min(height)),
        false => (letters * 4., height),
    };
    let at = end + point(gap, (height - high) / 2.);
    let wide = clip.right() - px(RIGHT) - at.x;
    (wide > px(30.)).then_some(Spot {
        row,
        at,
        wide,
        height,
    })
}

/// The left end of the box around an error.
fn arrow(back: u32, line: gpui::Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |area, _, w, _| {
            let tip = point(area.left(), area.center().y);
            let shoulder = area.left() + px(ARROW);
            let mut shape = PathBuilder::fill();
            shape.move_to(tip);
            shape.line_to(point(shoulder, area.top()));
            shape.line_to(area.top_right());
            shape.line_to(area.bottom_right());
            shape.line_to(point(shoulder, area.bottom()));
            shape.close();
            let mut edge = PathBuilder::stroke(px(1.));
            edge.move_to(area.top_right());
            edge.line_to(point(shoulder, area.top()));
            edge.line_to(tip);
            edge.line_to(point(shoulder, area.bottom()));
            edge.line_to(area.bottom_right());
            if let Ok(shape) = shape.build() {
                w.paint_path(shape, rgb(back));
            }
            if let Ok(edge) = edge.build() {
                w.paint_path(edge, line);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .w(px(ARROW + 5.))
    .h_full()
}

impl Workbench {
    fn test_note(
        &mut self,
        home: Home,
        spot: &Spot,
        letters: &Letters,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let note = test_notes::on(self.notes_at(home)?, spot.row)?;
        if self.peeks_at(note) {
            return None;
        }
        let opens = note.subject().is_some();
        let (text, whole) = (note.text().to_owned(), note.whole().trim_end().to_owned());
        let surface = theme::palette(cx).editor;
        let color = |name| theme::named(cx, name, surface);
        let own = row()
            .id(("test-note", spot.row))
            .max_w(spot.wide)
            .overflow_hidden();
        let own = if note.is_error() {
            let ink = color("testing.message.error.badgeForeground");
            let back = color("testing.message.error.badgeBackground");
            let line = theme::line(cx, "testing.message.error.badgeBorder");
            let icons = &self.product_icons;
            let glyph = icons.get("error", icons::drawn('\u{ea87}'));
            let glyph = icons.get("testing-failed-icon", glyph);
            let words = say("Peek Error");
            own.h(px(HEIGHT).min(spot.height))
                .relative()
                .named(Role::Button, format!("{words}: {text}"))
                .child(arrow(back, line))
                .child(
                    row()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .ml(px(ARROW + 4.))
                        .pr(px(3.))
                        .gap(px(3.))
                        .bg(rgb(back))
                        .border_color(line)
                        .border_t_1()
                        .border_r_1()
                        .border_b_1()
                        .rounded_r(px(2.))
                        .text_size(px(11.))
                        .text_color(rgb(ink))
                        .child(icon(glyph, 11., ink))
                        .child(div().min_w_0().truncate().child(text)),
                )
        } else {
            let ink = color("testing.message.info.decorationForeground");
            own.h(spot.height)
                .font(letters.font.clone())
                .text_size(letters.size)
                .text_color(rgb(ink))
                .when(opens, |s| s.named(Role::Button, text.clone()))
                .child(div().min_w_0().truncate().child(text))
                .tooltip(move |w, cx| Tooltip::new(whole.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
        };
        #[cfg(feature = "smoke")]
        let own = {
            let (row, view) = (spot.row, cx.entity());
            own.child(
                canvas(
                    move |area, _, cx| {
                        view.update(cx, |app, _| {
                            app.test_notes.places.insert((home, row), area);
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
        };
        let row = spot.row;
        let press = cx.listener(move |app, _, w, cx| {
            w.prevent_default();
            cx.stop_propagation();
            app.open_note(home, row, w, cx);
        });
        let own = own.when(opens, |s| {
            s.occlude()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, press)
        });
        Some(own.into_any_element())
    }

    /// The rows on the screen with a message, and where their text ends.
    fn note_spots(
        &self,
        state: &Entity<EditorState>,
        letters: &Letters,
        w: &Window,
        cx: &gpui::App,
    ) -> Option<(Bounds<Pixels>, Vec<Spot>)> {
        let notes = self.notes_in(state.entity_id())?;
        let editor = state.read(cx);
        let layout = guide_layer::Layout::new(editor, letters, w)?;
        let text = editor.text();
        let mut clip = layout.clip;
        clip.size.width -= Scrollbar::width();
        let visible = guide_layer::visible_rows(editor, editor.visible_row_range()?);
        let spots = visible.filter_map(|row| {
            let note = test_notes::on(notes, row)?;
            let end = text.line_end_offset(row);
            let caret = editor.range_to_bounds(&(end..end))?;
            let own = self.decorations.behind(state.entity_id(), end, letters, w);
            let end = point(caret.left() + own, caret.top());
            spot(row, note.is_error(), end, layout.height, letters.size, clip)
        });
        Some((layout.clip, spots.collect()))
    }

    /// Place this over the editor.
    pub(super) fn test_notes_layer(
        &self,
        state: &Entity<EditorState>,
        letters: &Letters,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        self.notes_in(state.entity_id())?;
        let home = Home::Editor(state.entity_id());
        let (state, own) = (state.clone(), letters.clone());
        let spots = move |app: &Self, w: &Window, cx: &App| app.note_spots(&state, &own, w, cx);
        Some(self.notes_canvas(home, spots, letters, cx))
    }

    /// Draws the messages of a text where it says.
    pub(in crate::workbench) fn notes_canvas<F>(
        &self,
        home: Home,
        spots: F,
        letters: &Letters,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<F>
    where
        F: Fn(&Self, &Window, &App) -> Option<(Bounds<Pixels>, Vec<Spot>)> + 'static,
    {
        let (owner, letters) = (cx.entity(), letters.clone());
        let notes = canvas(
            move |_, w, cx| {
                #[cfg(feature = "smoke")]
                owner.update(cx, |app, _| {
                    app.test_notes.places.retain(|(other, _), _| *other != home);
                });
                let (clip, spots) = spots(owner.read(cx), w, cx)?;
                let mask = Some(ContentMask { bounds: clip });
                let notes = w.with_content_mask(mask, |w| {
                    let mut notes = vec![];
                    for spot in spots {
                        let note =
                            owner.update(cx, |app, cx| app.test_note(home, &spot, &letters, cx));
                        let Some(mut note) = note else {
                            continue;
                        };
                        let room = size(spot.wide, spot.height).map(AvailableSpace::Definite);
                        note.prepaint_as_root(spot.at, room, w, cx);
                        notes.push(note);
                    }
                    notes
                });
                Some((mask, notes))
            },
            |_, notes: Option<(_, Vec<AnyElement>)>, w, cx| {
                let Some((mask, notes)) = notes else {
                    return;
                };
                w.with_content_mask(mask, |w| {
                    for mut note in notes {
                        note.paint(w, cx);
                    }
                });
            },
        );
        notes.absolute().inset_0().size_full()
    }

    /// A color behind the lines where tests have written something, if the
    /// theme has one. Place this under the editor.
    pub(super) fn test_notes_lines(
        &self,
        state: &Entity<EditorState>,
        letters: &Letters,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let notes = self.notes_in(state.entity_id())?;
        let color = theme::line(cx, "testing.message.info.lineBackground");
        let rows = notes.iter().filter(|note| !note.is_error());
        let rows: Vec<_> = rows.map(|note| note.row).collect();
        if color.a == 0. || rows.is_empty() {
            return None;
        }
        let (state, letters) = (state.clone(), letters.clone());
        let lines = canvas(
            |_, _, _| (),
            move |_, _, w, cx| {
                let editor = state.read(cx);
                let Some(layout) = guide_layer::Layout::new(editor, &letters, w) else {
                    return;
                };
                for row in rows {
                    if let Some(mut line) = editor.row_bounds(row) {
                        line.origin.x = layout.clip.left();
                        line.size.width = layout.clip.size.width - Scrollbar::width();
                        w.paint_quad(fill(line.intersect(&layout.clip), color));
                    }
                }
            },
        );
        Some(lines.absolute().inset_0().size_full())
    }
}
