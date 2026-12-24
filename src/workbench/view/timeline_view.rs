use super::*;
use crate::workbench::list_commands::List;
use crate::workbench::{explorer::sections::Section, timeline::Row};
use std::time::{SystemTime, UNIX_EPOCH};

fn age(now: i64, timestamp: i64) -> String {
    let seconds = now.saturating_sub(timestamp).max(0) / 1000;
    match seconds {
        0..60 => "now".into(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        86400..604800 => format!("{}d", seconds / 86400),
        604800..2592000 => format!("{}w", seconds / 604800),
        2592000..31536000 => format!("{}mo", seconds / 2592000),
        _ => format!("{}y", seconds / 31536000),
    }
}

impl Workbench {
    /// The box for another name, in place of the row.
    fn local_name(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let glyph = icons::drawn(local_history::GLYPH);
        let glyph = self.product_icons.get("circle-outline", glyph);
        list_row(index, true, colors)
            .says("New name")
            .pl(px(12.))
            .child(icon(glyph, 15., colors.dim))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(22.))
                    .ml(px(-4.))
                    .px(px(3.))
                    .overflow_hidden()
                    .bg(rgb(colors.editor))
                    .border_1()
                    .border_color(rgb(colors.accent))
                    .child(
                        Input::new(&self.local_history.input)
                            .aria_label("Name of the Entry")
                            .appearance(false)
                            .bordered(false)
                            .size_full()
                            .px_0()
                            .text_size(px(12.)),
                    ),
            )
    }

    pub(super) fn timeline_view(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let state = &self.timeline;
        let section = Section::Timeline;
        if !self.sections.shown(section) {
            return None;
        }
        let open = self.sections.open(section);
        let colors = theme::palette(cx);
        let pinned = state.pinned();
        let (pin, glyph, tip) = if pinned {
            ("pinned", icons::pinned(false), "Unpin Current Timeline")
        } else {
            ("pin", icons::pin(), "Pin Current Timeline")
        };
        let count = state.rows.len();
        let height = self.section_height(section, count);
        let header = self
            .section_header(section, state.label(), &state.focus, Some(height), cx)
            .when_some(
                state
                    .actions(None, self.side_width(Sidebar::Explorer))
                    .filter(|_| self.section_tools(section)),
                |header, actions| header.child(self.timeline_buttons(&actions, None, cx)),
            )
            .when(self.section_tools(section), |s| {
                s.child(self.head_tool(
                    "timeline.toggleFollowActiveEditor",
                    self.product_icons.get(pin, glyph),
                    tip,
                    cx,
                ))
                .child(self.head_tool(
                    "timeline.refresh",
                    self.product_icons.get("refresh", icons::REFRESH),
                    "Refresh Timeline",
                    cx,
                ))
                .children(self.timeline_overflow(cx))
            });
        let fill = self.section_fills(section);
        let mut section = self.section_box(section, cx).child(header);
        if open {
            if count > 0 {
                section = section.child(
                    uniform_list(
                        ("history", state.version),
                        count,
                        cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                            let now = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_millis() as i64;
                            range.filter_map(|i| app.timeline_row(i, now, cx)).collect()
                        }),
                    )
                    .map(|s| if fill { s.flex_1() } else { s.h(px(height)) })
                    .min_h_0()
                    .track_scroll(&state.scroll),
                );
            }
            if state.loading() || state.more() || count == 0 {
                let status = row()
                    .id("timeline-more")
                    .flex_shrink_0()
                    .px(px(22.))
                    .h(px(23.))
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim));
                section = section.child(if state.more() {
                    status
                        .named(Role::Link, "Load More")
                        .child("Load More")
                        .text_color(rgb(colors.link))
                        .cursor_pointer()
                        .hover(|s| s.hovered(colors))
                        .on_click(cx.listener(|app, _, _, cx| app.refresh_timeline(true, cx)))
                } else if state.loading() {
                    status.child("Loading…")
                } else if state.label().is_none() {
                    status.child("The active editor cannot provide timeline information.")
                } else {
                    let local = self.history_available(local_history::CREATE);
                    let text = div().flex_1().min_w_0().whitespace_normal();
                    status
                        .h_auto()
                        .py(px(3.))
                        .child(text.child(if local && !state.workspace() {
                            "Local History will track recent changes as you save them unless the file has been excluded or is too large."
                        } else {
                            "No timeline information was provided."
                        }))
                });
            }
        }
        #[cfg(feature = "smoke")]
        let section = section.on_children_prepainted(cx.processor(|app, bounds, _, _| {
            app.timeline.bounds = bounds;
        }));
        Some(
            section
                .id("timeline")
                .on_hover(cx.listener(|app, hovered, _, cx| {
                    app.sections.point(Section::Timeline, *hovered);
                    cx.notify();
                }))
                .rows("Timeline", state.rows.len())
                .track_focus(&state.focus)
                .on_key_down(cx.listener(Self::timeline_key)),
        )
    }

    fn timeline_row(
        &self,
        index: usize,
        now: i64,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let state = &self.timeline;
        let entry = state.rows.get(index)?;
        let colors = theme::palette(cx);
        if let Row::Local(entry) = entry
            && self
                .local_history
                .edit
                .as_ref()
                .is_some_and(|edit| edit.same(entry))
        {
            return Some(self.local_name(index, cx));
        }
        let svg;
        let label;
        let none = String::new();
        let shows_author = *self.settings.get("git.timeline.showAuthor", "") != false;
        let (title, detail, tooltip, glyph, clickable) = match entry {
            Row::Local(entry) => {
                label = entry.label().to_owned();
                (
                    &label,
                    &none,
                    entry.tooltip(),
                    self.product_icons
                        .get("circle-outline", icons::drawn(local_history::GLYPH)),
                    true,
                )
            }
            Row::Open(open) => {
                label = open.title().to_owned();
                let glyph = match open.change.staged {
                    true => self.product_icons.get("git-commit", icons::git_commit()),
                    false => self
                        .product_icons
                        .get("circle-outline", icons::drawn(local_history::GLYPH)),
                };
                let what = crate::workbench::source_control::changes::word(&open.change);
                (&label, &none, format!("You • {what}"), glyph, true)
            }
            Row::Commit(commit) => {
                let tip = format!(
                    "{} • {} • {} • {} • Git {}",
                    commit.subject,
                    commit.description(),
                    commit.author,
                    commit.date,
                    &commit.hash[..8]
                );
                (
                    &commit.subject,
                    if shows_author { &commit.author } else { &none },
                    tip,
                    self.product_icons.get("git-commit", icons::git_commit()),
                    true,
                )
            }
            Row::Provider(item) => {
                svg = item.icon.and_then(icons::codicon);
                let glyph = self.product_icons.get(
                    item.icon_id.as_deref().unwrap_or("history"),
                    svg.as_deref().unwrap_or(icons::HISTORY),
                );
                (
                    &item.label,
                    &item.description,
                    item.tooltip.clone(),
                    glyph,
                    item.action.is_some(),
                )
            }
        };
        let version = state.version;
        let selected = state.selection.contains(index);
        Some(
            list_row(index, selected, colors)
                .says(roles::words([
                    title.as_str(),
                    detail,
                    &age(now, entry.timestamp()),
                ]))
                .follows(state.selection.focus == Some(index), self)
                .pl(px(12.))
                .text_size(px(12.))
                .text_color(rgb(colors.row_text(selected, colors.sidebar_text)))
                .when(!clickable, |s| s.cursor_default())
                .child(icon(glyph, 15., colors.dim))
                .child(div().min_w_0().flex_1().truncate().child(title.clone()))
                .when(
                    !detail.is_empty() && self.side_width(Sidebar::Explorer) >= 285.,
                    |r| {
                        r.child(
                            div()
                                .max_w(relative(0.28))
                                .truncate()
                                .text_size(px(11.))
                                .text_color(rgb(colors.dim))
                                .child(detail.clone()),
                        )
                    },
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child(age(now, entry.timestamp())),
                )
                .map(|row| match entry {
                    Row::Provider(item) => {
                        self.timeline_row_actions(row, index, item.key, selected, cx)
                    }
                    Row::Commit(_) => {
                        let row = self.timeline_row_menu(row, index, cx);
                        self.timeline_commit_button(row, index, selected, cx)
                    }
                    Row::Open(_) | Row::Local(_) => self.timeline_row_menu(row, index, cx),
                })
                .map(|s| self.tip(s, (List::Timeline, index), tooltip, cx))
                .on_click(cx.listener(move |app, event, w, cx| {
                    app.click_timeline_row(version, index, event, w, cx)
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_age_handles_clock_skew_and_date_boundaries() {
        assert_eq!(age(100, 101), "now");
        assert_eq!(age(60_000, 0), "1m");
        assert_eq!(age(5_400_000, 0), "1h");
        assert_eq!(age(86_400_000, 0), "1d");
        assert_eq!(age(31_536_000_000, 0), "1y");
    }
}
