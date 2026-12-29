//! The form for a report, with the whole text below it.
use super::*;
use crate::{
    window_picture,
    workbench::{
        developer::report::{self, Class, Form, Picture},
        locale::Textarea,
    },
};
use gpui::{ObjectFit, StatefulInteractiveElement as _, StyledImage as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use running::{error, link};

const LABEL: f32 = 90.;
/// The size of a small screenshot.
const SMALL: [f32; 2] = [190., 124.];
const FACTS: &str = "Include facts about this computer and Code GPUI";

/// A line of the form with its name on the left.
fn field(name: &'static str, content: impl IntoElement) -> Div {
    row()
        .w_full()
        .items_start()
        .gap(px(10.))
        .child(
            div()
                .w(px(LABEL))
                .flex_shrink_0()
                .pt(px(5.))
                .child(say(name)),
        )
        .child(div().flex_1().min_w_0().child(content))
}

/// A box to tick with its text.
pub(super) fn choice(text: &'static str, on: bool, colors: theme::Palette) -> Stateful<Div> {
    row()
        .id(text)
        .named(Role::CheckBox, text)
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
                .when(on, |s| {
                    s.child(icon(&icons::CHECK, 12., colors.editor_text))
                }),
        )
        .child(say(text))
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
        let parts: Vec<_> = match form.simple {
            true => (form.facts().into_iter())
                .map(|on| {
                    choice(FACTS, on, colors)
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_report_facts(cx)))
                })
                .collect(),
            false => (form.parts().into_iter())
                .map(|(part, on)| {
                    choice(part.title(), on, colors).on_click(
                        cx.listener(move |app, _, _, cx| app.toggle_report_part(part, cx)),
                    )
                })
                .collect(),
        };
        let place = div()
            .text_size(px(12.))
            .text_color(rgb(colors.dim))
            .child(place);
        // What the title will be, if nobody writes one.
        let heading = form.title.read(cx).value().trim().is_empty();
        let heading = heading.then(|| form.heading(cx));
        let heading = heading.filter(|text| !text.is_empty()).map(|text| {
            div()
                .pt(px(3.))
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
                .child(format!("The title will be: {text}"))
        });
        let kind = field("This is a", row().gap(px(4.)).flex_wrap().children(classes));
        let target = field(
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
                        .when(!form.simple, |s| s.child(subject)),
                )
                .child(place),
        );
        let title = field(
            "Title",
            col()
                .child(Input::new(&form.title).field(colors))
                .children(heading)
                .children(error(title)),
        );
        let words = field(
            "Description",
            col()
                .child(Textarea::new(&form.words).field(colors).h(px(130.)))
                .children(error(words)),
        );
        let pictures =
            window_picture::HERE.then(|| field("Screenshots", self.report_pictures(form, cx)));
        let parts = (!parts.is_empty()).then(|| field("", col().children(parts)));
        if form.simple {
            let fields = pictures.into_iter().chain([words, title, target]);
            return fields.chain(parts).collect();
        }
        let fields = [kind, target, title, words].into_iter();
        fields.chain(pictures).chain(parts).collect()
    }

    /// The pictures of the report, and the ways to more of them.
    fn report_pictures(&self, form: &Form, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let pictures = &form.pictures;
        let small = |text: String| {
            div()
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
                .child(text)
        };
        let more = if pictures.full() {
            row().child(small("The report has no room for more screenshots.".into()))
        } else if pictures.busy() {
            row().child(small("The screenshot comes in a moment.".into()))
        } else {
            let now = button_base("take-picture", "Take Screenshot", cx).on_click(
                cx.listener(|app, _, w, cx| app.take_report_picture(Duration::ZERO, w, cx)),
            );
            let later = link("take-picture-later", "In 5 Seconds", cx).on_click(
                cx.listener(|app, _, w, cx| app.take_report_picture(report::LATER, w, cx)),
            );
            row().gap(px(4.)).child(now).child(later)
        };
        let keys = self.command_keys(report::TAKE, cx);
        let how = match keys.is_empty() {
            true => String::new(),
            false => format!("Or go to what you want to show and press {keys}. "),
        };
        let cards = pictures
            .list
            .iter()
            .map(|picture| self.report_picture(picture, cx));
        let cards: Vec<_> = cards.collect();
        let paste = !cards.is_empty() && form.address().is_some();
        col()
            .gap(px(6.))
            .child(more.h(px(26.)))
            .child(small(format!(
                "{how}Look at each screenshot before you share it."
            )))
            .when(!cards.is_empty(), |s| {
                s.child(row().items_start().flex_wrap().gap(px(12.)).children(cards))
            })
            .when(paste, |s| {
                s.child(small("The page can't take screenshots from here. Copy one and paste it there, or save it and drag it there.".into()))
            })
    }

    fn report_picture(&self, picture: &Picture, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let id = picture.id;
        let shown = gpui::img(picture.image.clone())
            .w(px(SMALL[0] - 2.))
            .h(px(SMALL[1] - 2.))
            .object_fit(ObjectFit::Contain);
        let copy = link("copy-picture", "Copy", cx)
            .on_click(cx.listener(move |app, _, _, cx| app.copy_report_picture(id, cx)));
        let save = link("save-picture", "Save…", cx)
            .on_click(cx.listener(move |app, _, w, cx| app.save_report_picture(id, w, cx)));
        let remove = link("remove-picture", "Remove", cx)
            .on_click(cx.listener(move |app, _, _, cx| app.remove_report_picture(id, cx)));
        col()
            .id(("report-picture", id))
            .named(Role::Group, picture.name())
            .w(px(SMALL[0]))
            .gap(px(2.))
            .child(
                div()
                    .w_full()
                    .h(px(SMALL[1]))
                    .border_1()
                    .border_color(rgb(colors.input_border))
                    .rounded(px(3.))
                    .overflow_hidden()
                    .child(shown),
            )
            .child(row().child(copy).child(save).child(remove))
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
