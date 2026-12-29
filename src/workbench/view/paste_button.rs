//! Draws the button that offers other ways to paste or drop, and the sign that
//! an extension still works on one.
use super::*;
use gpui::{AnyElement, App, AvailableSpace, Bounds, Pixels, canvas, point, size};
use paste_choices::{DROP, PASTE};

const GLYPH: char = '\u{ec11}';
const WIDTH: f32 = 22.;

impl Workbench {
    /// Below the end of the text, as long as that is in view. Behind it in the
    /// last line of a cell, which has no room below.
    pub(in crate::workbench) fn choices_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let choices = self.extension_paste.choices.as_ref()?;
        let editor = choices.editor.read(cx);
        let end = editor.range_to_bounds(&(choices.at..choices.at))?;
        let area = editor.input_bounds();
        let height = editor.line_height()?;
        let mut corner = point(end.left(), end.top() + height);
        let is_cell = self.cell_behind(choices.editor.entity_id()).is_some();
        if is_cell && corner.y + height > area.bottom() {
            corner = point(end.left() + px(WIDTH / 2.), end.top());
        }
        let shown = end.top() >= area.top() && corner.y < area.bottom();
        shown.then(|| {
            let left = corner.x.min(area.right() - px(WIDTH)).max(area.left());
            Bounds::new(point(left, corner.y), size(px(WIDTH), px(WIDTH)))
        })
    }

    fn choices_button(&self, w: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let choices = self.extension_paste.choices.as_ref()?;
        let (id, title) = match choices.drop {
            true => (DROP, "Show drop options..."),
            false => (PASTE, "Show paste options..."),
        };
        let title = say(title);
        let mut keys = paste_choices::keys(cx.platform_info().os).into_iter();
        let keys = keys.find_map(|(name, keys)| (name == id).then_some(keys));
        let key = self.list_key(id, keys.into_iter(), w, cx);
        let title = key.map_or(title.to_owned(), |key| format!("{title} ({key})"));
        let colors = theme::palette(cx);
        let color = theme::tint(cx, "button.foreground", 0xffffff, 0xffffff);
        let editor = choices.editor.clone();
        let element = row()
            .id("paste-choices")
            .named(Role::Button, title.clone())
            .size_full()
            .justify_center()
            .occlude()
            .cursor_pointer()
            .rounded(px(4.))
            .shadow_md()
            .border_1()
            .border_color(rgb(colors.border))
            .filled(colors)
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(icon(&icons::codicon(GLYPH)?, 16., color))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    w.focus(&editor.focus_handle(cx), cx);
                    app.change_inserted(cx);
                }),
            );
        Some(element.into_any_element())
    }

    /// Where the paste begins, as high as its line.
    pub(in crate::workbench) fn wait_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let wait = self.extension_paste.wait.as_ref()?;
        let editor = wait.editor.read(cx);
        let at = wait.at.min(editor.text().len());
        let place = editor.range_to_bounds(&(at..at))?;
        let (area, height) = (editor.input_bounds(), editor.line_height()?);
        let shown = place.top() >= area.top() && place.top() < area.bottom();
        shown.then(|| Bounds::new(place.origin, size((height * 0.8).ceil(), height)))
    }

    fn wait_sign(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let wait = self.extension_paste.wait.as_ref()?;
        let colors = theme::palette(cx);
        let (title, editor) = (wait.title.clone(), wait.editor.clone());
        let center = || row().absolute().inset_0().items_center().justify_center();
        let cross = icon(
            self.product_icons.get("close", icons::CLOSE),
            14.,
            colors.text,
        );
        let element = div()
            .id("paste-wait")
            .group("paste-wait")
            .named(Role::Button, title.clone())
            .size_full()
            .relative()
            .occlude()
            .cursor_pointer()
            .bg(rgb(colors.editor))
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(
                center()
                    .group_hover("paste-wait", |s| s.invisible())
                    .child(self.status_spinner(colors.text)),
            )
            .child(
                center()
                    .invisible()
                    .group_hover("paste-wait", |s| s.visible())
                    .child(cross),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    w.focus(&editor.focus_handle(cx), cx);
                    app.stop_wait(cx);
                }),
            );
        Some(element.into_any_element())
    }

    /// Place this over the editor.
    pub(in crate::workbench) fn choices_layer(
        &self,
        state: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let paste = &self.extension_paste;
        let offers = (paste.choices.as_ref()).is_some_and(|choices| choices.editor == *state);
        let waits = (paste.wait.as_ref()).is_some_and(|wait| wait.editor == *state);
        if !offers && !waits {
            return None;
        }
        let owner = cx.entity();
        Some(
            canvas(
                move |_, w, cx| {
                    let app = owner.read(cx);
                    let button = app.choices_bounds(cx).filter(|_| offers);
                    let sign = app.wait_bounds(cx).filter(|_| waits);
                    let button = button.zip(owner.update(cx, |app, cx| app.choices_button(w, cx)));
                    let sign = sign.zip(owner.update(cx, |app, cx| app.wait_sign(cx)));
                    let parts = button.into_iter().chain(sign);
                    let placed = parts.map(|(place, mut part)| {
                        let space = place.size.map(AvailableSpace::Definite);
                        part.prepaint_as_root(place.origin, space, w, cx);
                        part
                    });
                    placed.collect::<Vec<_>>()
                },
                |_, parts: Vec<AnyElement>, w, cx| {
                    for mut part in parts {
                        part.paint(w, cx);
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn choices_place(&self, cx: &App) -> Option<Bounds<Pixels>> {
        self.choices_bounds(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_has_a_glyph() {
        assert!(icons::codicon(GLYPH).is_some());
    }
}
