//! The parts that only the simple file dialog has.
use super::*;
use crate::workbench::file_dialogs::simple::Dialog;

const FOLDER: char = '\u{ea83}';

impl Workbench {
    pub(super) fn path_header(&self, dialog: &Dialog, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let (name, code, tip) = match dialog.dots {
            true => ("eye", '\u{ea70}', "Hide dot files"),
            false => ("eye-closed", '\u{eae7}', "Show dot files"),
        };
        let glyph = icons::codicon(code);
        let glyph = (self.product_icons).get(name, glyph.as_deref().unwrap_or(icons::ELLIPSIS));
        let title = dialog.ask.title.clone().unwrap_or_default();
        row()
            .pb(px(6.))
            .gap(px(4.))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .child(
                tool_button("path-dots", tip, cx)
                    .child(icon(glyph, 15., colors.text))
                    .on_click(cx.listener(|app, _, w, cx| app.toggle_dot_files(w, cx))),
            )
    }

    pub(super) fn path_accept(&self, dialog: &Dialog, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let label = dialog.ask.label.clone().unwrap_or_else(|| "OK".into());
        row()
            .id("path-accept")
            .named(Role::Button, label.clone())
            .h(px(22.))
            .px(px(10.))
            .flex_shrink_0()
            .text_size(px(12.))
            .filled(colors)
            .rounded(px(2.))
            .hover(|s| s.bg(rgb(colors.button_hover)))
            .cursor_pointer()
            .child(label)
            .on_click(cx.listener(|app, _, w, cx| {
                app.path_chosen(app.selected, w, cx);
            }))
    }

    /// The way from the files of another computer to those of this one.
    pub(super) fn path_local(
        &self,
        dialog: &Dialog,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        (dialog.on.authority.as_ref())?;
        let button = button_base("path-local", "Show Local", cx);
        Some(button.on_click(cx.listener(|app, _, w, cx| app.show_local(w, cx))))
    }

    /// What is wrong with the path, or what has to be confirmed first.
    pub(super) fn path_note(&self, dialog: &Dialog, cx: &mut Context<Self>) -> Option<Div> {
        let (level, text) = match (&dialog.question, &dialog.error) {
            (Some((_, text)), _) => ("warn", text),
            (None, Some(text)) => ("error", text),
            _ => return None,
        };
        let text = div()
            .flex_1()
            .min_w_0()
            .text_size(px(12.))
            .child(text.clone());
        let mut note = row()
            .gap(px(6.))
            .pt(px(5.))
            .child(severity(level, cx))
            .child(text);
        if dialog.question.is_some() {
            note = note
                .child(
                    button_base("path-yes", "OK", cx).on_click(cx.listener(|app, _, w, cx| {
                        app.path_chosen(app.selected, w, cx);
                    })),
                )
                .child(button_base("path-no", "Cancel", cx).on_click(cx.listener(
                    |app, _, w, cx| {
                        app.path_back(cx);
                        w.focus(&app.query.focus_handle(cx), cx);
                    },
                )));
        }
        Some(note)
    }

    pub(super) fn path_icon(
        &self,
        dialog: &Dialog,
        index: usize,
        cx: &gpui::App,
    ) -> Option<gpui::AnyElement> {
        let row = dialog.rows.get(index)?;
        if !row.folder {
            let language = document::language(&row.path);
            return Some(self.file_icons.file(&row.path, language, cx));
        }
        Some(
            self.file_icons
                .folder(&row.path, false, false, cx)
                .map_or_else(
                    || {
                        let color = theme::palette(cx).link;
                        let glyph = icons::codicon(FOLDER);
                        let glyph = glyph.as_deref().unwrap_or(icons::FOLDER_OPENED);
                        icon(self.product_icons.get("folder", glyph), 16., color).into_any_element()
                    },
                    gpui::IntoElement::into_any_element,
                ),
        )
    }
}
