//! Native chat lives beside contributed webviews. Replies are selectable
//! Markdown, with no automatic loads or extension-supplied command links.
use super::*;
use crate::{
    registry::details::https_link,
    workbench::chat::{Menu, Turn},
};
use gpui_kit::component::{input::Textarea, text::TextView};
use std::sync::LazyLock;

pub(super) fn glyph(code: char) -> &'static [u8] {
    static GLYPHS: LazyLock<BTreeMap<char, Vec<u8>>> = LazyLock::new(|| {
        [
            '\u{eac7}', '\u{ea82}', '\u{ea81}', '\u{ebcc}', '\u{eaa1}', '\u{ead7}', '\u{eb6b}',
            '\u{eb6c}', '\u{ec13}', '\u{ec14}', '\u{ec34}', '\u{eb6d}',
        ]
        .into_iter()
        .filter_map(|c| icons::codicon(c).map(|svg| (c, svg)))
        .collect()
    });
    GLYPHS
        .get(&code)
        .map(Vec::as_slice)
        .unwrap_or(icons::ELLIPSIS)
}

impl Workbench {
    pub(super) fn chat_header(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        row()
            .gap(px(2.))
            .flex_shrink_0()
            .child(tool(
                "workbench.action.chat.newChat",
                self.product_icons.get("add", icons::ADD),
                "New Chat",
                cx,
            ))
            .when(!self.chat.history.is_empty(), |s| {
                s.child(
                    tool_button("chat-history", "Show Chats", cx)
                        .child(icon(
                            self.product_icons.get("history", glyph('\u{ea82}')),
                            16.,
                            colors.text,
                        ))
                        .on_click(cx.listener(|app, _, w, cx| app.chat_menu(Menu::History, w, cx))),
                )
            })
            .child(
                tool_button("chat-refresh", "Refresh Language Models", cx)
                    .child(icon(
                        self.product_icons.get("refresh", icons::REFRESH),
                        15.,
                        colors.text,
                    ))
                    .on_click(cx.listener(|app, _, w, cx| app.open_chat(w, cx))),
            )
    }

    fn chat_choices(&self, menu: Menu, cx: &mut Context<Self>) -> Div {
        let c = theme::palette(cx);
        let items: Vec<_> = match menu {
            Menu::Tools => self
                .chat
                .tools
                .iter()
                .map(|tool| {
                    (
                        tool.display_name.clone(),
                        format!("#{} · {} · {}", tool.name, tool.extension_id, tool.id),
                    )
                })
                .collect(),
            Menu::Context => self
                .chat
                .context_choices
                .iter()
                .map(|s| s.labels())
                .collect(),
            Menu::Suggestions => self
                .chat
                .suggestions
                .iter()
                .map(|s| (s.label.clone(), s.detail.clone()))
                .collect(),
            Menu::Models => self
                .chat
                .models
                .iter()
                .map(|model| {
                    let version = model
                        .version
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .map(|s| format!(" · {s}"))
                        .unwrap_or_default();
                    (
                        model.name.clone(),
                        format!("{} · {}{version}", model.extension_id, model.id),
                    )
                })
                .collect(),
            Menu::History => self
                .chat
                .history
                .iter()
                .map(|chat| {
                    let first = chat
                        .turns
                        .front()
                        .map(|t| t.prompt.as_str())
                        .unwrap_or(&chat.draft);
                    let title = first
                        .trim()
                        .lines()
                        .next()
                        .map(str::to_owned)
                        .or_else(|| chat.attachments.first().map(|item| item.label()))
                        .or_else(|| chat.tools.first().map(|item| item.display_name.clone()))
                        .unwrap_or_else(|| "Draft".into())
                        .chars()
                        .take(120)
                        .collect();
                    let label = chat
                        .running()
                        .map(|_| "Responding…")
                        .or(chat.model.as_deref())
                        .unwrap_or("Draft");
                    (title, label.to_owned())
                })
                .collect(),
        };
        let list =
            col()
                .id("chat-choices")
                .min_h_0()
                .max_h(px(208.))
                .overflow_y_scroll()
                .track_scroll(&self.chat.menu_scroll)
                .children(
                    items
                        .into_iter()
                        .enumerate()
                        .map(|(index, (title, detail))| {
                            let selected = self.chat.cursor == index;
                            row()
                                .id(("chat-choice", index))
                                .flex_shrink_0()
                                .h(px(43.))
                                .px(px(7.))
                                .rounded(px(3.))
                                .cursor_pointer()
                                .when(selected, |s| {
                                    s.bg(rgb(c.active)).text_color(rgb(c.active_text))
                                })
                                .when(!selected, |s| s.hover(|s| s.bg(rgb(c.hover))))
                                .child(
                                    col()
                                        .flex_1()
                                        .min_w_0()
                                        .child(div().text_size(px(13.)).truncate().child(title))
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .when(!selected, |s| s.text_color(rgb(c.dim)))
                                                .truncate()
                                                .child(detail),
                                        ),
                                )
                                .when(menu == Menu::History, |s| {
                                    s.child(
                                        tool_button(("remove-chat", index), "Delete Chat", cx)
                                            .child(icon(
                                                glyph('\u{ea81}'),
                                                14.,
                                                if selected { c.active_text } else { c.text },
                                            ))
                                            .on_click(cx.listener(move |app, _, _, cx| {
                                                cx.stop_propagation();
                                                app.remove_chat(index, cx)
                                            })),
                                    )
                                })
                                .on_click(cx.listener(move |app, _, w, cx| {
                                    app.choose_chat(menu, index, w, cx)
                                }))
                        }),
                );
        col()
            .mx(px(10.))
            .mb(px(6.))
            .p(px(4.))
            .rounded(px(6.))
            .bg(rgb(c.picker))
            .border_1()
            .border_color(rgb(c.input_border))
            .shadow_md()
            .min_h_0()
            .child(
                label(match menu {
                    Menu::Context => "Add Context",
                    Menu::Tools => "Add a Tool",
                    Menu::Models => "Select Language Model",
                    Menu::History => "Recent Chats",
                    Menu::Suggestions => "Chat Completions",
                })
                .mx(px(7.))
                .my(px(4.)),
            )
            .child(list)
    }

    fn chat_context(&self, turn: Option<&Turn>, cx: &mut Context<Self>) -> Div {
        let c = theme::palette(cx);
        let draft = &self.chat.current;
        let (files, tools) = turn
            .map(|t| (&t.attachments, &t.tools))
            .unwrap_or((&draft.attachments, &draft.tools));
        let items = files
            .iter()
            .map(|item| (icons::FILE, item.label(), item.detail()))
            .chain(tools.iter().map(|tool| {
                (
                    glyph('\u{eb6d}'),
                    format!("#{}", tool.name),
                    format!(
                        "{} · {} · {}",
                        tool.display_name, tool.extension_id, tool.id
                    ),
                )
            }));
        let id = turn.map(|t| t.id).unwrap_or(0);
        let chips = row()
            .id(("chat-context", id as usize))
            .w_full()
            .gap(px(4.))
            .flex_wrap()
            .when(turn.is_none(), |r| r.max_h(px(80.)).overflow_y_scroll())
            .children(items.enumerate().map(|(ix, (glyph, label, detail))| {
                row()
                    .id(SharedString::from(format!("chat-context-{id}-{ix}")))
                    .max_w(relative(1.))
                    .h(px(23.))
                    .gap(px(4.))
                    .px(px(6.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(rgb(c.input_border))
                    .text_size(px(12.))
                    .text_color(rgb(c.text))
                    .child(icon(glyph, 13., c.dim))
                    .child(div().min_w_0().truncate().child(label))
                    .tooltip(move |w, cx| Tooltip::new(detail.clone()).build(w, cx))
                    .when(turn.is_none(), |r| {
                        r.child(
                            tool_button(("chat-remove", ix), "Remove Attachment", cx)
                                .size(px(17.))
                                .child(icon(icons::CLOSE, 12., c.dim))
                                .on_click(
                                    cx.listener(move |app, _, w, cx| app.remove_context(ix, w, cx)),
                                ),
                        )
                    })
            }));
        col().gap(px(4.)).child(chips).when(turn.is_none(), |s| {
            let info = if let Some(target) = self.chat.recipient(cx) {
                format!("Share with {}", target.extension_id)
            } else if self.chat.participants.is_empty() {
                "Attachments require a chat participant extension.".into()
            } else {
                "Choose a participant with @ to share attachments.".into()
            };
            s.child(div().text_size(px(11.)).text_color(rgb(c.dim)).child(info))
        })
    }

    fn chat_turn(&self, turn: &Turn, cx: &mut Context<Self>) -> Div {
        let c = theme::palette(cx);
        let id = turn.id;
        let response = TextView::new(&turn.markdown)
            .w_full().scrollable(false).selectable(true)
            .image_source(|_| gpui::ImageSource::from(|_: &mut Window, _: &mut gpui::App|
                Some(Err(gpui::ImageCacheError::Asset("Chat images are disabled".into())))))
            .link(|link,_| https_link(&link.url).map(|url|link.clone().url(url)))
            .link_tooltip(|url,w,cx|Tooltip::new(url.clone()).build(w,cx))
            .on_link_click(|url,event,_,cx| {
                if matches!(event,gpui::ClickEvent::Mouse(click) if click.up.button != MouseButton::Left) {return;}
                if let Some(url) = https_link(url) { cx.open_url(&url); }
            });
        col()
            .w_full()
            .flex_shrink_0()
            .gap(px(7.))
            .pb(px(20.))
            .child(
                div()
                    .ml(px(18.))
                    .rounded(px(10.))
                    .bg(rgb(c.command))
                    .py(px(8.))
                    .px(px(12.))
                    .child(turn.prompt.clone())
                    .when(
                        !turn.attachments.is_empty() || !turn.tools.is_empty(),
                        |s| s.child(self.chat_context(Some(turn), cx).mt(px(6.))),
                    ),
            )
            .child(
                row()
                    .h(px(23.))
                    .gap(px(6.))
                    .child(icon(glyph('\u{eac7}'), 15., c.dim))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(turn.label.clone()),
                    )
                    .when(
                        turn.participant.is_some() && !turn.running && turn.error.is_none(),
                        |s| {
                            s.children(
                                [true, false].map(|helpful| self.chat_rating(turn, helpful, cx)),
                            )
                        },
                    )
                    .when(!turn.response.is_empty(), |s| {
                        s.child(
                            tool_button(("copy-chat", id as usize), "Copy Response", cx)
                                .child(icon(glyph('\u{ebcc}'), 14., c.dim))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    if let Some(turn) =
                                        app.chat.current.turns.iter().find(|t| t.id == id)
                                    {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            turn.response.clone(),
                                        ));
                                    }
                                })),
                        )
                    }),
            )
            .when(!turn.response.is_empty(), |s| s.child(response))
            .when(turn.running, |s| {
                s.child(
                    div().text_color(rgb(c.dim)).child(
                        if turn.stopping {
                            "Stopping…"
                        } else {
                            turn.status.as_deref().unwrap_or("Responding…")
                        }
                        .to_owned(),
                    ),
                )
            })
            .when(!turn.running && turn.error.is_none(), |s| {
                s.when(turn.response.is_empty() && turn.buttons.is_empty(), |s| {
                    let status = turn.status.clone().unwrap_or_else(|| "No response.".into());
                    s.child(div().text_color(rgb(c.dim)).child(status))
                })
                .when(!turn.buttons.is_empty(), |s| {
                    s.child(self.chat_buttons(turn, cx))
                })
                .when(
                    self.chat.current.turns.back().is_some_and(|t| t.id == id),
                    |s| {
                        s.children(
                            turn.followups
                                .iter()
                                .enumerate()
                                .map(|(ix, item)| self.chat_followup_link(id, ix, item, cx)),
                        )
                    },
                )
            })
            .when_some(turn.error.as_ref(), |s, err| {
                s.child(div().text_color(rgb(c.dim)).child(err.clone()))
            })
    }

    fn chat_rating(&self, turn: &Turn, helpful: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = theme::palette(cx);
        let selected = turn.vote == Some(helpful);
        let id = turn.id;
        let code = match (helpful, selected) {
            (true, true) => '\u{ec14}',
            (true, false) => '\u{eb6c}',
            (false, true) => '\u{ec13}',
            (false, false) => '\u{eb6b}',
        };
        tool_button(
            (if helpful { "chat-up" } else { "chat-down" }, id as usize),
            if helpful { "Helpful" } else { "Not Helpful" },
            cx,
        )
        .child(icon(
            glyph(code),
            14.,
            if selected { c.link } else { c.dim },
        ))
        .on_click(cx.listener(move |app, _, _, cx| app.chat_vote(id, helpful, cx)))
    }

    fn chat_buttons(&self, turn: &Turn, cx: &mut Context<Self>) -> Div {
        let c = theme::palette(cx);
        let id = turn.id;
        let session = self.chat.current.id;
        row().gap(px(4.)).flex_wrap().children(turn.buttons.iter().map(|button| {
            let handle=button.handle;
            let title=button.title.clone();
            row().id(("chat-command",handle as usize)).px(px(9.)).h(px(25.)).max_w(relative(1.))
                .cursor_pointer().rounded(px(3.)).bg(rgb(c.button)).hover(|s|s.bg(rgb(c.button_hover)))
                .text_size(px(12.)).text_color(rgb(c.button_text)).child(div().truncate().child(title.clone()))
                .tooltip(move|w,cx|Tooltip::new(title.clone()).build(w,cx))
                .on_click(cx.listener(move |app,_,_,_|{
                    if app.chat.current.id==session {
                        app.send(json!({"type":"chat","op":"button","session":session,"id":id,"handle":handle}));
                    }
                }))
        }))
    }

    fn chat_followup_link(
        &self,
        id: u64,
        index: usize,
        item: &host::chat::Followup,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let c = theme::palette(cx);
        let hint = item.prompt.clone();
        row()
            .id(SharedString::from(format!("chat-followup-{id}-{index}")))
            .gap(px(5.))
            .text_color(rgb(c.link))
            .cursor_pointer()
            .hover(|s| s.underline())
            .child(icon(icons::ARROW_RIGHT, 13., c.link))
            .child(div().min_w_0().truncate().child(item.title.clone()))
            .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
            .on_click(cx.listener(move |app, _, w, cx| app.chat_followup(id, index, w, cx)))
    }

    fn chat_composer(&self, cx: &mut Context<Self>) -> Div {
        let c = theme::palette(cx);
        let chat = &self.chat;
        let model = chat.model();
        let running = chat.current.running().is_some();
        let ready = model.is_some() && !chat.input.read(cx).value().trim().is_empty();
        let name = model.map(|m| m.name.clone()).unwrap_or_else(|| {
            if chat.current.model.is_some() {
                "Model unavailable"
            } else {
                "Select model"
            }
            .to_string()
        });
        let tooltip = model
            .map(|m| format!("{} · {} · {}", m.vendor, m.id, m.extension_id))
            .unwrap_or_else(|| "Select Language Model".into());
        col()
            .mx(px(10.))
            .mb(px(10.))
            .p(px(8.))
            .gap(px(5.))
            .flex_shrink_0()
            .rounded(px(9.))
            .border_1()
            .border_color(rgb(c.input_border))
            .bg(rgb(c.input))
            .when(
                !chat.current.attachments.is_empty() || !chat.current.tools.is_empty(),
                |s| s.child(self.chat_context(None, cx)),
            )
            .child(
                Textarea::new(&chat.input)
                    .appearance(false)
                    .bordered(false)
                    .aria_label("Chat input"),
            )
            .child(
                row()
                    .gap(px(4.))
                    .when(!chat.participants.is_empty(), |s| {
                        s.child(
                            tool_button("chat-attach", "Add Context…", cx)
                                .child(icon(
                                    self.product_icons.get("attach", glyph('\u{ec34}')),
                                    16.,
                                    c.text,
                                ))
                                .on_click(
                                    cx.listener(|app, _, w, cx| {
                                        app.chat_menu(Menu::Context, w, cx)
                                    }),
                                ),
                        )
                        .child(
                            tool_button("chat-mentions", "Mention a Chat Participant", cx)
                                .text_size(px(15.))
                                .child("@")
                                .on_click(cx.listener(|app, _, w, cx| app.chat_mentions(w, cx))),
                        )
                    })
                    .child(
                        row()
                            .id("chat-model-picker")
                            .min_w_0()
                            .h(px(24.))
                            .px(px(4.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(rgb(c.text))
                            .gap(px(3.))
                            .hover(|s| s.bg(rgb(c.hover)))
                            .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
                            .child(div().min_w_0().truncate().child(name))
                            .child(icon(icons::CHEVRON_DOWN, 12., c.dim))
                            .on_click(
                                cx.listener(|app, _, w, cx| app.chat_menu(Menu::Models, w, cx)),
                            ),
                    )
                    .child(spacer())
                    .child(
                        row()
                            .id("chat-submit")
                            .size(px(24.))
                            .flex_shrink_0()
                            .justify_center()
                            .cursor_pointer()
                            .rounded(px(5.))
                            .tooltip(move |w, cx| {
                                Tooltip::new(if running {
                                    "Stop (Esc)"
                                } else {
                                    "Send (Enter)"
                                })
                                .build(w, cx)
                            })
                            .when(ready || running, |s| {
                                s.bg(rgb(c.button)).hover(|s| s.bg(rgb(c.button_hover)))
                            })
                            .when(!ready && !running, |s| s.cursor_default().bg(rgb(c.hover)))
                            .child(icon(
                                glyph(if running { '\u{ead7}' } else { '\u{eaa1}' }),
                                16.,
                                if ready || running {
                                    c.button_text
                                } else {
                                    c.dim
                                },
                            ))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                if running {
                                    app.stop_chat(cx);
                                } else if ready {
                                    app.submit_chat(w, cx);
                                }
                            })),
                    ),
            )
    }

    pub(super) fn chat_view(&self, cx: &mut Context<Self>) -> Div {
        let c = theme::palette(cx);
        let chat = &self.chat;
        let composer = !chat.models.is_empty() || !chat.current.turns.is_empty();
        // open_chat focuses this handle even while no input is mounted.
        // Keep the workbench key path live until the composer takes over.
        let mut body = col()
            .when(!composer, |body| {
                body.track_focus(&chat.input.focus_handle(cx))
            })
            .size_full()
            .text_size(px(13.))
            .text_color(rgb(c.sidebar_text));
        if chat.current.turns.is_empty() {
            let (title, hint) = if !self.trust.trusted {
                (
                    "Restricted Mode",
                    "Chat uses extensions. Review workspace trust before enabling them.".into(),
                )
            } else if self.disable_extensions {
                (
                    "Extensions are disabled",
                    "Reopen this workspace with extensions enabled to use Chat.".into(),
                )
            } else if chat.loading && chat.models.is_empty() {
                ("Finding language models…", String::new())
            } else if chat.models.is_empty() {
                (
                    "No language models available",
                    "Install an extension that provides a chat model, then refresh the model list."
                        .into(),
                )
            } else if let Some(recipient) = chat.recipient(cx) {
                (
                    "Chat with a participant",
                    format!(
                        "{} receives this message through {}.",
                        recipient.full_name, recipient.extension_id
                    ),
                )
            } else if let Some(model) = chat.model() {
                (
                    "Start a conversation",
                    format!("Messages go to {} via {}.", model.name, model.extension_id),
                )
            } else {
                (
                    "Choose a model",
                    "Select the language model you want to use for this chat.".into(),
                )
            };
            body = body.child(
                col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .px(px(26.))
                    .justify_center()
                    .items_center()
                    .gap(px(9.))
                    .child(icon(glyph('\u{eac7}'), 32., c.dim))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_center()
                            .child(title),
                    )
                    .child(div().text_center().text_color(rgb(c.dim)).child(hint))
                    .when(!self.trust.trusted, |s| {
                        s.child(button(
                            "workbench.trust.manage",
                            "Manage Workspace Trust",
                            cx,
                        ))
                    })
                    .when(
                        self.trust.trusted
                            && !self.disable_extensions
                            && !chat.loading
                            && chat.models.is_empty(),
                        |s| s.child(button("extensions", "Show Extensions", cx)),
                    ),
            );
        } else {
            body = body.child(
                col()
                    .id("chat-transcript")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&chat.current.scroll)
                    .px(px(14.))
                    .py(px(16.))
                    .children(
                        chat.current
                            .turns
                            .iter()
                            .map(|turn| self.chat_turn(turn, cx)),
                    ),
            );
        }
        body.when_some(chat.error.as_ref(), |s, err| {
            s.child(
                div()
                    .px(px(14.))
                    .pb(px(8.))
                    .text_color(rgb(c.dim))
                    .child(err.clone()),
            )
        })
        .when_some(chat.menu, |s, menu| s.child(self.chat_choices(menu, cx)))
        .when(composer, |s| s.child(self.chat_composer(cx)))
    }
}
