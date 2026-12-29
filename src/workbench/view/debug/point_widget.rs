//! Draws the widget for a breakpoint over rows that the editor leaves empty
//! below its line.
use super::*;
use crate::workbench::{
    debug::edit::{ACCEPT, AROUND, CONTEXT, Field, Part, Widget},
    locale::Textarea,
};
use gpui::{AnyElement, AvailableSpace, ContentMask, point, rgba, size};
use gpui_kit::component::Sizable;

/// The line above and below it. It has no name in themes.
const EDGE: u32 = 0x007acc;

impl Workbench {
    /// An editor with the widget between its lines. Escape closes it from the
    /// text around it too.
    pub(in crate::workbench) fn with_point_widget(
        &self,
        editor: &Entity<EditorState>,
        content: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        match self.point_widget_layer(editor, cx) {
            Some(layer) => div()
                .relative()
                .size_full()
                .key_context(AROUND)
                .child(content)
                .child(layer),
            None => content,
        }
    }

    fn point_widget_layer(
        &self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (line, rows) = self.point_widget_rows(editor, cx)?;
        let widget = self.debug.widget.as_ref()?;
        let state = editor.read(cx);
        let below = [
            self.quick_diff_rows(editor),
            self.peek_rows(editor, cx),
            self.exception_rows(editor),
        ];
        let below = below.into_iter().flatten().filter(|(at, _)| *at == line);
        let above = self.rows_below(editor, line, cx) + below.map(|(_, rows)| rows).sum::<usize>();
        let height = f32::from(state.line_height()?);
        let content = self.point_widget_view(widget, rows - 1, height, cx);
        let (reveal, area) = (widget.reveal.clone(), widget.area.clone());
        let owner = cx.weak_entity();
        let in_cell = self.cell_behind(editor.entity_id()).is_some();
        let editor = editor.clone();
        let layer = canvas(
            move |_, w, cx| {
                let state = editor.read(cx);
                let bounds = state.input_bounds();
                let h = state.line_height()?;
                let top = match state.row_bounds(line) {
                    Some(row) => row.bottom(),
                    // The line itself can have left the screen.
                    None => {
                        let end = Pos {
                            line,
                            character: usize::MAX,
                        };
                        let row = scrolling::row(state, end.byte(state.text())) + 1;
                        bounds.top() + px(state.scroll_y_f64() as f32) + h * row as f32
                    }
                };
                let top = top + h * above as f32;
                let height = h * rows as f32;
                let reveals = reveal.take();
                if reveals && in_cell {
                    let (owner, editor) = (owner.clone(), editor.clone());
                    w.defer(cx, move |_, cx| {
                        let _ = owner.update(cx, |app, cx| {
                            app.show_below_line(&editor, line, above + rows + 1, cx);
                        });
                    });
                } else if reveals {
                    // The line above and one below stay visible too.
                    let hidden = top + height + h - bounds.bottom();
                    let room = top - h * (above + 1) as f32 - bounds.top();
                    let by = match room < px(0.) {
                        true => room,
                        false => hidden.clamp(px(0.), room),
                    };
                    if by != px(0.) {
                        let (editor, to) = (editor.clone(), state.scroll_y_f64() - f64::from(by));
                        w.defer(cx, move |_, cx| {
                            editor.update(cx, |state, cx| state.set_scroll_y_f64(to, cx));
                        });
                    }
                }
                if top + height <= bounds.top() || top >= bounds.bottom() {
                    area.take();
                    return None;
                }
                let place =
                    gpui::Bounds::new(point(bounds.left(), top), size(bounds.size.width, height));
                area.set(place.intersect(&bounds));
                let mut layer = div()
                    .w(place.size.width)
                    .h(place.size.height)
                    .child(content)
                    .into_any_element();
                let space = place.size.map(AvailableSpace::Definite);
                layer.prepaint_as_root(place.origin, space, w, cx);
                Some((layer, bounds))
            },
            |_, shown, w, cx| {
                if let Some((mut layer, bounds)) = shown {
                    let mask = ContentMask { bounds };
                    w.with_content_mask(Some(mask), |w| layer.paint(w, cx));
                }
            },
        );
        let layer = layer.absolute().top_0().left_0().size_full();
        Some(layer.into_any_element())
    }

    fn point_widget_view(
        &self,
        widget: &Widget,
        lines: usize,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let (path, language) = self.scope_of(&widget.editor).unwrap_or_default();
        let letters = self.letters(path, language, cx);
        let answer = match widget.field {
            Field::Trigger => row()
                .flex_1()
                .min_w_0()
                .gap(px(10.))
                .child(self.widget_list(widget, Part::Triggers, cx).w(px(300.)))
                .child(
                    self.widget_part(widget, Part::Ok, say("OK").into(), cx)
                        .flex_shrink_0()
                        .px(px(8.))
                        .h(px(22.))
                        .rounded(px(2.))
                        .filled(colors)
                        .hover(|s| s.bg(rgb(colors.button_hover)))
                        .child(say("OK"))
                        .on_click(cx.listener(|app, _, w, cx| app.command(&Cmd(ACCEPT), w, cx))),
                )
                .into_any_element(),
            _ => {
                let hint = widget.hint.clone();
                div()
                    .id("breakpoint-input")
                    .flex_1()
                    .min_w_0()
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
                    .child(
                        Textarea::new(&widget.input)
                            .appearance(false)
                            .bordered(false)
                            .xsmall()
                            .aria_label(phrase(widget.field.label()).into_owned())
                            .h(px(height * lines as f32))
                            .text_color(rgb(colors.editor_text))
                            .font(letters.font)
                            .text_size(letters.size)
                            .line_height(px(height)),
                    )
                    .into_any_element()
            }
        };
        row()
            .id("breakpoint-widget")
            .named(Role::Group, "Breakpoint")
            .key_context(CONTEXT)
            .occlude()
            .size_full()
            .gap(px(10.))
            .px(px(10.))
            .border_y_1()
            .border_color(rgb(EDGE))
            .bg(rgb(colors.editor))
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(self.widget_list(widget, Part::Fields, cx).flex_shrink_0())
            .when(self.widget_has_modes(), |s| {
                s.child(self.widget_list(widget, Part::Modes, cx).flex_shrink_0())
            })
            .child(answer)
    }

    /// Something that has the keyboard besides the input.
    fn widget_part(
        &self,
        widget: &Widget,
        part: Part,
        name: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let ring = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        let place = widget.places[part as usize].clone();
        row()
            .id(("breakpoint-part", part as usize))
            .named(Role::Button, name)
            .relative()
            .cursor_pointer()
            .track_focus(&widget.focus[part as usize])
            .border_1()
            .border_color(rgba(0))
            .focus(move |s| s.border_color(rgb(ring)))
            .on_key_down(cx.listener(move |app, event, w, cx| app.widget_key(part, event, w, cx)))
            .child(
                canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
    }

    fn widget_list(&self, widget: &Widget, part: Part, cx: &mut Context<Self>) -> Stateful<Div> {
        let (entries, at) = self.widget_entries(part, cx);
        let name = match part {
            Part::Fields => "Breakpoint Type",
            Part::Modes => "Mode",
            _ => "Select breakpoint",
        };
        let chosen = at.and_then(|at| entries.get(at));
        let label = chosen.map_or_else(|| name.to_owned(), |entry| entry.label.clone());
        let label = match part {
            Part::Fields => phrase(&label).into_owned(),
            _ => label,
        };
        let detail = chosen.map(|entry| entry.detail.clone());
        let ring = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        let chevron = self.product_icons.get("chevron-down", icons::CHEVRON_DOWN);
        let color = theme::palette(cx);
        self.widget_part(widget, part, roles::words([name, &label]), cx)
            .min_w(px(100.))
            .h(px(22.))
            .pl(px(8.))
            .pr(px(4.))
            .gap(px(6.))
            .dropdown(cx)
            .focus(move |s| s.border_color(rgb(ring)))
            .child(div().flex_shrink_0().child(label))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(color.dim))
                    .children(detail),
            )
            .child(icon(chevron, 14., color.icon))
            .on_click(cx.listener(move |app, _, w, cx| app.show_widget_menu(part, w, cx)))
    }
}
