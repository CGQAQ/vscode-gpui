use super::*;
use crate::workbench::source_control::Change;

impl Workbench {
    pub(super) fn changes(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let empty = col().flex_1().min_h_0();
        if self.git.changes.is_empty() {
            let message = self.git.error.clone().unwrap_or_else(|| {
                if self.git.branch.is_empty() {
                    "No Git repository found.".into()
                } else {
                    "No changes.".into()
                }
            });
            return empty.child(
                div()
                    .px(px(15.))
                    .py(px(6.))
                    .text_size(px(12.))
                    .child(message),
            );
        }
        // Both sections share a single virtualized scroll surface.
        let staged = self.git.changes.partition_point(|c| c.staged);
        let working = self.git.changes.len() - staged;
        let first = usize::from(staged > 0) + if self.git_collapsed[0] { 0 } else { staged };
        let second = usize::from(working > 0) + if self.git_collapsed[1] { 0 } else { working };
        empty.child(
            uniform_list(
                "changes",
                first + second,
                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|ix| {
                            let section = usize::from(ix >= first);
                            let row_ix = if section == 0 { ix } else { ix - first };
                            if row_ix == 0 {
                                let heading = if section == 0 {
                                    "STAGED CHANGES"
                                } else {
                                    "CHANGES"
                                };
                                let count = if section == 0 { staged } else { working };
                                let chevron = if app.git_collapsed[section] {
                                    icons::CHEVRON_RIGHT
                                } else {
                                    icons::CHEVRON_DOWN
                                };
                                return row()
                                    .id(("git-section", section))
                                    .h(px(22.))
                                    .px(px(4.))
                                    .gap(px(4.))
                                    .cursor_pointer()
                                    .child(icon(chevron, 16., colors.sidebar_text))
                                    .child(label(heading))
                                    .child(spacer())
                                    .child(count_badge(count as u64, colors))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.git_collapsed[section] = !app.git_collapsed[section];
                                        cx.notify();
                                    }));
                            }
                            let index = if section == 0 {
                                row_ix - 1
                            } else {
                                staged + row_ix - 1
                            };
                            app.change_row(ix, &app.git.changes[index], cx)
                        })
                        .collect()
                }),
            )
            .flex_1()
            .min_h_0(),
        )
    }

    fn change_row(&self, ix: usize, change: &Change, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let path = &change.path;
        let current = matches!(self.tabs.get(self.active),Some(Tab::Diff(editor,_))
            if editor.git.as_ref().is_some_and(|(file,staged)|file==path && *staged==change.staged));
        let relative = path.strip_prefix(&self.workspace.root).unwrap_or(path);
        let dir = relative
            .parent()
            .map_or_else(String::new, |p| p.to_string_lossy().into_owned());
        let action = if change.staged {
            "Unstage Changes"
        } else if change.conflict {
            "Stage Resolution…"
        } else {
            "Stage Changes"
        };
        let glyph = if change.staged {
            icons::DASH
        } else {
            icons::ADD
        };
        let status_color = match change.status.as_str() {
            "A" | "U" => colors.added,
            "D" => 0xef7777,
            _ if change.conflict => 0xef7777,
            _ => colors.modified,
        };
        let busy = self.git_update.as_ref() == Some(path);
        let diff = change.clone();
        let open = change.clone();
        let stage = change.clone();
        let tip = relative.to_string_lossy().into_owned();
        list_row(ix, current, colors)
            .group("change")
            .pl(px(21.))
            .child(file_icon(path))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .overflow_hidden()
                    .id(("git-path", ix))
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .child(div().min_w_0().truncate().child(name(path)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .child(dir),
                    ),
            )
            .when(change.status != "D" || change.staged, |s| {
                s.child(
                    tool_button(("open-change", ix), "Open File", cx)
                        .size(px(20.))
                        .invisible()
                        .group_hover("change", |s| s.visible())
                        .child(icon(icons::GO_TO_FILE, 15., colors.text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.open_change(&open, w, cx);
                        })),
                )
            })
            .child(
                tool_button(("index", ix), action, cx)
                    .size(px(20.))
                    .child(icon(
                        if busy { icons::ELLIPSIS } else { glyph },
                        16.,
                        if self.git_update.is_some() {
                            colors.dim
                        } else {
                            colors.text
                        },
                    ))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.update_index(stage.clone(), w, cx);
                    })),
            )
            .child(
                label(change.status.clone())
                    .flex_shrink_0()
                    .w(px(15.))
                    .text_color(rgb(status_color)),
            )
            .on_click(cx.listener(move |app, _, w, cx| app.compare_change(diff.clone(), w, cx)))
    }
}
