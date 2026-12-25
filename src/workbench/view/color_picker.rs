//! Draws the boxes before the colors of a text, and the picker for them in a
//! hover or at the cursor.
use super::*;
use colors::{Color, Model, Picker, SLIDER, Slide};
use fonts::Letters;
use gpui::{
    AnyElement, App, AvailableSpace, BorderStyle, Bounds, ContentMask, CursorStyle, HitboxBehavior,
    Hsla, MouseUpEvent, Pixels, Point, WeakEntity, canvas, deferred, fill, linear_color_stop,
    linear_gradient, point, quad, rgba, size,
};
use gpui_kit::{
    base::POPUP_PRIORITY,
    component::{ActiveTheme, input::RopeExt},
};
use hover_card::Look;
use hovers::rules;

/// The side of a box before a color and its border, in font sizes.
const SIDE: f32 = 0.8;
const BORDER: f32 = 0.1;

/// The squares under a color that shows what is behind it.
const CHECK: f32 = 4.5;
const LIGHT_CHECK: u32 = 0xbbbbbb19;
const DARK_CHECK: u32 = 0x44444419;

const HEADER: f32 = 24.;
const PADDING: f32 = 8.;
const SHADE: (f32, f32) = (220., 150.);
const STRIP: f32 = 25.;
/// The strips are lower where a button is under them.
const LOW_STRIP: f32 = 122.;
const CLOSE_WIDTH: f32 = 22.;
const ORIGINAL_WIDTH: f32 = 74.;
/// The ring at the color in the box.
const RING: f32 = 10.;

const FORMAT: char = '\u{eac6}';

/// The colors of the rainbow, and where they are.
const HUES: [(f32, u32); 7] = [
    (0., 0xff0000),
    (0.17, 0xffff00),
    (0.33, 0x00ff00),
    (0.5, 0x00ffff),
    (0.67, 0x0000ff),
    (0.83, 0xff00ff),
    (1., 0xff0000),
];

fn pair(at: Point<Pixels>) -> (f32, f32) {
    (at.x.into(), at.y.into())
}

fn paint_checks(bounds: Bounds<Pixels>, w: &mut Window) {
    let side = CHECK * w.scale_factor();
    w.paint_quad(fill(bounds, rgba(LIGHT_CHECK)));
    w.paint_quad(fill(bounds, gpui::checkerboard(rgba(DARK_CHECK), side)));
}

fn paint_shade(bounds: Bounds<Pixels>, model: &Model, w: &mut Window) {
    let color = model.color;
    let full = Color::new(color.hue, 1., 1., 1.);
    let clear = |ink| linear_color_stop(rgba(ink), 1.);
    w.with_content_mask(Some(ContentMask { bounds }), |w| {
        w.paint_quad(fill(bounds, rgba(full.ink())));
        let white = linear_color_stop(rgba(0xffffffff), 0.);
        w.paint_quad(fill(bounds, linear_gradient(90., white, clear(0xffffff00))));
        let black = linear_color_stop(rgba(0x000000ff), 1.);
        let top = linear_color_stop(rgba(0), 0.);
        w.paint_quad(fill(bounds, linear_gradient(180., top, black)));
        let center = bounds.origin
            + point(
                bounds.size.width * color.saturation as f32,
                bounds.size.height * (1. - color.value as f32),
            );
        let ring = |side: f32, ink: u32| {
            let corner = center - point(px(side / 2.), px(side / 2.));
            let bounds = Bounds::new(corner, size(px(side), px(side)));
            let clear = gpui::transparent_black();
            quad(
                bounds,
                px(side / 2.),
                clear,
                px(1.),
                rgba(ink),
                BorderStyle::Solid,
            )
        };
        // A shadow keeps the ring visible on white.
        w.paint_quad(ring(RING + 2., 0x00000066));
        w.paint_quad(ring(RING, 0xffffffff));
    });
}

fn paint_strip(bounds: Bounds<Pixels>, slide: Slide, model: &Model, w: &mut Window) {
    if slide == Slide::Hue {
        for pair in HUES.windows(2) {
            let edge = |part: f32| (bounds.top() + bounds.size.height * part).round();
            let (top, bottom) = (edge(pair[0].0), edge(pair[1].0));
            let area =
                Bounds::from_corners(point(bounds.left(), top), point(bounds.right(), bottom));
            let stop = |index: usize| linear_color_stop(rgb(pair[index].1), index as f32);
            w.paint_quad(fill(area, linear_gradient(180., stop(0), stop(1))));
        }
    } else {
        paint_checks(bounds, w);
        let ink = model.color.ink();
        let from = linear_color_stop(rgba(ink | 0xff), 0.);
        let to = linear_color_stop(rgba(ink & !0xff), 1.);
        w.paint_quad(fill(bounds, linear_gradient(180., from, to)));
    }
    let mark = mark_of(bounds, model.mark(slide));
    let line = |bounds: Bounds<Pixels>, ink: u32| {
        let clear = gpui::transparent_black();
        quad(bounds, px(0.), clear, px(1.), rgba(ink), BorderStyle::Solid)
    };
    w.paint_quad(line(mark.dilate(px(1.)), 0x00000066));
    w.paint_quad(line(mark, 0xffffffb5));
}

/// The mark of a strip, which is a little wider.
fn mark_of(bounds: Bounds<Pixels>, part: f32) -> Bounds<Pixels> {
    let way = bounds.size.height - px(SLIDER);
    Bounds::new(
        point(bounds.left() - px(2.), bounds.top() + way * part),
        size(bounds.size.width + px(4.), px(SLIDER)),
    )
}

/// The box with the shades of a hue, or a strip. The mouse can leave it while
/// its button is down.
fn slider(
    owner: WeakEntity<Workbench>,
    picker: &Entity<Picker>,
    slide: Slide,
) -> impl IntoElement + use<> {
    let picker = picker.clone();
    canvas(
        |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, w, cx| {
            let model = &picker.read(cx).model;
            let is_held = model.slide == Some(slide);
            match slide {
                Slide::Shade => paint_shade(bounds, model, w),
                _ => paint_strip(bounds, slide, model, w),
            }
            let cursor = match slide {
                Slide::Shade => CursorStyle::Arrow,
                _ if is_held => CursorStyle::ClosedHand,
                _ => CursorStyle::OpenHand,
            };
            w.set_cursor_style(cursor, &hitbox);
            let area = pair(point(bounds.size.width, bounds.size.height));
            let move_to = move |app: &mut Workbench,
                                picker: &Entity<Picker>,
                                at: Point<Pixels>,
                                cx: &mut Context<Workbench>| {
                app.slide_color(picker, pair(at - bounds.origin), area, cx);
            };
            let (app, state) = (owner.clone(), picker.clone());
            w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                if !phase.bubble() || event.button != MouseButton::Left || !hitbox.is_hovered(w) {
                    return;
                }
                let on_mark = state.update(cx, |state, _| {
                    state.model.slide = Some(slide);
                    let mark = mark_of(bounds, state.model.mark(slide));
                    slide != Slide::Shade && mark.contains(&event.position)
                });
                let _ = app.update(cx, |app, cx| {
                    if !on_mark {
                        move_to(app, &state, event.position, cx);
                    }
                    cx.notify();
                });
            });
            if !is_held {
                return;
            }
            let (app, state) = (owner.clone(), picker.clone());
            w.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if !phase.capture() {
                    return;
                }
                let _ = app.update(cx, |app, cx| match event.pressed_button {
                    Some(MouseButton::Left) => move_to(app, &state, event.position, cx),
                    // The button went up where nobody saw it.
                    _ => app.pick_color(&state, cx),
                });
            });
            w.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && event.button == MouseButton::Left {
                    let _ = owner.update(cx, |app, cx| app.pick_color(&picker, cx));
                }
            });
        },
    )
    .size_full()
}

impl Workbench {
    /// The boxes before the colors of an editor.
    pub(in crate::workbench) fn swatch_layer(
        &self,
        editor: &Entity<EditorState>,
        letters: Letters,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let id = editor.entity_id();
        let shown = self
            .colors
            .of(id)
            .filter(|shown| !shown.swatches.is_empty())?;
        let shown = shown.clone();
        let (points, point_room) = self.point_rooms(id, cx);
        let border = match cx.theme().is_dark() {
            true => 0xeeeeee,
            false => 0x000000,
        };
        let (state, view, places) = (editor.clone(), editor.clone(), shown.places.clone());
        let owner = cx.weak_entity();
        Some(
            canvas(
                move |_, w, cx| {
                    let editor = state.read(cx);
                    let text = editor.text();
                    let space = letters.width(' ', w);
                    let side = letters.size * SIDE;
                    let area = editor.input_bounds();
                    let mut found = vec![];
                    for row in editor
                        .visible_row_range()
                        .into_iter()
                        .flat_map(|rows| guide_layer::visible_rows(editor, rows))
                    {
                        let line = text.line_start_offset(row)..=text.line_end_offset(row);
                        let from = shown
                            .swatches
                            .partition_point(|s| s.range.start < *line.start());
                        let swatches = shown.swatches[from..].iter();
                        for swatch in swatches.take_while(|s| line.contains(&s.range.start)) {
                            let start = swatch.range.start;
                            let Some(at) = editor.range_to_bounds(&(start..start)) else {
                                continue;
                            };
                            let icons = points.contains(&start) as usize * point_room;
                            let room = space * shown.spaces as f32;
                            let corner = point(
                                at.left() - space * icons as f32 - (room + side) / 2.,
                                at.top() + (at.size.height - side) / 2.,
                            );
                            let bounds = Bounds::new(corner, size(side, side));
                            if area.contains(&bounds.center()) {
                                found.push((bounds, start, swatch.color));
                            }
                        }
                    }
                    *places.borrow_mut() = found
                        .iter()
                        .map(|(bounds, start, _)| (*bounds, *start))
                        .collect();
                    found
                        .into_iter()
                        .map(|(bounds, start, color)| {
                            let hitbox = w.insert_hitbox(bounds, HitboxBehavior::Normal);
                            (bounds, start, color, hitbox)
                        })
                        .collect::<Vec<_>>()
                },
                move |_, found, w, cx| {
                    let mask = ContentMask {
                        bounds: view.read(cx).input_bounds(),
                    };
                    for (bounds, start, color, hitbox) in found {
                        w.with_content_mask(Some(mask), |w| {
                            let edge = bounds.size.width * (BORDER / SIDE);
                            let ink: Hsla = rgba(color.ink()).into();
                            let line = BorderStyle::Solid;
                            w.paint_quad(quad(bounds, px(0.), ink, edge, rgb(border), line));
                        });
                        w.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                        let (owner, view) = (owner.clone(), view.clone());
                        // The click also puts the cursor there.
                        w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                            if phase.capture()
                                && event.button == MouseButton::Left
                                && hitbox.is_hovered(w)
                            {
                                let _ = owner
                                    .update(cx, |app, cx| app.swatch_pressed(&view, start, cx));
                            }
                        });
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }

    /// The picker. At the cursor it has a button with this title.
    pub(super) fn color_picker(
        &self,
        picker: &Entity<Picker>,
        button: Option<&'static str>,
        look: Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let model = &picker.read(cx).model;
        let color = model.color;
        let [_, red, green, blue] = look.back.to_be_bytes();
        // What is behind the color shows through more than the color itself.
        let is_light = match color.alpha < 0.5 {
            true => colors::is_light([red, green, blue]),
            false => color.is_light(),
        };
        let ink = if is_light { 0x000000 } else { 0xffffff };
        let tip = |text: &'static str| {
            move |w: &mut Window, cx: &mut App| Tooltip::new(text).build(w, cx)
        };
        let (next, reset) = (picker.clone(), picker.clone());
        let picked = row()
            .id("color-picked")
            .named(Role::Button, format!("{}, change format", model.label()))
            .h_full()
            .justify_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .cursor_pointer()
            .bg(rgba(color.ink()))
            .text_color(rgb(ink))
            .tooltip(tip("Click to toggle color options (rgb/hsl/hex)"))
            .on_click(cx.listener(move |app, _, _, cx| app.next_color_format(&next, cx)))
            .map(|s| match button {
                Some(_) => s.w(px(SHADE.0 + PADDING)),
                None => s.flex_1(),
            })
            .children(icons::codicon(FORMAT).map(|svg| icon(&svg, 14., ink)))
            .child(div().mx(px(5.)).child(model.label().to_owned()));
        let original = div()
            .id("color-original")
            .named(Role::Button, "Original Color")
            .h_full()
            .cursor_pointer()
            .bg(rgba(model.original.ink()))
            .on_click(cx.listener(move |app, _, _, cx| app.reset_color(&reset, cx)))
            .map(|s| match button {
                Some(_) => s.flex_1(),
                None => s.w(px(ORIGINAL_WIDTH)),
            });
        let close = button.map(|_| {
            let hover = theme::named_color(cx, "toolbar.hoverBackground", look.back);
            row()
                .id("color-close")
                .named(Role::Button, "Close")
                .h_full()
                .w(px(CLOSE_WIDTH))
                .justify_center()
                .border_l_1()
                .border_color(rgb(look.border))
                .bg(rgb(look.back))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(hover.unwrap_or(look.back))))
                .on_click(cx.listener(|app, _, w, cx| app.hide_color_picker(w, cx)))
                .child(icon(
                    self.product_icons.get("close", icons::CLOSE),
                    16.,
                    look.text,
                ))
        });
        let owner = cx.weak_entity();
        let strip_height = if button.is_some() { LOW_STRIP } else { SHADE.1 };
        let strip = |slide| {
            div()
                .ml(px(PADDING))
                .w(px(STRIP))
                .h(px(strip_height))
                .flex_shrink_0()
                .child(slider(owner.clone(), picker, slide))
        };
        let write = button.map(|title| {
            let colors = theme::palette(cx);
            row()
                .id("color-insert")
                .named(Role::Button, title)
                .absolute()
                .right(px(PADDING))
                .bottom(px(PADDING))
                .w(px(58.))
                .h(px(20.))
                .justify_center()
                .rounded(px(2.))
                .filled(colors)
                .text_size(px(13.))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(colors.button_hover)))
                .on_click(cx.listener(|app, _, w, cx| app.insert_color(w, cx)))
                .child(title)
        });
        let checks = canvas(|_, _, _| (), |bounds, _, w, _| paint_checks(bounds, w));
        col()
            .w_full()
            .flex_shrink_0()
            .child(
                row()
                    .relative()
                    .h(px(HEADER))
                    .w_full()
                    .line_height(px(HEADER))
                    .child(checks.absolute().inset_0().size_full())
                    .child(picked)
                    .child(original)
                    .children(close),
            )
            .child(
                row()
                    .relative()
                    .items_start()
                    .p(px(PADDING))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(SHADE.0))
                            .h(px(SHADE.1))
                            .child(slider(owner.clone(), picker, Slide::Shade)),
                    )
                    .child(strip(Slide::Opacity))
                    .child(strip(Slide::Hue))
                    .children(write),
            )
    }

    fn standalone_picker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let standalone = self.colors.standalone.as_ref()?;
        let picker = standalone.picker.as_ref()?;
        let look = Look::new(cx);
        let title = match standalone.replaces {
            true => "Replace",
            false => "Insert",
        };
        let font = self.standalone_letters(cx).size;
        let element = col()
            .id("color-picker")
            .named(Role::Group, "Color Picker")
            .w(px(rules::WITH_COLOR + 2.))
            .occlude()
            .children(webview_cutout(cx))
            .track_focus(&standalone.focus)
            .border_1()
            .border_color(rgb(look.border))
            .bg(rgb(look.back))
            .text_color(rgb(look.text))
            .text_size(font)
            .child(self.color_picker(picker, Some(title), look, cx));
        Some(element.into_any_element())
    }

    /// The settings of this file and language count for the picker at the
    /// cursor.
    fn standalone_text(&self) -> (Option<&Path>, &str) {
        let tab = self.tabs.get(self.active);
        let text = tab.and_then(Tab::placed_text);
        text.map_or((None, "plaintext"), |(doc, path)| (path, doc.language()))
    }

    fn standalone_letters(&self, cx: &App) -> Letters {
        let (path, language) = self.standalone_text();
        self.letters(path, language, cx)
    }

    /// Where the picker at the cursor goes, or none while the cursor is not on
    /// the screen.
    fn standalone_place(&self, w: &Window, cx: &App) -> Option<rules::Place> {
        let standalone = self.colors.standalone.as_ref()?;
        let editor = standalone.editor.read(cx);
        let (area, height) = (editor.input_bounds(), editor.line_height()?);
        let at = editor
            .range_to_bounds(&(standalone.at..standalone.at))?
            .origin;
        let middle = at.y + height / 2.;
        if middle < area.top() || middle > area.bottom() {
            return None;
        }
        let (path, language) = self.standalone_text();
        let window = w.viewport_size();
        Some(rules::Place {
            window: (window.width.into(), window.height.into()),
            line: (at.y.into(), (at.y + height).into()),
            anchor: at.x.into(),
            first: at.x.into(),
            letter: 0.,
            above: self.settings.hovering(path, language).above,
        })
    }

    /// The picker at the cursor. It is placed after the editor, whose geometry
    /// it uses.
    pub(super) fn color_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.colors.standalone.as_ref()?.picker.as_ref()?;
        let owner = cx.entity();
        Some(
            deferred(
                canvas(
                    move |_, w, cx| {
                        let Some(place) = owner.read(cx).standalone_place(w, cx) else {
                            let owner = owner.downgrade();
                            w.defer(cx, move |w, cx| {
                                let _ = owner.update(cx, |app, cx| app.hide_color_picker(w, cx));
                            });
                            return None;
                        };
                        let mut picker = owner.update(cx, |app, cx| app.standalone_picker(cx))?;
                        let room = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
                        let natural = picker.layout_as_root(room, w, cx);
                        let (frame, _) = place.of((natural.width.into(), natural.height.into()));
                        picker.prepaint_as_root(point(px(frame.x), px(frame.y)), room, w, cx);
                        let app = owner.read(cx);
                        app.colors.standalone.as_ref()?.frame.set(Some(frame));
                        Some(picker)
                    },
                    |_, picker: Option<AnyElement>, w, cx| {
                        if let Some(mut picker) = picker {
                            picker.paint(w, cx);
                        }
                    },
                )
                .absolute(),
            )
            .with_priority(POPUP_PRIORITY),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_of_a_strip_stays_in_it() {
        let strip = Bounds::new(point(px(10.), px(100.)), size(px(25.), px(150.)));
        let top = mark_of(strip, 0.);
        assert_eq!((top.left(), top.right()), (px(8.), px(37.)));
        assert_eq!(top.top(), strip.top());
        assert_eq!(mark_of(strip, 1.).bottom(), strip.bottom());
        assert!(icons::codicon(FORMAT).is_some());
        assert!(HUES.is_sorted_by_key(|(part, _)| *part));
    }
}
