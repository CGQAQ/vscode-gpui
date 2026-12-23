//! The hint in an empty document, where its text would start.
use super::*;
use fonts::Letters;
use gpui::{AvailableSpace, MouseButton, Pixels, canvas, point, size};

impl Workbench {
    pub(super) fn empty_hint_layer(
        &self,
        state: &Entity<EditorState>,
        letters: &Letters,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if !self.has_empty_hint(state, cx) {
            return None;
        }
        let colors = theme::palette(cx);
        let color = |key, usual| theme::named_color(cx, key, colors.editor).unwrap_or(usual);
        let faint = color("input.placeholderForeground", colors.dim);
        let blue = color("textLink.foreground", colors.link);
        let link = |id: &'static str, title: &'static str| {
            div()
                .id(id)
                .flex_shrink_0()
                .cursor_pointer()
                .text_color(rgb(blue))
                .hover(|link| link.underline())
                // The editor would take the click otherwise.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(title)
        };
        let target = state.clone();
        let language = link("empty-hint-language", "Select a language").on_click(cx.listener(
            move |app, _, w, cx| {
                let index = app
                    .tabs
                    .iter()
                    .position(|tab| tab.editor() == Some(&target));
                if let Some(index) = index {
                    app.activate(index, w, cx);
                }
                app.command(&Cmd("languageMode"), w, cx);
            },
        ));
        let stop = link("empty-hint-stop", "don't show")
            .on_click(cx.listener(|app, _, _, cx| app.stop_empty_hint(cx)));
        let keys = match self.palette_shortcut("languageMode", "cmd-k m", cx) {
            keys if keys.is_empty() => String::new(),
            keys => format!("({keys}) "),
        };
        let system = cx.text_system();
        let space = system.layout_width(system.resolve_font(&letters.font), letters.size, ' ');
        // Words go to the next line where the editor ends.
        let words = |text: &str| -> Vec<SharedString> {
            text.split(' ').map(|word| word.to_owned().into()).collect()
        };
        let hint = div()
            .flex()
            .flex_wrap()
            .pl(px(4.))
            .gap_x(space)
            .line_height(height)
            .whitespace_nowrap()
            .font(letters.font.clone())
            .text_size(letters.size)
            .text_color(rgb(faint))
            .child(language)
            .children(words(&format!(
                "{keys}to get started. Start typing to dismiss or"
            )))
            .child(stop)
            .children(words("this again."));
        let state = state.clone();
        Some(
            canvas(
                move |_, w, cx| {
                    let editor = state.read(cx);
                    let left = editor.text_origin_offset()?;
                    let origin = point(
                        editor.input_bounds().left() + left,
                        editor.row_bounds(0)?.top(),
                    );
                    let width = editor.input_bounds().size.width - left;
                    let mut hint = hint.into_any_element();
                    let space = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
                    hint.layout_as_root(space, w, cx);
                    hint.prepaint_at(origin, w, cx);
                    Some(hint)
                },
                |_, hint, w, cx| {
                    if let Some(mut hint) = hint {
                        hint.paint(w, cx);
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }
}
