//! The form for a report, with the whole text below it.
use super::*;
use crate::workbench::developer::report::{Class, Form};
use gpui::StatefulInteractiveElement as _;
use gpui_kit::component::{input::Textarea, scroll::ScrollableElement as _};
use running::{error, link};

const LABEL: f32 = 90.;

/// A line of the form with its name on the left.
fn field(name: &'static str, content: impl IntoElement) -> Div {
    row()
        .w_full()
        .items_start()
        .gap(px(10.))
        .child(div().w(px(LABEL)).flex_shrink_0().pt(px(5.)).child(name))
        .child(div().flex_1().min_w_0().child(content))
}

impl Workbench {
    pub(super) fn report_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let view = col()
            .flex_1()
            .min_h_0()
            .text_color(rgb(colors.editor_text))
            .text_size(px(13.));
        let Some(form) = &self.developer.report else {
            return view;
        };
        let text = form.text(cx);
        let preview = div()
            .p(px(10.))
            .border_1()
            .border_color(rgb(colors.input_border))
            .rounded(px(3.))
            .font_family(fonts::mono(cx))
            .text_size(px(12.))
            .child(text.trim().to_owned());
        let body = col()
            .w_full()
            .max_w(px(860.))
            .gap(px(12.))
            .children(self.report_fields(form, cx))
            .child(
                div()
                    .text_color(rgb(colors.dim))
                    .child("Nothing leaves this computer until you click a button below. This is the whole text:"),
            )
            .child(preview);
        view.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id("report-form")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&form.scroll)
                        .px(px(22.))
                        .py(px(14.))
                        .child(body),
                )
                .vertical_scrollbar(&form.scroll),
        )
        .child(self.report_buttons(form, cx))
    }

    fn report_fields(&self, form: &Form, cx: &mut Context<Self>) -> Vec<Div> {
        let colors = theme::palette(cx);
        let red = error(cx);
        let error = |text: Option<&'static str>| {
            let text = text.filter(|_| form.tried)?;
            Some(div().pt(px(3.)).text_color(rgb(red)).child(text))
        };
        let [title, words] = form.missing(cx);
        let classes = Class::ALL.map(|class| {
            let chosen = form.class == class;
            link(class.title(), class.title(), cx)
                .when(chosen, |s| s.chosen(colors))
                .on_click(cx.listener(move |app, _, w, cx| app.set_report_class(class, w, cx)))
        });
        let place = match form.address() {
            Some(address) => format!("The page is {address}"),
            None => {
                "This extension does not say where it takes reports. You can copy the text.".into()
            }
        };
        let subject = link("report-target", "Change…", cx)
            .on_click(cx.listener(|app, _, w, cx| app.pick_report_target(w, cx)));
        let parts = form.parts().into_iter().map(|(part, on)| {
            let check = &*icons::CHECK;
            row()
                .id(part.title())
                .named(Role::CheckBox, part.title())
                .aria_toggled(if on {
                    gpui::accesskit::Toggled::True
                } else {
                    gpui::accesskit::Toggled::False
                })
                .gap(px(8.))
                .py(px(2.))
                .cursor_pointer()
                .child(
                    row()
                        .size(px(16.))
                        .flex_shrink_0()
                        .justify_center()
                        .border_1()
                        .border_color(rgb(colors.input_border))
                        .rounded(px(3.))
                        .when(on, |s| s.child(icon(check, 12., colors.editor_text))),
                )
                .child(part.title())
                .on_click(cx.listener(move |app, _, _, cx| app.toggle_report_part(part, cx)))
        });
        let parts: Vec<_> = parts.collect();
        let mut fields = vec![
            field("This is a", row().gap(px(4.)).flex_wrap().children(classes)),
            field(
                "For",
                col()
                    .child(
                        row()
                            .gap(px(4.))
                            .child(
                                div()
                                    .py(px(4.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(form.subject().to_owned()),
                            )
                            .child(subject),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(colors.dim))
                            .child(place),
                    ),
            ),
            field(
                "Title",
                col()
                    .child(Input::new(&form.title).field(colors))
                    .children(error(title)),
            ),
            field(
                "Description",
                col()
                    .child(Textarea::new(&form.words).field(colors).h(px(130.)))
                    .children(error(words)),
            ),
        ];
        if !parts.is_empty() {
            fields.push(field("", col().children(parts)));
        }
        fields
    }

    fn report_buttons(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let copy = button_base("copy-report", "Copy Text", cx)
            .on_click(cx.listener(|app, _, _, cx| app.copy_report(cx)));
        let open = button_base("open-report", "Open Page in Browser", cx)
            .on_click(cx.listener(|app, _, w, cx| app.open_report_page(w, cx)));
        row()
            .flex_shrink_0()
            .gap(px(8.))
            .px(px(22.))
            .py(px(10.))
            .border_t_1()
            .border_color(rgb(colors.border))
            .child(copy)
            .when(form.address().is_some(), |s| s.child(open))
            .child(div().flex_1())
            .child(
                link("clear-report", "Start Over", cx)
                    .on_click(cx.listener(|app, _, w, cx| app.clear_report(w, cx))),
            )
    }
}
