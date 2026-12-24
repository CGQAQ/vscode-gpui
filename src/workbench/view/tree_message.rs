//! The message above the rows of an extension's tree: a text, or lines of
//! Markdown with buttons between them.
use super::{empty_view::Press, hover_card::Look, *};
use crate::workbench::{empty_view::Line, markdown_icons::with_icons};
use gpui_kit::component::text::TextViewState;
use host::{Commands, TreeSay};

/// What is drawn for a part.
enum Part {
    Plain(String),
    Button(Line, BTreeMap<char, Vec<u8>>),
    Text(Entity<TextViewState>, Commands),
}

pub(in crate::workbench) struct Message {
    says: Vec<TreeSay>,
    /// The icons have this color.
    color: u32,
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
        let color = theme::palette(cx).sidebar_text;
        let same = |old: &Message| old.says == says && old.color == color;
        if self.tree_messages.get(id).is_some_and(same) {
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
                    let value = with_icons(text, &self.product_icons, color);
                    let state = cx.new(|cx| TextViewState::markdown(&value, cx));
                    Part::Text(state, text.commands.clone())
                }
            });
        }
        let message = Message { says, color, parts };
        self.tree_messages.insert(id.to_owned(), message);
    }

    pub(in crate::workbench) fn redraw_tree_messages(&mut self, cx: &mut Context<Self>) {
        let all = self.tree_messages.iter();
        let all: Vec<_> = all
            .map(|(id, old)| (id.clone(), old.says.clone()))
            .collect();
        for (id, says) in all {
            self.take_tree_message(&id, says, cx);
        }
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
                Part::Text(state, commands) => {
                    let owner = cx.weak_entity();
                    hover_card::rich_text(state, commands, look, 12., owner).into_any_element()
                }
            });
        }
        Some(body)
    }
}
