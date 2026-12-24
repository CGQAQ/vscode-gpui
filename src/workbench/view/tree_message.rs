//! The message above the rows of an extension's tree: a text, or lines of
//! Markdown with buttons between them.
use super::{empty_view::Press, hover_card::Look, *};
use crate::workbench::empty_view::Line;
use gpui_kit::component::text::TextViewState;
use host::{HoverText, TreeSay};

/// What is drawn for a part.
enum Part {
    Plain(String),
    Button(Line, BTreeMap<char, Vec<u8>>),
    Text(Entity<TextViewState>, HoverText),
}

pub(in crate::workbench) struct Message {
    says: Vec<TreeSay>,
    parts: Vec<Part>,
}

impl Workbench {
    /// Keeps what is shown, unless the text is another one.
    pub(in crate::workbench) fn take_tree_message(
        &mut self,
        id: &str,
        says: Vec<TreeSay>,
        cx: &mut Context<Self>,
    ) {
        if says.is_empty() {
            self.tree_messages.remove(id);
            return;
        }
        if (self.tree_messages.get(id)).is_some_and(|old| old.says == says) {
            return;
        }
        let mut parts = vec![];
        for say in &says {
            parts.push(match say {
                TreeSay::Plain(text) => Part::Plain(text.clone()),
                TreeSay::Button(line) => {
                    let glyphs = status::glyphs(line.nodes.iter().flat_map(|node| &node.parts));
                    Part::Button(line.clone(), glyphs)
                }
                TreeSay::Text(text) => {
                    let state = cx.new(|cx| TextViewState::markdown(&text.value, cx));
                    Part::Text(state, text.clone())
                }
            });
        }
        let message = Message { says, parts };
        self.tree_messages.insert(id.to_owned(), message);
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn tree_message_text(&self, id: &str) -> String {
        let says = self.tree_messages.get(id).map(|message| &message.says);
        let texts = says.into_iter().flatten().map(|say| match say {
            TreeSay::Plain(text) => text.clone(),
            TreeSay::Button(line) => empty_view::node_text(&line.nodes[0]),
            TreeSay::Text(text) => text.value.clone(),
        });
        texts.collect::<Vec<_>>().join("\n")
    }

    pub(super) fn tree_message(&self, id: &str, cx: &mut Context<Self>) -> Option<Div> {
        let message = self.tree_messages.get(id)?;
        let colors = theme::palette(cx);
        let mut look = Look::new(cx);
        (look.text, look.back) = (colors.sidebar_text, colors.sidebar);
        let mut body = col()
            .flex_shrink_0()
            .px(px(16.))
            .py(px(6.))
            .gap(px(6.))
            .text_size(px(12.));
        let mut press = Press::Main;
        for (index, part) in message.parts.iter().enumerate() {
            let next = match part {
                Part::Button(..) => Press::Second,
                _ => Press::Main,
            };
            let press = std::mem::replace(&mut press, next);
            body = body.child(match part {
                Part::Plain(text) => div().child(text.clone()).into_any_element(),
                Part::Button(line, glyphs) => {
                    let view = format!("message-{id}");
                    self.empty_view_button(&view, index, &line.nodes[0], glyphs, press, cx)
                        .into_any_element()
                }
                Part::Text(state, said) => {
                    let icons = hover_card::icons_in(said, &self.product_icons, look, 12.);
                    let owner = cx.weak_entity();
                    hover_card::rich_text(state, said, icons, look, 12., owner).into_any_element()
                }
            });
        }
        Some(body)
    }
}
