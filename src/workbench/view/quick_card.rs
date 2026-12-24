//! What a row of a list means or cuts off, in a card next to it. A key shows
//! it, and then it follows the selection.
use super::*;
use gpui::{AnyElement, anchored, deferred};
use host::PickItem;

const WIDTH: f32 = 480.;
const HEIGHT: f32 = 300.;

/// The paragraphs of the card. What an extension explains comes alone, since
/// the row already has the name.
fn lines(choice: &Choice, item: Option<&PickItem>) -> Vec<String> {
    if let Some(text) = item.and_then(|item| item.tooltip.as_deref()) {
        return vec![text.to_owned()];
    }
    let detail = item.and_then(|item| item.detail.as_deref());
    [&choice.title, &choice.detail, detail.unwrap_or_default()]
        .into_iter()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

impl Workbench {
    pub(super) fn quick_card(
        &self,
        choice: &Choice,
        item: Option<&PickItem>,
        live: Option<host::LiveInput>,
        below: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.quick.card {
            return None;
        }
        if let Some((item, live)) = item.filter(|item| item.asks).zip(live) {
            return Some(beside(self.card_tip(item, live, cx), below));
        }
        let lines = lines(choice, item);
        if lines.is_empty() {
            return None;
        }
        let look = hover_card::Look::new(cx);
        let card = col()
            .id("quick-card")
            .named(Role::Tooltip, lines.join(", "))
            .occlude()
            .max_w(px(WIDTH))
            .max_h(px(HEIGHT))
            .overflow_hidden()
            .gap(px(4.))
            .px(px(9.))
            .py(px(6.))
            .rounded(px(3.))
            .bg(rgb(look.back))
            .border_1()
            .border_color(rgb(look.border))
            .shadow_md()
            .text_size(px(12.))
            .text_color(rgb(look.text))
            .children(lines.into_iter().map(|line| div().child(line)));
        Some(beside(card, below))
    }
}

fn beside(card: impl IntoElement, below: f32) -> AnyElement {
    let place = anchored().snap_to_window_with_margin(px(4.)).child(card);
    div()
        .absolute()
        .left(px(24.))
        .top(px(below))
        .child(deferred(place).with_priority(2))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_has_the_explanation_or_the_whole_texts() {
        let choice = Choice {
            title: "main.rs".into(),
            detail: "src".into(),
            ..Default::default()
        };
        assert_eq!(lines(&choice, None), ["main.rs", "src"]);
        let mut item = PickItem {
            detail: Some("Last changed today".into()),
            ..Default::default()
        };
        assert_eq!(
            lines(&choice, Some(&item)),
            ["main.rs", "src", "Last changed today"]
        );
        item.tooltip = Some("Starts the program".into());
        assert_eq!(lines(&choice, Some(&item)), ["Starts the program"]);
        assert!(lines(&Choice::default(), None).is_empty());
    }
}
