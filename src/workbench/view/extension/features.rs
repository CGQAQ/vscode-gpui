//! The features of an extension: a list of their kinds, and a table with
//! one of them.
use super::*;
use crate::workbench::details::features::{Features, RUNTIME};
use gpui::relative;
use std::borrow::Cow;

type Rows<'a> = (&'static [&'static str], Cow<'a, [Vec<String>]>);

/// How much of the width a column wants.
fn weight(head: &str) -> f32 {
    match head {
        "Description" | "File Extensions" | "Override Value" => 2.,
        "Grammar" | "Snippets" => 0.6,
        "ID" | "Menu Contexts" | "Filename Pattern" => 1.4,
        _ => 1.,
    }
}

/// The color of a value such as `#fff` or `#11223344`, without its opacity.
fn color(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#')?;
    let digits = Some(digits).filter(|all| all.bytes().all(|c| c.is_ascii_hexdigit()))?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let double = |value: u32| {
        let part = |shift: u32| ((value >> shift) & 15) * 17;
        (part(8) << 16) | (part(4) << 8) | part(0)
    };
    match digits.len() {
        3 => Some(double(value)),
        4 => Some(double(value >> 4)),
        6 => Some(value),
        8 => Some(value >> 8),
        _ => None,
    }
}

impl Workbench {
    /// What the window knows about a running extension.
    fn runtime_rows(&self, id: &str) -> Vec<Vec<String>> {
        let runtime = self.extension_runtime.get(&id.to_ascii_lowercase());
        let state = runtime.map(|own| own.status.clone());
        let state = state.or_else(|| self.disabled_reason(id));
        let mut rows = vec![(
            say("Status"),
            state.unwrap_or_else(|| "Not yet activated".to_owned()),
        )];
        if let Some(own) = runtime {
            let event = own.event.clone().filter(|event| !event.is_empty());
            rows.extend(event.map(|event| ("Activated by", event)));
            rows.extend(
                own.total
                    .map(|ms| (say("Activation time"), format!("{ms} ms"))),
            );
            rows.push(("Uncaught errors", own.errors.to_string()));
        }
        let row = |(name, value): (&str, String)| vec![name.to_owned(), value];
        rows.into_iter().map(row).collect()
    }

    pub(in crate::workbench) fn feature_labels(&self, page: &ExtensionPage) -> Vec<&'static str> {
        let Features::Ready { list, .. } = &page.features else {
            return vec![];
        };
        let runs = page.local && self.local_info(&page.listing.id).is_some();
        let runtime = runs.then_some(RUNTIME).into_iter();
        runtime.chain(list.iter().map(|own| own.label)).collect()
    }

    pub(in crate::workbench) fn shown_feature(&self, page: &ExtensionPage) -> Option<&'static str> {
        let Features::Ready { chosen, .. } = &page.features else {
            return None;
        };
        let labels = self.feature_labels(page);
        chosen
            .filter(|own| labels.contains(own))
            .or(labels.first().copied())
    }

    fn feature_rows<'a>(&self, page: &'a ExtensionPage) -> Option<Rows<'a>> {
        let Features::Ready { list, .. } = &page.features else {
            return None;
        };
        match self.shown_feature(page)? {
            RUNTIME => Some((
                &["Name", "Value"],
                self.runtime_rows(&page.listing.id).into(),
            )),
            label => {
                let own = list.iter().find(|own| own.label == label)?;
                Some((own.heads, own.rows.as_slice().into()))
            }
        }
    }

    fn feature_row(&self, index: usize, colors: theme::Palette) -> gpui::AnyElement {
        let Some(Tab::Extension(page)) = self.tabs.get(self.active) else {
            return div().into_any_element();
        };
        let Some((heads, rows)) = self.feature_rows(page) else {
            return div().into_any_element();
        };
        let Some(cells) = rows.get(index) else {
            return div().into_any_element();
        };
        table_row(colors)
            .items_start()
            .children(heads.iter().zip(cells).map(|(head, text)| {
                let swatch = color(text).filter(|_| head.ends_with("Default"));
                let cell = div().flex_1().min_w_0().child(text.clone());
                column(heads, head)
                    .children(swatch.map(|color| {
                        div()
                            .flex_shrink_0()
                            .mt(px(5.))
                            .mr(px(6.))
                            .size(px(11.))
                            .border_1()
                            .border_color(rgb(colors.dim))
                            .bg(rgb(color))
                    }))
                    .child(cell)
            }))
            .into_any_element()
    }

    pub(super) fn extension_features(
        &self,
        page: &ExtensionPage,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let colors = theme::palette(cx);
        let note = |text: &str| {
            div()
                .text_color(rgb(colors.dim))
                .child(text.to_owned())
                .into_any_element()
        };
        let state = match &page.features {
            Features::Ready { rows, .. } => rows.clone(),
            Features::Unloaded | Features::Loading { .. } => return note("Loading features…"),
            Features::Failed(error) => {
                return col()
                    .items_start()
                    .gap(px(12.))
                    .child(format!("Features unavailable. {error}"))
                    .child(action("Retry", cx).on_click(cx.listener(|app, _, w, cx| {
                        app.extension_section(Section::Features, w, cx);
                    })))
                    .into_any_element();
            }
        };
        let (Some(shown), Some((heads, rows))) =
            (self.shown_feature(page), self.feature_rows(page))
        else {
            return note("This extension adds no features.");
        };
        if state.item_count() != rows.len() {
            state.reset(rows.len());
        }
        let labels = self.feature_labels(page).into_iter().map(|label| {
            let button = row();
            #[cfg(feature = "smoke")]
            let button = measure_button(button, label.into(), cx);
            button
                .id(label)
                .tab(label, label == shown)
                .flex_shrink_0()
                .h(px(26.))
                .px(px(9.))
                .cursor_pointer()
                .text_size(px(13.))
                .child(label)
                .hover(|s| s.hovered(colors))
                .when(label == shown, |s| s.chosen(colors))
                .on_click(cx.listener(move |app, _, _, cx| app.choose_feature(label, cx)))
        });
        let labels = col()
            .id("extension-feature-list")
            .flex_shrink_0()
            .w(px(200.))
            .h_full()
            .overflow_y_scroll()
            .children(labels.collect::<Vec<_>>());
        let titles = heads.iter().map(|head| {
            let title = div().flex_1().min_w_0().child(say(head));
            column(heads, head).child(title)
        });
        let table = gpui::list(
            state,
            cx.processor(move |app, index, _, _| app.feature_row(index, colors)),
        );
        row()
            .size_full()
            .items_start()
            .gap(px(20.))
            .child(labels)
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .text_size(px(13.))
                    .line_height(px(21.))
                    .child(
                        table_row(colors)
                            .flex_shrink_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .children(titles),
                    )
                    .child(table.flex_1().min_h_0()),
            )
            .into_any_element()
    }
}

fn column(heads: &[&str], head: &str) -> Div {
    let all: f32 = heads.iter().map(|head| weight(head)).sum();
    row()
        .items_start()
        .flex_basis(relative(weight(head) / all))
        .flex_shrink(1.)
        .min_w_0()
        .pr(px(12.))
}

fn table_row(colors: theme::Palette) -> Div {
    row()
        .w_full()
        .py(px(5.))
        .border_b_1()
        .border_color(rgb(colors.border))
}

#[cfg(test)]
mod tests {
    use super::color;

    #[test]
    fn values_of_colors_have_three_to_eight_digits() {
        assert_eq!(color("#fa0"), Some(0xffaa00));
        assert_eq!(color("#fa08"), Some(0xffaa00));
        assert_eq!(color("#102030"), Some(0x102030));
        assert_eq!(color("#10203040"), Some(0x102030));
        for other in ["", "#", "#12", "#12345", "#gggggg", "focusBorder", "#+12"] {
            assert_eq!(color(other), None, "{other}");
        }
    }
}
