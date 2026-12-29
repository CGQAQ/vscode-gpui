//! Review widgets share the editor's display map with CodeLens. Render them
//! after the editor has computed this frame's row bounds and scroll offset.
use super::*;
use crate::workbench::locale::Textarea;
use comment_threads::Action;
use gpui::{AnyElement, AvailableSpace, StyledText, canvas, point, size};
use gpui_kit::component::input::{EditorMode, InputModeKind};
use host::review_comments::{Command, Comment, Key, Thread};

#[derive(Clone, Copy)]
pub(super) struct Target {
    pub key: Key,
    revision: u64,
    pub comment: Option<u64>,
}

/// "Comment by Ada, Pending, 2 hours ago, Is this right?"
fn comment_words(comment: &Comment, time: Option<&str>) -> String {
    let author = format!("Comment by {}", comment.author);
    let label = comment.label.as_deref().unwrap_or_default();
    roles::words([&*author, label, time.unwrap_or_default(), &comment.body])
}

/// The heading of a discussion. Only one with comments has the name of the
/// extension that it comes from.
fn title_of(t: &Thread) -> &str {
    let label = t.label.as_deref().filter(|label| !label.is_empty());
    label.unwrap_or(match t.comments.is_empty() {
        true => say("Start discussion"),
        false => &t.owner,
    })
}

/// "Review, 3 comments, Resolved"
fn thread_words(t: &Thread) -> String {
    let title = title_of(t);
    let count = roles::counted(t.comments.len(), "comment");
    let resolved = if t.resolved { "Resolved" } else { "" };
    let outdated = if t.outdated { say("Outdated") } else { "" };
    roles::words([title, &*count, resolved, outdated])
}

/// How high all comments of a discussion are, once they were drawn.
pub(in crate::workbench) fn notes_height(scroll: &gpui::ScrollHandle, count: usize) -> Option<f32> {
    let first = scroll.bounds_for_item(0)?;
    let last = scroll.bounds_for_item(count.saturating_sub(1))?;
    Some(f32::from(last.bottom() - first.top()))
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
        let title = SharedString::from(label.to_owned());
        let text = div().truncate().child(title.clone());
        self.plain_button(label, action, enabled, primary, cx)
            .child(text)
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
    }

    /// A button without anything in it.
    pub(super) fn plain_button(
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
            .named(Role::Button, title.clone())
            .h(px(22.))
            .rounded(px(3.))
            .px(px(6.))
            .min_w_0()
            .text_size(px(12.))
            .text_color(rgb(colors.link))
            .when(primary, |s| s.filled(colors))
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
    }

    /// Commands with an icon show only that, so that the heading has room.
    fn titles(
        self,
        actions: &[Command],
        icons: &file_icons::ProductIcons,
        cx: &mut Context<Workbench>,
    ) -> Vec<Stateful<Div>> {
        actions
            .iter()
            .filter(|c| c.when_empty)
            .map(|c| {
                let action = Action::Title(c.id.clone());
                let glyph = (c.icon_id.as_deref(), c.icon);
                match menus::art_of(Some(&c.id), glyph, icons) {
                    Some(art) => self.icon_button(&c.label, action, art, cx),
                    None => self.button(&c.label, action, true, false, cx),
                }
            })
            .collect()
    }

    fn icon_button(
        self,
        label: &str,
        action: Action,
        art: menus::TitleArt,
        cx: &mut Context<Workbench>,
    ) -> Stateful<Div> {
        let title = SharedString::from(label.to_owned());
        self.plain_button(label, action, true, false, cx)
            .flex_shrink_0()
            .justify_center()
            .w(px(22.))
            .px_0()
            .child(toolbar_icon(art, cx))
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
    }
}

impl Workbench {
    /// The open conversation, and the comment in it, that was chosen last.
    pub(in crate::workbench) fn chosen_comment(&self) -> Option<(Key, Option<u64>)> {
        let thread = self.comments.thread(self.comments.focused?)?;
        (thread.expanded).then_some((thread.key(), self.comments.selected))
    }

    /// What a screen reader says for a conversation or a comment in it.
    pub(in crate::workbench) fn comment_words(
        &self,
        (key, id): (Key, Option<u64>),
    ) -> Option<String> {
        let thread = self.comments.thread(key)?;
        let Some(comment) = thread.comments.iter().find(|c| Some(c.id) == id) else {
            return Some(thread_words(thread));
        };
        let time = self.comment_time(comment.timestamp.as_deref());
        Some(comment_words(comment, time.as_deref()))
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
                .child(
                    Textarea::new(input)
                        .aria_label("Comment")
                        .field(colors)
                        .h(px(40.)),
                )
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

    /// The title of a window over the text also moves it.
    pub(in crate::workbench) fn comment_widget(
        &self,
        t: &Thread,
        (editor, floats): (gpui::EntityId, bool),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = theme::palette(cx);
        let target = Target::thread(t);
        let active = self.comments.focused == Some(t.key());
        let done = theme::named(cx, "commentsView.resolvedIcon", colors.panel);
        let mut header = row()
            .flex_shrink_0()
            .h(px(30.))
            .gap(px(4.))
            .when(floats, |s| {
                s.relative().child(self.comment_edge(t.key(), [0, 0], cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title_of(t).to_owned()),
            )
            .when(t.resolved, |s| {
                s.child(div().text_color(rgb(done)).child("Resolved"))
            })
            .when(t.outdated, |s| {
                s.child(div().text_color(rgb(colors.dim)).child(say("Outdated")))
            })
            .children(target.titles(&t.actions, &self.product_icons, cx));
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
        if !t.in_cell() {
            // As in VS Code, one without comments goes away for good.
            let (name, usual) = match t.comments.is_empty() {
                true => ("trashcan", '\u{ea81}'),
                false => ("review-comment-collapse", '\u{eab7}'),
            };
            let art = self.product_icons.get(name, icons::drawn(usual)).to_vec();
            let art = menus::TitleArt::Glyph(art);
            header = header.child(target.icon_button("Collapse", Action::Hide, art, cx));
        }
        // The wheel goes on to a list of files if there is nothing to scroll here.
        let scroll = &self.comments.scroll[&t.key()];
        let passes = self.is_side_in_list(editor);
        let keeps = passes && scroll.max_offset().y > px(0.);
        let mut list = col()
            .when(keeps, InteractiveElement::occlude)
            .id("comment-history")
            .named(Role::List, "Comments")
            .aria_size_of_set(t.comments.len())
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(scroll);
        for (ix, c) in t.comments.iter().enumerate() {
            let time = self.comment_time(c.timestamp.as_deref());
            let selected = active && self.comments.selected == Some(c.id);
            let note = Target {
                comment: Some(c.id),
                ..target
            };
            let mut entry = col().flex_1().min_w_0().child(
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
                        time.clone()
                            .map(|date| div().truncate().text_size(px(11.)).child(date)),
                    )
                    .child(spacer())
                    .children(note.titles(&c.actions, &self.product_icons, cx)),
            );
            let frame = row()
                .items_start()
                .id(SharedString::from(format!("comment-{}", c.id)))
                .named(Role::ListItem, comment_words(c, time.as_deref()))
                .aria_position_in_set(ix)
                .aria_selected(selected)
                .flex_shrink_0()
                .border_t_1()
                .border_color(rgb(colors.border))
                .py(px(4.))
                .when(selected, |s| s.chosen(colors))
                .children(self.comment_face(c.face.as_ref(), floats, cx))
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
            list = list.child(frame.child(entry.children(self.comment_reactions(note, c, cx))));
        }
        col()
            .id(SharedString::from(format!(
                "review-{}-{}",
                t.controller, t.handle
            )))
            .named(Role::Group, thread_words(t))
            .map(|s| {
                if passes {
                    s.block_mouse_except_scroll()
                } else {
                    s.occlude()
                }
            })
            .capture_any_mouse_down(cx.listener(move |_, _, w, cx| {
                cx.defer_here(w, move |app, w, cx| app.write_in(editor, w, cx));
            }))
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
            .children(self.comment_form(target, &t.reply_actions, cx).map(|form| {
                let face = t.face.as_ref().filter(|_| !floats);
                let face = face.and_then(|face| self.comment_face(Some(face), false, cx));
                row()
                    .items_start()
                    .flex_shrink_0()
                    .children(face)
                    .child(form.flex_1().min_w_0())
            }))
            .into_any_element()
    }

    pub(super) fn comment_layer(
        &self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.comments_float(editor, cx) {
            return self.comment_windows(editor, cx);
        }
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
        // The next frame makes the widget as high as its comments.
        let measured = |t: &Thread| {
            let scroll = self.comments.scroll[&t.key()].clone();
            (t.key(), t.comments.len(), scroll)
        };
        let widgets: Vec<_> = rows
            .into_iter()
            .map(|(line, rows, t)| {
                let widget = self.comment_widget(t, (editor.entity_id(), false), cx);
                (line, rows, measured(t), widget)
            })
            .collect();
        let owner = cx.weak_entity();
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
                    let mut heights = vec![];
                    for (line, rows, measured, widget) in widgets {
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
                        let (key, count, scroll) = measured;
                        heights.extend(notes_height(&scroll, count).map(|height| (key, height)));
                    }
                    if !heights.is_empty() {
                        // The window is being drawn, so the editor makes room after it.
                        cx.defer(move |cx| {
                            let _ = owner.update(cx, |app, cx| app.measured_comments(heights, cx));
                        });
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
