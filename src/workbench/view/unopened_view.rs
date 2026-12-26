//! The page in place of a file that can't be shown as text.
use super::*;
use crate::workbench::unopened::{Page, Why};

impl Workbench {
    pub(in crate::workbench) fn unopened_view(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let (glyph, name, color) = match page.why {
            Why::Large { .. } => (icons::WARNING, "warning", 0xcca700),
            Why::Notebook(None) => (icons::drawn('\u{ebaf}'), "notebook", colors.dim),
            Why::Opening => (icons::drawn('\u{eb19}'), "loading", colors.dim),
            _ => (icons::ERROR, "error", 0xf14c4c),
        };
        let id = page.id;
        let buttons = page.buttons().into_iter().enumerate();
        let buttons = buttons.map(|(at, (text, step))| {
            let over = match at {
                0 => colors.button_hover,
                _ => colors.hover,
            };
            row()
                .id(text)
                .named(Role::Button, text)
                .h(px(26.))
                .px(px(12.))
                .text_size(px(12.))
                .rounded(px(2.))
                .map(|s| match at {
                    0 => s.filled(colors),
                    _ => {
                        let s = s.bg(rgb(colors.input)).text_color(rgb(colors.text));
                        s.lined(colors.edge)
                    }
                })
                .hover(move |s| s.bg(rgb(over)))
                .cursor_pointer()
                .child(text)
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.page_button(id, step, w, cx);
                }))
                .map(|s| {
                    #[cfg(feature = "smoke")]
                    let s = {
                        let places = self.unopened.buttons.clone();
                        let place = gpui::canvas(
                            move |at, _, _| {
                                places.borrow_mut().insert(text, at);
                            },
                            |_, _, _, _| {},
                        );
                        s.relative().child(place.absolute().inset_0())
                    };
                    s
                })
        });
        let buttons: Vec<_> = buttons.collect();
        let sign = icon(self.product_icons.get(name, glyph), 48., color);
        let sign = match page.why {
            Why::Opening => language_status::turning(sign),
            _ => sign,
        };
        col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .px(px(16.))
            .bg(rgb(colors.editor))
            .child(sign)
            .child(
                roles::said(page.why.text())
                    .max_w(px(450.))
                    .text_size(px(14.))
                    .text_center()
                    .text_color(rgb(colors.text)),
            )
            .when(page.waits_with_draft(), |s| {
                s.child(
                    roles::said("What you did not save is still kept.")
                        .text_size(px(12.))
                        .text_color(rgb(colors.dim)),
                )
            })
            .child(row().gap(px(10.)).mt(px(4.)).children(buttons))
    }
}
