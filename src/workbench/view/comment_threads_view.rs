//! Review widgets share the editor's display map with CodeLens. Render them
//! after the editor has computed this frame's row bounds and scroll offset.
use super::*;
use comment_threads::Action;
use gpui::{AnyElement, AvailableSpace, StyledText, canvas, point, size};
use gpui_kit::component::input::{EditorMode, InputModeKind, Textarea};
use host::review_comments::{Command, Key, Thread};

#[derive(Clone, Copy)]
struct Target {
    key: Key,
    revision: u64,
    comment: Option<u64>,
}
impl Target {
    fn thread(t: &Thread) -> Self {
        Self {
            key: t.key(),
            revision: t.revision,
            comment: None,
        }
    }
    fn button(
        self,
        label: &str,
        action: Action,
        enabled: bool,
        primary: bool,
        cx: &mut Context<Workbench>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let title = SharedString::from(label.to_owned());
        let id = SharedString::from(match &action {
            Action::Title(id) => format!("title-{id}"),
            Action::Submit(id) => format!("submit-{id}"),
            Action::Reaction(i) => format!("reaction-{i}"),
            _ => label.to_owned(),
        });
        row()
            .id(id)
            .h(px(22.))
            .rounded(px(3.))
            .px(px(6.))
            .min_w_0()
            .text_size(px(12.))
            .text_color(rgb(if primary {
                colors.button_text
            } else {
                colors.link
            }))
            .when(primary, |s| s.bg(rgb(colors.button)))
            .when(!enabled, |s| s.opacity(0.55))
            .when(enabled, |s| {
                s.cursor_pointer()
                    .hover(move |s| {
                        s.bg(rgb(if primary {
                            colors.button_hover
                        } else {
                            colors.hover
                        }))
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.review_action(
                            self.key,
                            self.revision,
                            self.comment,
                            action.clone(),
                            w,
                            cx,
                        );
                    }))
            })
            .child(div().truncate().child(title.clone()))
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
    }

    fn titles(self, actions: &[Command], cx: &mut Context<Workbench>) -> Vec<Stateful<Div>> {
        actions
            .iter()
            .filter(|c| c.when_empty)
            .map(|c| self.button(&c.label, Action::Title(c.id.clone()), true, false, cx))
            .collect()
    }
}

impl Workbench {
    pub(super) fn comments_panel(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let threads = self
            .comments
            .data
            .threads
            .iter()
            .filter(|t| !t.comments.is_empty());
        let mut list = col()
            .id("review-comments-list")
            .size_full()
            .overflow_y_scroll();
        let mut empty = true;
        for t in threads {
            empty = false;
            let target = Target::thread(t);
            let file = t.path.as_deref().map(name).unwrap_or_else(|| t.uri.clone());
            let location = if t.range.is_some() {
                format!("{}:{}", file, t.line() + 1)
            } else {
                file
            };
            let note = &t.comments[0];
            let summary = note.body.lines().next().unwrap_or("");
            let summary = if note.markdown {
                hints::inert_markdown(summary, colors)
            } else {
                StyledText::new(summary.to_owned())
            };
            let tip = t
                .path
                .as_deref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| t.uri.clone());
            list = list.child(
                col()
                    .id(SharedString::from(format!(
                        "review-list-{}-{}",
                        t.controller, t.handle
                    )))
                    .flex_shrink_0()
                    .px(px(16.))
                    .py(px(5.))
                    .gap(px(2.))
                    .cursor_pointer()
                    .when(self.comments.focused == Some(t.key()), |s| {
                        s.bg(rgb(colors.selected))
                    })
                    .hover(move |s| s.bg(rgb(colors.hover)))
                    .child(
                        row()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .text_color(rgb(colors.dim))
                            .child(
                                div()
                                    .text_color(rgb(colors.text))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(location),
                            )
                            .child(if t.resolved {
                                "Resolved"
                            } else if t.outdated {
                                "Outdated"
                            } else {
                                "Unresolved"
                            })
                            .when(t.comments.len() > 1, |s| {
                                s.child(count_badge(t.comments.len() as u64, colors))
                            })
                            .child(spacer())
                            .child(div().truncate().child(t.owner.clone())),
                    )
                    .child(
                        row()
                            .gap(px(8.))
                            .pl(px(12.))
                            .text_size(px(13.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(note.author.clone()),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(summary)),
                    )
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.review_action(target.key, target.revision, None, Action::Reveal, w, cx)
                    })),
            );
        }
        if empty {
            return row()
                .size_full()
                .justify_center()
                .text_color(rgb(colors.dim))
                .child("No comments in this workspace.");
        }
        div().size_full().min_h_0().child(list)
    }

    fn comment_form(
        &self,
        target: Target,
        actions: &[Command],
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let input = self
            .comments
            .forms
            .get(&(target.key.0, target.key.1, target.comment))?;
        let text = input.read(cx).value();
        let valid = text.encode_utf16().count() <= 65536;
        let colors = theme::palette(cx);
        let buttons = actions.iter().enumerate().map(|(i, c)| {
            target.button(
                &c.label,
                Action::Submit(c.id.clone()),
                valid && c.enabled(!text.is_empty()),
                i == 0,
                cx,
            )
        });
        Some(
            col()
                .flex_shrink_0()
                .gap(px(4.))
                .pt(px(4.))
                .child(Textarea::new(input).h(px(40.)))
                .child(
                    row()
                        .gap(px(4.))
                        .child(spacer())
                        .when(!valid, |s| {
                            s.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(colors.dim))
                                    .child("Comment too long"),
                            )
                        })
                        .children(buttons),
                ),
        )
    }

    fn comment_widget(&self, t: &Thread, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme::palette(cx);
        let target = Target::thread(t);
        let active = self.comments.focused == Some(t.key());
        let mut header = row()
            .flex_shrink_0()
            .h(px(30.))
            .gap(px(4.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t.label.clone().unwrap_or_else(|| t.owner.clone())),
            )
            .when(t.resolved, |s| {
                s.child(div().text_color(rgb(colors.added)).child("Resolved"))
            })
            .when(t.outdated, |s| {
                s.child(div().text_color(rgb(colors.dim)).child("Outdated"))
            })
            .children(target.titles(&t.actions, cx));
        if t.draft {
            header = header
                .child(target.button(
                    "Move to Selection",
                    Action::Move,
                    self.can_comment(false, cx),
                    false,
                    cx,
                ))
                .child(target.button("Discard", Action::Discard, true, false, cx));
        }
        header = header.child(target.button("Collapse", Action::Collapse(false), true, false, cx));
        let mut list = col()
            .id("comment-history")
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.comments.scroll[&t.key()]);
        for c in &t.comments {
            let note = Target {
                comment: Some(c.id),
                ..target
            };
            let mut entry = col()
                .id(SharedString::from(format!("comment-{}", c.id)))
                .flex_shrink_0()
                .border_t_1()
                .border_color(rgb(colors.border))
                .py(px(4.))
                .when(active && self.comments.selected == Some(c.id), |s| {
                    s.bg(rgb(colors.selected))
                })
                .child(
                    row()
                        .gap(px(5.))
                        .h(px(22.))
                        .text_color(rgb(colors.dim))
                        .child(
                            div()
                                .truncate()
                                .text_color(rgb(colors.bright))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(c.author.clone()),
                        )
                        .children(c.label.clone().map(|s| div().truncate().child(s)))
                        .children(
                            c.timestamp
                                .as_deref()
                                .and_then(|s| s.parse::<jiff::Timestamp>().ok())
                                .map(|ts| {
                                    let date = if self.settings.get("comments.useRelativeTime", "")
                                        == false
                                    {
                                        blame::local_date(ts.as_second())
                                    } else {
                                        blame::age(
                                            jiff::Timestamp::now().as_second(),
                                            ts.as_second(),
                                        )
                                    };
                                    div().truncate().text_size(px(11.)).child(date)
                                }),
                        )
                        .child(spacer())
                        .children(note.titles(&c.actions, cx)),
                )
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.review_action(note.key, note.revision, note.comment, Action::Active, w, cx)
                }));
            if let Some(form) = self.comment_form(note, &c.edit_actions, cx) {
                entry = entry.child(form);
            } else {
                let body = if c.markdown {
                    hints::inert_markdown(&c.body, colors)
                } else {
                    StyledText::new(c.body.clone())
                };
                entry = entry.child(div().line_height(px(19.)).child(body));
            }
            if !c.reactions.is_empty() {
                entry = entry.child(row().flex_wrap().gap(px(3.)).pt(px(2.)).children(
                    c.reactions.iter().enumerate().map(|(i, r)| {
                        let label = format!("{} {}", r.label, r.count);
                        note.button(&label, Action::Reaction(i), r.enabled, r.active, cx)
                    }),
                ));
            }
            list = list.child(entry);
        }
        col()
            .id(SharedString::from(format!(
                "review-{}-{}",
                t.controller, t.handle
            )))
            .occlude()
            .size_full()
            .overflow_hidden()
            .px(px(10.))
            .pb(px(6.))
            .bg(rgb(colors.sidebar))
            .text_color(rgb(colors.text))
            .text_size(px(13.))
            .border_1()
            .border_color(rgb(if active { colors.accent } else { colors.border }))
            .child(header)
            .child(list)
            .children(self.comment_form(target, &t.reply_actions, cx))
            .into_any_element()
    }

    pub(super) fn comment_layer(
        &self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let rows = self.review_rows(editor, cx);
        if rows.is_empty() {
            return None;
        }
        let editor = editor.clone();
        let state = editor.read(cx);
        let ghost = if EditorMode::has_inline_completion(state) {
            self.inline
                .preview(editor.entity_id(), state.cursor())
                .map(|s| {
                    (
                        Pos::at(state.text(), state.cursor()).line,
                        s.matches('\n').count(),
                    )
                })
        } else {
            None
        };
        let widgets: Vec<_> = rows
            .into_iter()
            .map(|(line, rows, t)| (line, rows, self.comment_widget(t, cx)))
            .collect();
        Some(
            canvas(
                move |_, window, cx| {
                    let state = editor.read(cx);
                    let bounds = state.input_bounds();
                    let Some(h) = state.line_height() else {
                        return vec![];
                    };
                    let x = bounds.left() + state.line_number_width();
                    let width = bounds.right() - x - px(12.);
                    if width <= px(0.) {
                        return vec![];
                    }
                    let mut layers = vec![];
                    let mut last = None;
                    let mut offset = 0;
                    for (line, rows, widget) in widgets {
                        let Some(b) = editor.read(cx).row_bounds(line) else {
                            continue;
                        };
                        if last != Some(line) {
                            last = Some(line);
                            offset = ghost.filter(|(row, _)| *row == line).map_or(0, |(_, n)| n);
                        }
                        let y = b.bottom() + h * offset as f32;
                        offset += rows;
                        let height = h * rows as f32;
                        if y + height <= bounds.top() || y >= bounds.bottom() {
                            continue;
                        }
                        let mut layer = div()
                            .w(width)
                            .h(height)
                            .overflow_hidden()
                            .child(widget)
                            .into_any_element();
                        layer.prepaint_as_root(
                            point(x, y),
                            size(width, height).map(AvailableSpace::Definite),
                            window,
                            cx,
                        );
                        layers.push(layer);
                    }
                    layers
                },
                |_, layers: Vec<AnyElement>, window, cx| {
                    for mut layer in layers {
                        layer.paint(window, cx);
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }
}
