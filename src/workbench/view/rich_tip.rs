//! Tooltips of extensions with links, commands and icons. They stay while the
//! mouse is on them. Their text comes from the extension when it is needed.
use super::{
    hover_card::{Icons, Look},
    *,
};
use crate::workbench::list_commands::List;
use gpui::{AnyView, App, WeakEntity};
use gpui_kit::component::{scroll::ScrollableElement, text::TextViewState};
use host::HoverText;

/// The tooltip that waits for its text, and the one that a key brought up.
#[derive(Default)]
pub(in crate::workbench) struct RichTips {
    last: u64,
    waiting: Option<(u64, WeakEntity<RichTip>)>,
    by_key: Option<((List, usize), Entity<RichTip>)>,
    /// The one in the card of a list, with its question.
    card: std::cell::RefCell<Option<(Value, Entity<RichTip>)>>,
    #[cfg(feature = "smoke")]
    shown: String,
}

enum Says {
    Nothing,
    Loading,
    Text(Entity<TextViewState>, HoverText, Icons),
}

pub(in crate::workbench) struct RichTip {
    owner: WeakEntity<Workbench>,
    says: Says,
}

impl RichTip {
    fn open(owner: WeakEntity<Workbench>, ask: Value, cx: &mut App) -> Entity<Self> {
        let tip = cx.new(|_| Self {
            owner: owner.clone(),
            says: Says::Loading,
        });
        let waiting = tip.downgrade();
        cx.defer(move |cx| {
            let _ = owner.update(cx, |app, _| app.ask_tip(waiting, ask));
        });
        tip
    }
}

impl Render for RichTip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::new(cx);
        let frame = div()
            .id("rich-tip")
            .occlude()
            .max_w(px(500.))
            .max_h(px(400.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(5.))
            .border_1()
            .border_color(rgb(look.border))
            .bg(rgb(look.back))
            .text_color(rgb(look.text))
            .text_size(px(13.))
            .shadow_md();
        match &self.says {
            Says::Nothing => gpui::Empty.into_any_element(),
            Says::Loading => frame.child(say("Loading...")).into_any_element(),
            Says::Text(state, said, icons) => {
                let (icons, owner) = (icons.clone(), self.owner.clone());
                frame
                    .overflow_y_scrollbar()
                    .child(hover_card::rich_text(state, said, icons, look, 13., owner))
                    .into_any_element()
            }
        }
    }
}

impl Workbench {
    fn ask_tip(&mut self, tip: WeakEntity<RichTip>, mut ask: Value) {
        self.tips.last += 1;
        let request = self.tips.last;
        self.tips.waiting = Some((request, tip));
        ask["type"] = json!("tip");
        ask["request"] = json!(request);
        self.send(ask);
    }

    /// The text has come, or there is none.
    pub(in crate::workbench) fn show_tip(
        &mut self,
        request: u64,
        text: Option<HoverText>,
        cx: &mut Context<Self>,
    ) {
        let Some((_, tip)) = self.tips.waiting.take_if(|(id, _)| *id == request) else {
            return;
        };
        #[cfg(feature = "smoke")]
        text.as_ref()
            .map_or("", |text| &text.value)
            .clone_into(&mut self.tips.shown);
        let look = Look::new(cx);
        let says = text.map_or(Says::Nothing, |text| {
            let icons = hover_card::icons_in(&text, &self.product_icons, look, 13.);
            let state = cx.new(|cx| TextViewState::markdown(&text.value, cx));
            Says::Text(state, text, icons)
        });
        let _ = tip.update(cx, |tip, cx| {
            tip.says = says;
            cx.notify();
        });
    }

    /// The row of a tree whose tooltip has to be asked for.
    fn tree_ask(&self, (list, row): (List, usize)) -> Option<Value> {
        let List::Tree(ix) = list else {
            return None;
        };
        let (tree, _) = self.trees.get(ix)?;
        let item = tree.rows.get(row).filter(|item| item.asks)?;
        Some(json!({"of":"tree","id":tree.id,"handle":item.handle}))
    }

    /// `list.showHover` on a row with such a tooltip.
    pub(in crate::workbench) fn open_key_tip(&mut self, at: (List, usize), cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let ask = self.tree_ask(at);
        self.tips.by_key = ask.map(|ask| (at, RichTip::open(owner, ask, cx)));
    }

    pub(in crate::workbench) fn key_tip(&self, at: (List, usize)) -> Option<Entity<RichTip>> {
        let (place, tip) = self.tips.by_key.as_ref()?;
        (*place == at).then(|| tip.clone())
    }

    /// The tooltip of a row of an extension, for the card beside it.
    pub(super) fn card_tip(
        &self,
        item: &host::PickItem,
        live: host::LiveInput,
        cx: &mut Context<Self>,
    ) -> Entity<RichTip> {
        let ask = choice_ask(item, live);
        let mut card = self.tips.card.borrow_mut();
        if let Some((old, tip)) = &*card
            && *old == ask
        {
            return tip.clone();
        }
        let tip = RichTip::open(cx.weak_entity(), ask.clone(), cx);
        *card = Some((ask, tip.clone()));
        tip
    }

    /// What the last tooltip said that has come.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn last_tip(&self) -> &str {
        &self.tips.shown
    }
}

/// `ask` tells the host which entry this is.
pub(in crate::workbench) fn rich_tip(
    s: Stateful<Div>,
    ask: Value,
    cx: &Context<Workbench>,
) -> Stateful<Div> {
    let owner = cx.weak_entity();
    s.hoverable_tooltip(move |_, cx| -> AnyView {
        RichTip::open(owner.clone(), ask.clone(), cx).into()
    })
    .tooltip_show_delay(tip_delay::delay())
}

/// Tells the host which row of a list this is.
fn choice_ask(item: &host::PickItem, live: host::LiveInput) -> Value {
    json!({
        "of":"pick","session":live.session,"revision":live.revision,"handle":item.handle,
    })
}

/// The tooltip of a row in the list of an extension.
pub(super) fn choice_tip(
    s: Stateful<Div>,
    item: &host::PickItem,
    live: Option<host::LiveInput>,
    cx: &Context<Workbench>,
) -> Stateful<Div> {
    if item.asks
        && let Some(live) = live
    {
        return rich_tip(s, choice_ask(item, live), cx);
    }
    match item.tooltip.clone().filter(|text| !text.is_empty()) {
        Some(text) => s
            .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay()),
        None => s,
    }
}
