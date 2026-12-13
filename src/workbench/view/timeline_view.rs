use super::*;
use crate::workbench::timeline::Row;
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
    pub(super) fn timeline_view(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let state = &self.timeline;
        let title = state.label()?;
        let colors = theme::palette(cx);
        let arrow = if state.collapsed {
            self.product_icons
                .get("chevron-right", icons::CHEVRON_RIGHT)
        } else {
            self.product_icons.get("chevron-down", icons::CHEVRON_DOWN)
        };
        let pinned = state.pinned();
        let (pin, glyph, tip) = if pinned {
            ("pinned", icons::pinned(false), "Unpin Current Timeline")
        } else {
            ("pin", icons::pin(), "Pin Current Timeline")
        };
        let header = row()
            .h(px(25.))
            .flex_shrink_0()
            .pl(px(3.))
            .pr(px(6.))
            .gap(px(3.))
            .child(
                row()
                    .id("timeline-heading")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(3.))
                    .cursor_pointer()
                    .child(icon(arrow, 16., colors.sidebar_text))
                    .child(label("TIMELINE").flex_shrink_0())
                    .child(
                        div()
                            .ml(px(5.))
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .child(title),
                    )
                    .on_click(cx.listener(|app, _, w, cx| {
                        app.timeline.collapsed = !app.timeline.collapsed;
                        w.focus(&app.timeline.focus, cx);
                        cx.notify();
                    })),
            )
            .when_some(
                state.actions(None, self.side_width(Sidebar::Explorer)),
                |header, actions| header.child(self.timeline_buttons(&actions, None, cx)),
            )
            .child(tool(
                "timeline.toggleFollowActiveEditor",
                self.product_icons.get(pin, glyph),
                tip,
                cx,
            ))
            .child(tool(
                "timeline.refresh",
                self.product_icons.get("refresh", icons::REFRESH),
                "Refresh Timeline",
                cx,
            ));
        let count = state.rows.len();
        let mut section = col()
            .border_t_1()
            .border_color(rgb(colors.border))
            .flex_shrink_0()
            .max_h(relative(0.4))
            .overflow_hidden()
            .child(header);
        if !state.collapsed {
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
                    .h(px((count.min(8) * 22) as f32))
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
                        .child("Load More")
                        .text_color(rgb(colors.link))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(colors.hover)))
                        .on_click(cx.listener(|app, _, _, cx| app.refresh_timeline(true, cx)))
                } else if state.loading() {
                    status.child("Loading…")
                } else {
                    status.child("No timeline entries")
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
        let svg;
        let (title, detail, tooltip, glyph, clickable) = match entry {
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
                    &commit.author,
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
                .pl(px(12.))
                .text_size(px(12.))
                .text_color(rgb(colors.sidebar_text))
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
                    Row::Provider(item) => self.timeline_row_actions(row, item.key, selected, cx),
                    _ => row,
                })
                .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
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
