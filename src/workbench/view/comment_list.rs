//! The Comments view: every thread of the workspace, by file.
use super::*;
use crate::workbench::list_commands::List;
use comment_threads::{BY_PLACE, BY_TIME, COLLAPSE, EXPAND, RESOLVED, Row, UNRESOLVED};
use gpui::StyledText;
use host::review_comments::Thread;
use std::sync::LazyLock;

static OPEN: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ec0a}').unwrap());
static DONE: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ea6b}').unwrap());
static INDENT: LazyLock<Vec<u8>> = LazyLock::new(|| icons::codicon('\u{ebf9}').unwrap());

fn dim(text: impl Into<SharedString>, colors: theme::Palette) -> Div {
    div()
        .truncate()
        .text_size(px(12.))
        .text_color(rgb(colors.dim))
        .child(text.into())
}

impl Workbench {
    pub(super) fn comment_time(&self, stamp: Option<&str>) -> Option<String> {
        let time = stamp?.parse::<jiff::Timestamp>().ok()?.as_second();
        Some(
            if self.settings.get("comments.useRelativeTime", "") == false {
                blame::local_date(time)
            } else {
                blame::age(jiff::Timestamp::now().as_second(), time)
            },
        )
    }

    pub(super) fn comments_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let list = &self.comments.list;
        let count = list.rows.len();
        let mut body = col()
            .id("comments-panel")
            .size_full()
            .track_focus(&self.comments.focus);
        if list.total == 0 {
            return body
                .items_center()
                .justify_center()
                .text_color(rgb(colors.dim))
                .child("There are no comments in this workspace yet.");
        }
        body = body.child(self.comment_filters(cx));
        if count == 0 {
            return body.child(
                row()
                    .px(px(18.))
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .child("No comments match the filter.")
                    .child(
                        div()
                            .id("clear-comment-filters")
                            .text_color(rgb(colors.link))
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child("Clear Filters")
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
                    .child(Input::new(&comments.query).cleanable(true)),
            )
            .when(list.shown < list.total, |s| {
                s.child(dim(
                    format!("Showing {} of {}", list.shown, list.total),
                    colors,
                ))
            })
            .child(
                tool_button("comment-filters", "More Filters...", cx)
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
                    })),
            )
            .child(if list.any_open() {
                tool(COLLAPSE, icons::COLLAPSE, "Collapse All", cx)
            } else {
                tool(EXPAND, icons::expand_all(), "Expand All", cx)
            })
    }

    pub(super) fn comment_row(&self, ix: usize, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let colors = theme::palette(cx);
        let comments = &self.comments;
        let line = comments.list.rows.get(ix)?;
        let pick = line.pick();
        let selected = comments.list.selected.as_ref() == Some(&pick);
        let row = list_row(ix, selected, colors);
        let row = match line {
            Row::File { first, open, .. } => {
                self.comment_file((row, ix), comments.thread(*first)?, *open, cx)
            }
            Row::Thread(key) => self.comment_thread((row, ix), comments.thread(*key)?, cx),
            Row::Replies(key) => {
                let thread = comments.thread(*key)?;
                let last = thread.comments.last()?;
                let count = thread.comments.len() - 1;
                let noun = if count == 1 { "reply" } else { "replies" };
                row.pl(px(46.))
                    .child(icon(&INDENT, 14., colors.dim))
                    .child(dim(format!("{count} {noun}"), colors).flex_shrink_0())
                    .child(dim(format!("Last reply from {}", last.author), colors))
                    .children(
                        self.comment_time(last.timestamp.as_deref())
                            .map(|time| dim(format!("· {time}"), colors).flex_shrink_0()),
                    )
            }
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
        let name = comment_threads::file_name(thread);
        let path = thread.path.clone().unwrap_or_else(|| name.clone().into());
        let folder = (thread.path.as_deref())
            .map(|path| self.workspace.project.relative(path))
            .and_then(|path| Some(path.parent()?.to_string_lossy().into_owned()));
        let tip = match &thread.path {
            Some(path) => path.display().to_string(),
            None => thread.uri.clone(),
        };
        let glyph = if open {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        };
        let arrow = icon(glyph, 16., colors.text);
        let row = row
            .pl(px(8.))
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
        let start: String = note.body.chars().take(500).collect();
        let tip = [state, &start]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let row = row
            .pl(px(28.))
            .child(icon(glyph, 16., theme::tint(cx, key, usual, usual)))
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(relative(0.3))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(note.author.clone()),
            )
            .children(
                self.comment_time(note.timestamp.as_deref())
                    .map(|time| dim(time, colors).flex_shrink_0()),
            )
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
            .children(lines.map(|lines| dim(lines, colors).flex_shrink_0()));
        self.tip(row, (List::Comments, ix), tip, cx)
    }
}
