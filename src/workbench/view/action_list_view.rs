//! Draws the list of code actions at the cursor.
use super::*;
use action_list::{ACCEPT, Line, Open, PREVIEW};
use gpui::{AnyElement, App, AvailableSpace, Pixels, canvas, deferred, point, size};
use gpui_kit::base::POPUP_PRIORITY;

const ROW: f32 = 24.;
const FILTER: f32 = 36.;
const BAR: f32 = 26.;
const PAD: f32 = 4.;
/// What stays free below the list.
const MARGIN: f32 = 30.;
const LEAST_WIDTH: f32 = 160.;
const PLAIN: char = '\u{ea61}';
const DOWN: char = '\u{eab4}';
const RIGHT: char = '\u{eab6}';

fn glyph(name: &str) -> char {
    match name {
        "wrench" => '\u{eb65}',
        "surround-with" => '\u{ec24}',
        "symbol-file" => '\u{eb60}',
        "sparkle" => '\u{ec10}',
        _ => PLAIN,
    }
}

/// The line that a list belongs to, in a window.
#[derive(Clone, Copy)]
struct Space {
    window: f32,
    top: f32,
    bottom: f32,
}

impl Space {
    /// Whether the list goes above the line, and how high it can be.
    fn place(self, height: f32, was: Option<bool>) -> (bool, f32) {
        let most = self.window * 0.6;
        let below = (self.window - self.bottom - MARGIN).max(0.);
        let over = (self.top - PAD).max(0.);
        let above = was.unwrap_or(height.min(most) > below && over > below);
        (
            above,
            height.min(most).min(if above { over } else { below }),
        )
    }
}

impl Workbench {
    fn action_row(
        &self,
        open: &Open,
        at: usize,
        line: Line,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = theme::palette(cx);
        let dim = theme::color(cx, "descriptionForeground", colors.picker, colors.dim);
        let model = &open.model;
        let chosen = model.chosen == Some(line);
        let edge = theme::ink(cx, "menu.selectionBorder", 0, 0);
        let row = row()
            .id(("code-action", at))
            .flex_shrink_0()
            .h(px(ROW))
            .pl(px(6.))
            .pr(px(12.))
            .gap(px(6.))
            .rounded(px(3.))
            .follows(chosen, self)
            .when(chosen, |s| {
                s.bg(rgb(colors.hover)).inked(colors.hover_text).lined(edge)
            });
        #[cfg(feature = "smoke")]
        let row = {
            let owner = cx.weak_entity();
            row.relative().child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = owner.read_with(cx, |app, _| {
                            app.action_list.places.borrow_mut().push((line, bounds));
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
        };
        match line {
            Line::Group(group) => {
                let title = say(&model.groups[group].title).to_owned();
                let is_closed = model.is_closed(group);
                let twist = icons::codicon(if is_closed { RIGHT } else { DOWN });
                row.group("code-action-group")
                    .named(Role::TreeItem, title.clone())
                    .branch(1, Some(!is_closed))
                    .cursor_pointer()
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .when(!chosen, |s| s.text_color(rgb(dim)))
                    .child(div().flex_1().child(title))
                    .children(twist.map(|twist| {
                        div()
                            .when(!is_closed, |s| {
                                s.invisible()
                                    .group_hover("code-action-group", |s| s.visible())
                            })
                            .child(icon(&twist, 14., dim))
                    }))
                    .on_click(cx.listener(move |app, _, _, cx| app.toggle_actions(group, cx)))
                    .into_any_element()
            }
            Line::Action(ix) => {
                let item = &model.items[ix];
                let group = item.group.and_then(|group| model.groups.get(group));
                let name = item.icon.as_deref();
                let name = name.or_else(|| group?.icon.as_deref());
                let name = name.unwrap_or("light-bulb");
                let art = self.product_icons.glyph(Some(name), Some(glyph(name)));
                let off = item.disabled.is_some();
                let faint = theme::color(cx, "disabledForeground", colors.picker, colors.dim);
                let tint = match glyph(name) {
                    _ if off => faint,
                    PLAIN => theme::tint(cx, "editorLightBulb.foreground", 0xffcc00, 0xddb100),
                    _ => colors.icon,
                };
                let tip = match &item.disabled {
                    Some(reason) => Some(reason.clone()),
                    None => self.action_tip(item.preview, w, cx),
                };
                let level = if model.groups.is_empty() { 1 } else { 2 };
                row.named(Role::TreeItem, item.label.clone())
                    .branch(level, None)
                    .when(off, |s| s.text_color(rgb(faint)))
                    .when(!off, |s| s.cursor_pointer())
                    .children(art.map(|art| icon(&art, 12., tint)))
                    .child(
                        div()
                            .flex_1()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(item.label.clone()),
                    )
                    .children(open.keys[ix].clone().map(|key| {
                        div()
                            .flex_shrink_0()
                            .pl(px(16.))
                            .text_size(px(12.))
                            .text_color(rgb(dim))
                            .child(key)
                    }))
                    .when_some(tip, |s, tip| {
                        s.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                            .tooltip_show_delay(tip_delay::delay())
                    })
                    .on_mouse_move(cx.listener(move |app, _, _, cx| app.point_at_action(line, cx)))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.accept_action(Some(line), false, w, cx);
                    }))
                    .into_any_element()
            }
        }
    }

    /// "Enter to Apply, Ctrl+Enter to Preview"
    fn action_tip(&self, preview: bool, w: &Window, cx: &App) -> Option<String> {
        let key = |id| {
            let mut keys = action_list::keys(cx.platform_info().os);
            let key = keys.find_map(|(name, key)| (name == id).then_some(key));
            self.list_key(id, key.into_iter(), w, cx)
        };
        let apply = format!("{} to Apply", key(ACCEPT)?);
        let tip = match key(PREVIEW).filter(|_| preview) {
            Some(key) => format!("{apply}, {key} to Preview"),
            None => apply,
        };
        Some(phrase(&tip).into_owned())
    }

    /// Pages about these actions, and those that can't run now.
    fn action_bar(&self, open: &Open, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = &open.model;
        if open.help.is_empty() && !model.has_more() {
            return None;
        }
        let colors = theme::palette(cx);
        let ink = theme::color(cx, "textLink.activeForeground", colors.picker, colors.link);
        let link = |id: (&'static str, usize), title: String, cx: &App| {
            div()
                .id(id)
                .link(title.clone(), cx)
                .cursor_pointer()
                .whitespace_nowrap()
                .child(title)
        };
        let mut bar = row()
            .flex_shrink_0()
            .h(px(BAR))
            .pl(px(26.))
            .pr(px(8.))
            .gap(px(12.))
            .border_t_1()
            .border_color(theme::line(cx, "menu.separatorBackground"))
            .text_size(px(12.))
            .text_color(rgb(ink));
        for (ix, page) in open.help.iter().enumerate() {
            let tip = page.tooltip.clone().filter(|tip| !tip.is_empty());
            bar = bar.child(
                link(("code-action-page", ix), page.title.clone(), cx)
                    .when_some(tip, |s, tip| {
                        s.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                            .tooltip_show_delay(tip_delay::delay())
                    })
                    .on_click(cx.listener(move |app, _, w, cx| app.open_action_help(ix, w, cx))),
            );
        }
        if model.has_more() {
            let title = match model.all {
                true => say("Hide Disabled"),
                false => say("Show Disabled"),
            };
            bar = bar.child(
                link(("code-action-more", 0), title.to_string(), cx)
                    .on_click(cx.listener(|app, _, _, cx| app.toggle_disabled_actions(cx))),
            );
        }
        Some(bar.into_any_element())
    }

    /// The list, with this much room for all of its rows.
    fn action_popup(
        &self,
        most: (f32, f32),
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.action_list.open.as_ref()?;
        #[cfg(feature = "smoke")]
        self.action_list.places.borrow_mut().clear();
        let colors = theme::palette(cx);
        let back = theme::color(cx, "menu.background", colors.picker, colors.picker);
        let ink = theme::color(cx, "menu.foreground", back, colors.text);
        let border = theme::first_line(cx, &["editorHoverWidget.border", "menu.border"]);
        let model = &open.model;
        let rows: Vec<_> = (model.lines.iter().enumerate())
            .map(|(at, line)| self.action_row(open, at, *line, w, cx))
            .collect();
        let element = col()
            .id("code-actions")
            .occlude()
            .children(webview_cutout(cx))
            .track_focus(&open.focus)
            .rows(open.title.clone(), model.lines.len())
            .min_w(open.width.get().unwrap_or(px(LEAST_WIDTH)))
            .max_w(px(most.0))
            .p(px(PAD))
            .rounded(px(8.))
            .border_1()
            .border_color(border)
            .bg(rgb(back))
            .raised(colors)
            .text_color(rgb(ink))
            .text_size(px(13.))
            .on_key_down(cx.listener(|app, event, w, cx| app.type_in_actions(event, w, cx)))
            .on_mouse_down_out(cx.listener(|app, _, w, cx| app.hide_actions(true, w, cx)))
            .when(open.filtering, |s| {
                s.child(
                    row().flex_shrink_0().h(px(FILTER)).px(px(2.)).child(
                        Input::new(&open.query)
                            .aria_label(say("Filter items"))
                            .field(colors),
                    ),
                )
            })
            .child(
                col()
                    .id("code-action-rows")
                    .max_h(px(most.1))
                    .overflow_y_scroll()
                    .track_scroll(&open.scroll)
                    .children(rows),
            )
            .when(model.lines.is_empty(), |s| {
                s.child(
                    row()
                        .h(px(ROW))
                        .px(px(6.))
                        .text_color(rgb(colors.dim))
                        .child(say("No results found.")),
                )
            })
            .children(self.action_bar(open, cx));
        Some(element.into_any_element())
    }

    /// Where the list goes: below the line of the cursor, or above it.
    fn action_place(&self, w: &Window, cx: &App) -> Option<(f32, Space)> {
        let open = self.action_list.open.as_ref()?;
        let editor = open.editor.read(cx);
        let area = editor.input_bounds();
        let height = editor.line_height().unwrap_or(px(20.));
        let at = open.at.min(editor.text().len());
        let caret = editor
            .range_to_bounds(&(at..at))
            .map(|bounds| bounds.origin);
        let seen = |at: &gpui::Point<Pixels>| at.y > area.top() - height && at.y < area.bottom();
        // Without a cursor on the screen it is at the start of the text.
        let at = caret.filter(seen).unwrap_or(area.origin);
        let space = Space {
            window: w.viewport_size().height.into(),
            top: at.y.into(),
            bottom: (at.y + height).into(),
        };
        Some((at.x.into(), space))
    }

    /// Place this over everything else.
    pub(super) fn action_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        self.action_list.open.as_ref()?;
        let owner = cx.entity();
        let layer = canvas(
            move |_, w, cx| {
                let (left, space) = owner.read(cx).action_place(w, cx)?;
                let mut popup = owner.update(cx, |app, cx| {
                    let open = app.action_list.open.as_ref()?;
                    let mut frame = PAD * 2. + 2.;
                    frame += if open.filtering { FILTER } else { 0. };
                    let has_bar = !open.help.is_empty() || open.model.has_more();
                    frame += if has_bar { BAR } else { 0. };
                    let rows = open.model.lines.len().max(1) as f32 * ROW;
                    let (above, height) = space.place(rows + frame, open.above.get());
                    open.above.set(Some(above));
                    let wide = f32::from(w.viewport_size().width) * 0.8;
                    app.action_popup((wide, (height - frame).max(ROW)), w, cx)
                })?;
                let room = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
                let natural = popup.layout_as_root(room, w, cx);
                let open = owner.read(cx).action_list.open.as_ref()?;
                open.width.set(Some(natural.width));
                let right = w.viewport_size().width - natural.width - px(PAD);
                let top = match open.above.get() {
                    Some(true) => px(space.top) - natural.height,
                    _ => px(space.bottom),
                };
                let corner = point(px(left).min(right).max(px(PAD)), top.max(px(0.)));
                popup.prepaint_as_root(corner, room, w, cx);
                Some(popup)
            },
            |_, popup: Option<AnyElement>, w, cx| {
                if let Some(mut popup) = popup {
                    popup.paint(w, cx);
                }
            },
        );
        Some(deferred(layer.absolute()).with_priority(POPUP_PRIORITY))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_group_has_a_picture() {
        for name in ["wrench", "surround-with", "symbol-file", "sparkle"] {
            assert!(glyph(name) != PLAIN && icons::codicon(glyph(name)).is_some());
        }
        assert!(
            [PLAIN, DOWN, RIGHT]
                .map(icons::codicon)
                .iter()
                .all(Option::is_some)
        );
    }

    #[test]
    fn the_list_goes_where_there_is_more_room() {
        let line = |top: f32| Space {
            window: 800.,
            top,
            bottom: top + 20.,
        };
        let place = |top, height, above| {
            let (above, height) = line(top).place(height, above);
            (above, height.round())
        };
        assert_eq!(place(100., 200., None), (false, 200.));
        assert_eq!(place(600., 200., None), (true, 200.));
        // It stays on its side when it gets shorter.
        assert_eq!(place(600., 50., Some(true)), (true, 50.));
        assert_eq!(place(100., 900., None), (false, 480.));
        assert_eq!(place(500., 900., None), (true, 480.));
        assert_eq!(place(600., 200., Some(false)), (false, 150.));
    }
}
