//! The Comments view: every thread of the workspace, by file.
use super::*;
use crate::workbench::list_commands::List;
use comment_threads::{BY_PLACE, BY_TIME, COLLAPSE, EXPAND, Pick, RESOLVED, Row, UNRESOLVED};
use gpui::StyledText;
use host::review_comments::{Key, Thread};
use menus::{MenuSpot, items::flag, rows::RowMenu};
use std::sync::LazyLock;

static OPEN: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ec0a}').unwrap());
static DONE: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ea6b}').unwrap());
static INDENT: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ebf9}').unwrap());

/// What extensions add to a conversation.
fn spot_of(thread: &Thread) -> MenuSpot {
    let target = json!({"controller": thread.controller, "handle": thread.handle});
    MenuSpot::new("commentsView/commentThread/context", thread.menu, target)
}

fn dim(text: impl Into<SharedString>, colors: theme::Palette) -> Div {
    div()
        .truncate()
        .text_size(px(12.))
        .text_color(rgb(colors.dim))
        .child(text.into())
}

fn replies(thread: &Thread) -> String {
    match thread.comments.len() {
        0 | 1 => String::new(),
        2 => say("1 reply").into(),
        count => phrase(&format!("{} replies", count - 1)).into_owned(),
    }
}

impl Workbench {
    pub(super) fn comment_time(&self, stamp: Option<&str>) -> Option<String> {
        let time = stamp?.parse::<jiff::Timestamp>().ok()?.as_second();
        Some(
            if self.settings.get("comments.useRelativeTime", "") == false {
                blame::local_date(time)
            } else {
                ages::from_now(jiff::Timestamp::now().as_second(), time, true, true)
            },
        )
    }

    pub(super) fn comments_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let list = &self.comments.list;
        let count = list.rows.len();
        let mut body = col()
            .id("comments-panel")
            .rows("Comments", count)
            .size_full()
            .track_focus(&self.comments.focus);
        if list.total == 0 {
            return body
                .items_center()
                .justify_center()
                .text_color(rgb(colors.dim))
                .child(gpui::text!(say(
                    "There are no comments in this workspace yet."
                )));
        }
        body = body.child(self.comment_filters(cx));
        if count == 0 {
            return body.child(
                row()
                    .px(px(18.))
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child(gpui::text!(say("No comments match the filter.")))
                    .child(
                        div()
                            .id("clear-comment-filters")
                            .text_color(rgb(colors.link))
                            .cursor_pointer()
                            .link("Clear Filters", cx)
                            .child(say("Clear Filters"))
                            .on_click(
                                cx.listener(|app, _, w, cx| app.clear_comment_filters(w, cx)),
                            ),
                    ),
            );
        }
        let rows = uniform_list(
            "comment-rows",
            count,
            cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                (range.filter_map(|ix| app.comment_row(ix, cx))).collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .track_scroll(&self.comments.list_scroll);
        body.child(self.dress(List::Comments, rows, cx))
    }

    fn comment_filters(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let comments = &self.comments;
        let list = &comments.list;
        let hides = comments.memory.hide_resolved || comments.memory.hide_unresolved;
        row()
            .flex_shrink_0()
            .px(px(12.))
            .pb(px(5.))
            .gap(px(4.))
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mr(px(6.))
                    .child(Input::new(&comments.query).field(colors).cleanable(true)),
            )
            .when(list.shown < list.total, |s| {
                s.child(dim(
                    phrase(&format!("Showing {} of {}", list.shown, list.total)).into_owned(),
                    colors,
                ))
            })
            .child(self.tool_row("comments", "Comments", cx, |cx| {
                let filters = tool_button("comment-filters", "More Filters...", cx)
                    .when(hides, |s| s.chosen(colors))
                    .child(icon(icons::list_filter(), 16., colors.text))
                    .on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                        let memory = &app.comments.memory;
                        let item = |menu: NativeMenu, label: &'static str, on, id| {
                            menu.menu_with_check(label, on, Box::new(Cmd(id)))
                        };
                        let menu = NativeMenu::new();
                        let menu =
                            item(menu, "Show Unresolved", !memory.hide_unresolved, UNRESOLVED);
                        let menu = item(menu, "Show Resolved", !memory.hide_resolved, RESOLVED);
                        let sort = NativeMenu::new();
                        let sort = item(sort, "Position in File", !memory.newest, BY_PLACE);
                        let sort = item(sort, "Updated Time", memory.newest, BY_TIME);
                        menu.separator()
                            .submenu("Sort By", sort)
                            .show(event.position(), w, cx);
                    }));
                let filters = self.in_header(filters, cx);
                let bar = self.toolbar(toolbars::VIEW, cx);
                let (id, glyph, title) = match list.any_open() {
                    true => (COLLAPSE, icons::COLLAPSE, "Collapse All"),
                    false => (EXPAND, icons::expand_all(), "Expand All"),
                };
                let fold = (self.head_tool(&bar, id, glyph, title, cx))
                    .or_else(|| self.hidden_button(&bar, "comments-hidden", cx));
                (row().flex_shrink_0().gap(px(4.)))
                    .child(filters)
                    .children(fold)
            }))
    }

    pub(super) fn comment_row(&self, ix: usize, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let colors = theme::palette(cx);
        let comments = &self.comments;
        let line = comments.list.rows.get(ix)?;
        let pick = line.pick();
        let selected = comments.list.selected.as_ref() == Some(&pick);
        // The replies belong to the row above them, which says their number.
        let here = selected && !matches!(line, Row::Replies(_));
        let row = list_row(ix, selected, colors).follows(here, self);
        let row = match line {
            Row::File { first, open, .. } => {
                self.comment_file((row, ix), comments.thread(*first)?, *open, cx)
            }
            Row::Thread(key) => self.comment_thread((row, ix), comments.thread(*key)?, cx),
            Row::Replies(key) => {
                let thread = comments.thread(*key)?;
                let last = thread.comments.last()?;
                let count = replies(thread);
                let last_one = format!("Last reply from {}", last.author);
                let last_one = phrase(&last_one).into_owned();
                let time = self.comment_time(last.timestamp.as_deref());
                let when = time.as_deref().unwrap_or_default();
                row.pl(px(30. + self.indent_of(2)))
                    .says(roles::words([&*count, &*last_one, when]))
                    .branch(2, None)
                    .child(icon(&INDENT, 14., colors.dim))
                    .child(dim(count, colors).flex_shrink_0())
                    .child(dim(last_one, colors))
                    .children(time.map(|time| dim(format!("· {time}"), colors).flex_shrink_0()))
            }
        };
        let row = match pick {
            Pick::Thread(key) => row.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.show_comment_menu(key, event.position, w, cx);
                }),
            ),
            Pick::File(_) => row,
        };
        Some(row.on_click(cx.listener(move |app, event, w, cx| {
            if !app.takes_pinned(List::Comments, ix, event, w, cx) {
                app.open_comment_row(pick.clone(), w, cx);
            }
        })))
    }

    fn comment_file(
        &self,
        (row, ix): (Stateful<Div>, usize),
        thread: &Thread,
        open: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let name = self.text_name(thread.text());
        let path =
            { thread.path.clone() }.unwrap_or_else(|| comment_threads::file_name(thread).into());
        let folder = (thread.path.as_deref())
            .and_then(Path::parent)
            .map(|folder| self.workspace.project.label(folder));
        let tip = match &thread.path {
            Some(path) => workspace::full_label(path),
            None => thread.uri.clone(),
        };
        let glyph = if open {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        };
        let arrow = icon(glyph, 16., colors.text);
        let place = folder.as_deref().unwrap_or_default();
        let row = row
            .pl(px(8.))
            .says(roles::words([&*name, place, &*thread.owner]))
            .branch(0, Some(open))
            .child(self.fold_mark((List::Comments, ix), arrow, cx))
            .child(self.file_icons.file(&path, document::language(&path), cx))
            .child(div().min_w_0().truncate().child(name))
            .children(folder.map(|folder| dim(folder, colors).max_w(relative(0.5))))
            .child(spacer())
            .child(dim(thread.owner.clone(), colors));
        self.tip(row, (List::Comments, ix), tip, cx)
    }

    fn comment_thread(
        &self,
        (row, ix): (Stateful<Div>, usize),
        thread: &Thread,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let Some(note) = thread.comments.first() else {
            return row;
        };
        let text = note.body.lines().find(|line| !line.trim().is_empty());
        let text = text.unwrap_or_default();
        let preview = if note.markdown {
            hints::inert_markdown(text, colors)
        } else {
            StyledText::new(text.to_owned())
        };
        let (glyph, key, usual, state) = if thread.unresolved {
            let key = "commentsView.unresolvedIcon";
            (&OPEN, key, colors.accent, "Unresolved")
        } else if thread.resolved {
            (&DONE, "commentsView.resolvedIcon", colors.dim, "Resolved")
        } else {
            (&DONE, "", colors.text, "")
        };
        let lines = thread.range.map(|r| match (r[0] + 1, r[2] + 1) {
            (a, b) if a == b => format!("[Ln {a}]"),
            (a, b) => format!("[Ln {a}-{b}]"),
        });
        let time = self.comment_time(note.timestamp.as_deref());
        let place = thread.range.map(|r| match (r[0] + 1, r[2] + 1) {
            (a, b) if a == b => format!("line {a}"),
            (a, b) => format!("lines {a} to {b}"),
        });
        let spoken = roles::words([
            &*format!("Comment by {}", note.author),
            text,
            place.as_deref().unwrap_or_default(),
            time.as_deref().unwrap_or_default(),
            state,
            if thread.outdated { say("Outdated") } else { "" },
            &*replies(thread),
        ]);
        let start: String = note.body.chars().take(500).collect();
        let tip = [state, &start]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let chosen = self.comments.list.selected == Some(Pick::Thread(thread.key()));
        let buttons = self.spot_buttons(&spot_of(thread), "comment-thread", chosen, cx);
        let row = row
            .group("comment-thread")
            .pl(px(20. + self.indent_of(1)))
            .says(spoken)
            .branch(1, None)
            .child(icon(glyph, 16., theme::tint(cx, key, usual, usual)))
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(relative(0.3))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(note.author.clone()),
            )
            .children(time.map(|time| dim(time, colors).flex_shrink_0()))
            .child(if thread.outdated {
                (dim("Outdated", colors).flex_shrink_0())
                    .px(px(4.))
                    .rounded(px(3.))
                    .bg(rgb(colors.hover))
                    .lined(colors.edge)
            } else {
                dim("·", colors)
            })
            .child(div().flex_1().min_w_0().truncate().child(preview))
            .children(lines.map(|lines| dim(lines, colors).flex_shrink_0()))
            .children(buttons);
        self.tip(row, (List::Comments, ix), tip, cx)
    }

    /// The menu of a conversation in the list.
    fn show_comment_menu(
        &mut self,
        key: Key,
        at: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.comments.list.selected = Some(Pick::Thread(key));
        w.focus(&self.comments.focus, cx);
        cx.notify();
        let Some(thread) = self.comments.thread(key) else {
            return;
        };
        let menu =
            RowMenu::new("CommentsViewThreadActions").with([("canReply", flag(thread.can_reply))]);
        let menu = self.menu_of(menu, Some(&spot_of(thread)), w, cx);
        menu_key::show("comment", menu, at, w, cx);
    }
}
