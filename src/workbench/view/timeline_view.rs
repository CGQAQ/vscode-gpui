use super::*;
use crate::workbench::list_commands::List;
use crate::workbench::{explorer::sections::Section, timeline::Row};
use std::time::{SystemTime, UNIX_EPOCH};

fn age(now: i64, timestamp: i64, full: bool) -> String {
    let seconds = (now.saturating_sub(timestamp) + 500).div_euclid(1000);
    ages::from_now(seconds, 0, false, full)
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
        if !self.inner_shown(section.into()) {
            return None;
        }
        let height = self.section_height(section, state.rows.len());
        let tools = self.section_tools(section);
        let header = self
            .section_header(section, state.label(), &state.focus, Some(height), cx)
            .when(tools, |s| {
                s.child(self.section_toolbar(Inner::Timeline, cx))
            });
        let parts = match self.sections.open(section) {
            true => self.timeline_rows((!self.section_fills(section)).then_some(height), cx),
            false => [None, None, None],
        };
        let list = col()
            .min_h_0()
            .when(self.section_fills(section), |s| s.flex_1())
            .children(parts.into_iter().flatten());
        #[cfg(feature = "smoke")]
        let list = list.on_children_prepainted(cx.processor(|app, bounds, _, _| {
            app.timeline.bounds = bounds;
        }));
        // Also there while it is closed, so that it keeps the keyboard.
        let list = list
            .id("timeline")
            .rows("Timeline", state.rows.len())
            .track_focus(&state.focus)
            .on_key_down(cx.listener(Self::timeline_key));
        let section = self.section_box(section, cx).child(header).child(list);
        #[cfg(feature = "smoke")]
        let section = section.on_children_prepainted(cx.processor(
            |app, bounds: Vec<gpui::Bounds<gpui::Pixels>>, _, _| {
                app.timeline.bounds.insert(0, bounds[0]);
            },
        ));
        Some(
            section
                .id("timeline-section")
                .on_hover(cx.listener(|app, hovered, _, cx| {
                    app.sections.point(Section::Timeline, *hovered);
                    cx.notify();
                })),
        )
    }

    pub(super) fn timeline_tools(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let (pin, glyph, tip) = if self.timeline.pinned() {
            ("pinned", icons::pinned(false), "Unpin Current Timeline")
        } else {
            ("pin", icons::pin(), "Pin Current Timeline")
        };
        let (follow, refresh) = ("timeline.toggleFollowActiveEditor", "timeline.refresh");
        let icons = &self.product_icons;
        let redo = icons.get("refresh", icons::REFRESH);
        let actions = self.timeline.actions(None, self.timeline_width());
        let bar = self.toolbar(toolbars::TIMELINE, cx);
        let own = actions.map(|own| self.timeline_buttons(&own, None, Some(&bar), cx));
        let pin = self.head_tool(&bar, follow, icons.get(pin, glyph), tip, cx);
        let refresh = self.head_tool(&bar, refresh, redo, "Refresh", cx);
        let filter = self.timeline_filter_button(&bar, cx);
        let more = self.timeline_overflow(&bar, cx);
        (own.into_iter().map(IntoElement::into_any_element))
            .chain(
                [pin, refresh, filter, more]
                    .into_iter()
                    .flatten()
                    .map(|s| s.into_any_element()),
            )
            .collect()
    }

    /// The field of a search, the rows, and a line below them. Without a height
    /// they fill the room.
    pub(super) fn timeline_rows(
        &self,
        height: Option<f32>,
        cx: &mut Context<Self>,
    ) -> [Option<gpui::AnyElement>; 3] {
        let state = &self.timeline;
        let field = self.search_field(List::Timeline, cx);
        let field = field.map(IntoElement::into_any_element);
        let colors = theme::palette(cx);
        let count = state.rows.len();
        let list = (count > 0).then(|| {
            uniform_list(
                ("history", state.version),
                count,
                cx.processor(move |app, range: std::ops::Range<usize>, w, cx| {
                    if range.end == count {
                        cx.defer_here(w, |app, _, cx| app.timeline_end_shown(cx));
                    }
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as i64;
                    range.filter_map(|i| app.timeline_row(i, now, cx)).collect()
                }),
            )
            .map(|s| match height {
                Some(height) => s.h(px(height)),
                None => s.flex_1(),
            })
            .min_h_0()
            .track_scroll(&state.scroll)
            .with_decoration(self.bars(&state.scroll))
            .into_any_element()
        });
        let searched = field.is_some() || count > 0;
        if !state.loading() && !state.more() && searched {
            return [field, list, None];
        }
        let status = row()
            .id("timeline-more")
            .flex_shrink_0()
            .px(px(22.))
            .h(px(23.))
            .text_size(px(12.))
            .text_color(rgb(colors.dim));
        let status = if state.more() {
            status
                .named(Role::Link, "Load more")
                .child(say("Load more"))
                .text_color(rgb(colors.link))
                .cursor_pointer()
                .hover(|s| s.hovered(colors))
                .on_click(cx.listener(|app, _, _, cx| app.refresh_timeline(true, cx)))
                .map(|s| self.whole_line("timeline-more".into(), s, cx))
        } else if searched {
            status.child(say("Loading..."))
        } else {
            let text = div().flex_1().min_w_0().whitespace_normal();
            status
                .h_auto()
                .py(px(3.))
                .child(text.child(self.timeline_message()))
        };
        [field, list, Some(status.into_any_element())]
    }

    pub(super) fn timeline_width(&self) -> f32 {
        self.inner_width(Inner::Timeline)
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
        let at = selected && state.selection.focus == Some(index);
        let bar = self.row_buttons("timeline", at.then_some(&state.focus), &(title, &tooltip));
        let when = age(now, entry.timestamp(), false);
        // Rows with the same age say it once, and again with the mouse.
        let above = index.checked_sub(1).and_then(|above| state.rows.get(above));
        let same = above.is_some_and(|above| age(now, above.timestamp(), false) == when);
        let line = list_row(index, selected, colors)
            .group("timeline-line")
            .says(roles::words([
                title.as_str(),
                detail,
                &age(now, entry.timestamp(), true),
            ]))
            .follows(state.selection.focus == Some(index), self)
            .pl(px(12.))
            .text_size(px(12.))
            .text_color(rgb(colors.row_text(selected, colors.sidebar_text)))
            .when(!clickable, |s| s.cursor_default())
            .child(icon(glyph, 15., colors.dim))
            .child((div().min_w_0().flex_1().truncate()).child(self.found_text(
                List::Timeline,
                title,
                cx,
            )))
            .when(!detail.is_empty() && self.timeline_width() >= 285., |r| {
                r.child(
                    div()
                        .max_w(relative(0.28))
                        .truncate()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child(detail.clone()),
                )
            })
            .map(|s| match entry {
                Row::Provider(host::TimelineItem {
                    resource: Some(path),
                    ..
                }) => self.mark_file(s, path, (In::Explorer, at), cx),
                _ => s,
            })
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .when(same && !selected, |s| {
                        s.invisible().group_hover("timeline-line", |s| s.visible())
                    })
                    .child(when),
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
            });
        Some(
            bar.close(line, cx)
                .map(|s| match entry {
                    Row::Commit(commit) => {
                        let s = self.hover_tip(s, (List::Timeline, index), tooltip.into(), cx);
                        let spot = ("timeline", commit.hash.clone().into());
                        self.card_beside(s, spot, move |app| app.timeline_subject(index), cx)
                    }
                    _ => self.tip(s, (List::Timeline, index), tooltip, cx),
                })
                .map(|s| {
                    clicks::both(s, cx, move |app, event, w, cx| {
                        app.click_timeline_row(version, index, event, w, cx)
                    })
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_ages_are_those_of_vs_code() {
        assert_eq!(age(100, 101, false), "now");
        assert_eq!(age(34_600, 0, true), "35 seconds");
        assert_eq!(age(60_000, 0, false), "1 min");
        assert_eq!(age(5_400_000, 0, false), "2 hrs");
        assert_eq!(age(0, 86_400_000, true), "in 1 day");
    }
}
