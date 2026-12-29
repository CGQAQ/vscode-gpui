//! What the tools draw over the window.
use super::*;
use gpui::{
    AnyElement, AvailableSpace, Bounds, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    canvas, deferred, div, point, prelude::*, px, rems, rgb, rgba, size,
};
use gpui_kit::{base::POPUP_PRIORITY, component::scroll::ScrollableElement};
use hovers::rules;
use screencast::Chip;

/// Over everything else, also lists and menus.
const TOP: usize = POPUP_PRIORITY + 100;

fn frame([x, y, w, h]: areas::Area) -> gpui::Div {
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .rounded(px(2.))
}

impl Workbench {
    pub(in crate::workbench) fn developer_overlays(
        &self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut all = vec![];
        if self.developer.tokens.is_some() {
            all.push(self.token_overlay(cx).into_any_element());
        }
        if let Some((area, _)) = &self.developer.keys.frame {
            let marker = frame(*area)
                .bg(rgba(0xff000033))
                .border_2()
                .border_color(rgba(0xff0000cc));
            all.push(deferred(marker).with_priority(TOP).into_any_element());
        }
        if self.developer.cast.on {
            all.push(self.cast_overlay(w, cx));
        }
        if let Some(at) = self.developer.picking {
            let part = at.map(|at| self.part_at(at, w));
            let area = part.map(|part| match part {
                Some(part) => self.area_of(part, w),
                None => [0., 0., w.viewport_size().width.into(), self.frame.top],
            });
            let picker = div()
                .id("context-picker")
                .absolute()
                .inset_0()
                .occlude()
                .cursor(gpui::CursorStyle::Crosshair)
                .children(view::webview_cutout(cx))
                .on_mouse_move(cx.listener(|app, event: &MouseMoveEvent, _, cx| {
                    let at = [event.position.x.into(), event.position.y.into()];
                    app.developer.picking = Some(Some(at));
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, event: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        w.prevent_default();
                        let at = [event.position.x.into(), event.position.y.into()];
                        app.picked_context(at, w, cx);
                        cx.notify();
                    }),
                )
                .children(area.map(|area| frame(area).bg(rgba(0xff000080))));
            all.push(deferred(picker).with_priority(TOP).into_any_element());
        }
        all
    }

    fn cast_overlay(&self, w: &Window, cx: &mut Context<Self>) -> AnyElement {
        let cast = &self.developer.cast;
        let height = f32::from(w.viewport_size().height);
        let font = self.cast_number("fontSize");
        let line = font * 1.75;
        let strip = (!cast.chips.is_empty()).then(|| {
            let chips = cast.chips.iter().map(|chip| match chip {
                Chip::Title(text) => div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .mr(px(font / 4.))
                    .child(text.clone()),
                Chip::Key(text) => div()
                    .flex_shrink_0()
                    .px(px(8.))
                    .mr(px(6.))
                    .border_1()
                    .border_b_3()
                    .border_color(rgba(0xcccccc66))
                    .rounded(px(5.))
                    .bg(rgba(0xffffff0d))
                    .line_height(px(font * 1.35))
                    .child(text.clone()),
            });
            div()
                .absolute()
                .left_0()
                .w_full()
                .h(px(line))
                .bottom(px(height * self.cast_number("verticalOffset") / 100.))
                .bg(rgba(0x00000080))
                .children(view::webview_cutout(cx))
                .text_color(rgb(0xeeeeee))
                .text_size(px(font))
                .line_height(px(line))
                .overflow_hidden()
                .whitespace_nowrap()
                .flex()
                .items_center()
                .justify_center()
                .children(chips)
        });
        let owner = cx.weak_entity();
        let (mouse, color) = (cast.mouse, self.cast_color());
        let width = self.cast_number("mouseIndicatorSize");
        let circle = canvas(
            |_, _, _| {},
            move |_, _, w, _| {
                if let Some(([x, y], moved)) = mouse {
                    let width = if moved { width * 0.8 } else { width };
                    let corner = point(px(x - width / 2.), px(y - width / 2.));
                    w.paint_quad(gpui::quad(
                        Bounds::new(corner, size(px(width), px(width))),
                        px(width / 2.),
                        gpui::transparent_black(),
                        px(2.),
                        rgba(color),
                        gpui::BorderStyle::Solid,
                    ));
                }
                let set = move |mouse: Option<([f32; 2], bool)>, cx: &mut App| {
                    let _ = owner.update(cx, |app, cx| {
                        if app.developer.cast.mouse != mouse {
                            app.developer.cast.mouse = mouse;
                            cx.notify();
                        }
                    });
                };
                let place = |at: gpui::Point<gpui::Pixels>| [at.x.into(), at.y.into()];
                let (down, moves) = (set.clone(), set.clone());
                w.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase.capture() {
                        down(Some((place(event.position), false)), cx);
                    }
                });
                w.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() && mouse.is_some() {
                        let held = event.pressed_button.is_some();
                        moves(held.then(|| (place(event.position), true)), cx);
                    }
                });
                w.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        set(None, cx);
                    }
                });
            },
        )
        .absolute()
        .size_full();
        let layer = div().absolute().inset_0().children(strip).child(circle);
        deferred(layer).with_priority(TOP).into_any_element()
    }

    fn token_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = self.developer.tokens.as_ref()?;
        let colors = theme::palette(cx);
        let named =
            |key: &str, other: u32| theme::named_color(cx, key, colors.picker).unwrap_or(other);
        let back = named("editorHoverWidget.background", colors.picker);
        let border = named("editorHoverWidget.border", colors.input_border);
        let text = named("editorHoverWidget.foreground", colors.text);
        let letters = self.letters(None, "plaintext", cx);
        let rule = || div().h(px(1.)).w_full().my(px(6.)).bg(rgb(border));
        let content = card.content(cx);
        let body = match content {
            None => div().child(say("Loading...")),
            Some((_, _, parts)) if parts.is_empty() => {
                div().child("No grammar or semantic tokens available.")
            }
            Some((token, count, parts)) => {
                let title = div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(24.))
                    .child(
                        div()
                            .font(letters.font.clone())
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_size(rems(1.15))
                            .child(if token.is_empty() { " ".into() } else { token }),
                    )
                    .child(div().flex_shrink_0().text_size(px(11.)).child(count));
                let part = |rows: Vec<(String, String)>| {
                    let rows = rows.into_iter().map(|(name, value)| {
                        let lines = value.lines().map(str::to_owned).collect::<Vec<_>>();
                        div()
                            .flex()
                            .items_start()
                            .child(div().w(px(160.)).flex_shrink_0().child(name))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font(letters.font.clone())
                                    .children(lines.into_iter().map(|line| div().child(line))),
                            )
                    });
                    div().child(rule()).children(rows)
                };
                div().child(title).children(parts.into_iter().map(part))
            }
        };
        let element = div()
            .id("token-inspector")
            .relative()
            .size_full()
            .occlude()
            .children(view::webview_cutout(cx))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(back))
            .text_color(rgb(text))
            .text_size(px(13.))
            .line_height(px(19.))
            .shadow_lg()
            .child(
                div()
                    .id("token-inspector-body")
                    .size_full()
                    .p(px(10.))
                    .overflow_y_scroll()
                    .track_scroll(&card.scroll)
                    .child(body),
            )
            .vertical_scrollbar(&card.scroll);
        Some(element.into_any_element())
    }

    /// The line of the card in the window and the width of its editor.
    fn token_place(&self, w: &Window, cx: &App) -> Option<(rules::Place, f32)> {
        let card = self.developer.tokens.as_ref()?;
        let editor = card.editor.read(cx);
        let area = editor.input_bounds();
        let height = editor.line_height()?;
        let at = editor.range_to_bounds(&(card.at..card.at))?.origin;
        let middle = at.y + height / 2.;
        if middle < area.top() || middle > area.bottom() {
            return None;
        }
        let window = w.viewport_size();
        let place = rules::Place {
            window: (window.width.into(), window.height.into()),
            line: (at.y.into(), (at.y + height).into()),
            anchor: at.x.into(),
            first: at.x.into(),
            letter: 0.,
            above: false,
        };
        Some((place, area.size.width.into()))
    }

    /// Placed after the editor, whose geometry it uses.
    fn token_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.entity();
        deferred(
            canvas(
                move |_, w, cx| {
                    let (place, editor) = owner.read(cx).token_place(w, cx)?;
                    let mut card = owner.update(cx, |app, cx| app.token_card(cx))?;
                    let widest = (editor * 0.66).max(500.).min(place.window.0 - 20.);
                    let any = AvailableSpace::MaxContent;
                    let natural = card.layout_as_root(size(any, any), w, cx);
                    let width = (f32::from(natural.width).ceil() + 1.).clamp(100., widest);
                    let fixed = size(AvailableSpace::Definite(px(width)), any);
                    let height = card.layout_as_root(fixed, w, cx).height;
                    let (frame, _) = place.of((width, f32::from(height).ceil()));
                    card.prepaint_as_root(
                        point(px(frame.x), px(frame.y)),
                        size(px(frame.w), px(frame.h)).map(AvailableSpace::Definite),
                        w,
                        cx,
                    );
                    Some(card)
                },
                |_, card: Option<AnyElement>, w, cx| {
                    if let Some(mut card) = card {
                        card.paint(w, cx);
                    }
                },
            )
            .absolute(),
        )
        .with_priority(POPUP_PRIORITY)
    }
}
