//! File and match checks alongside the same virtualized comparison used for
//! native diffs. Only the current file is materialized.
use super::*;
use crate::workbench::replacement::{Action, Review, Row};
use gpui::accesskit::Toggled;

fn toggled(count: usize, total: usize) -> Toggled {
    match count {
        0 => Toggled::False,
        _ if count == total => Toggled::True,
        _ => Toggled::Mixed,
    }
}

pub(super) fn check(count: usize, total: usize, colors: theme::Palette) -> Div {
    row()
        .size(px(15.))
        .flex_shrink_0()
        .justify_center()
        .border_1()
        .border_color(rgb(if count == 0 {
            colors.dim
        } else {
            colors.accent
        }))
        .rounded(px(2.))
        .bg(rgb(colors.input))
        .child(if count == 0 {
            ""
        } else if count == total {
            "✓"
        } else {
            "−"
        })
}

impl Workbench {
    /// "src/main.rs, 2 of 3 selected" or "let a = 1;, line 4, not selected"
    pub(in crate::workbench) fn replacement_words(&self, review: &Review, row: Row) -> String {
        let range = review.range(row);
        let hit = &self.search.matches[range.start];
        let checked = &review.checked[range.clone()];
        if row.hit.is_some() {
            let place = format!("line {}", hit.start.line + 1);
            let state = if checked[0] {
                "selected"
            } else {
                "not selected"
            };
            return roles::words([&*hit.text, &place, state]);
        }
        let path = self.workspace.project.relative(&hit.path);
        let count = checked.iter().filter(|&&on| on).count();
        roles::words([
            path.display().to_string(),
            format!("{count} of {} selected", range.len()),
        ])
    }

    pub(super) fn replacement_review(&self, review: &Review, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let (count, files) = review.counts();
        let generation = self.search.generation;
        let applying = self.search.applying;
        let can_apply = review.can_apply() && !applying;
        let current = &review.files[review.current()];
        let path = &self.search.matches[current.start].path;
        let path = self.workspace.project.relative(path).display().to_string();
        let actions = row()
            .px(px(14.))
            .h(px(40.))
            .flex_shrink_0()
            .gap(px(12.))
            .bg(rgb(colors.chrome))
            .border_b_1()
            .border_color(rgb(colors.border))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Replace in Files"),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_color(rgb(colors.dim))
                    .child(format!(
                        "{count} of {} selected in {files} {} · Edits stay unsaved",
                        self.search.matches.len(),
                        if files == 1 { "file" } else { "files" }
                    )),
            )
            .child(
                row()
                    .id("cancel-review")
                    .named(Role::Button, "Cancel")
                    .px(px(8.))
                    .h(px(26.))
                    .rounded(px(2.))
                    .cursor_pointer()
                    .hover(|s| s.hovered(colors))
                    .child("Cancel")
                    .on_click(
                        cx.listener(|app, _, w, cx| app.replacement_action(Action::Cancel, w, cx)),
                    ),
            )
            .child(
                button_base(
                    "apply-review",
                    if applying {
                        "Checking files…"
                    } else {
                        "Apply Selected"
                    },
                    cx,
                )
                .when_else(
                    can_apply,
                    |s| {
                        s.on_click(cx.listener(move |app, _, w, cx| {
                            if app.search.generation == generation {
                                app.replacement_action(Action::Apply, w, cx);
                            }
                        }))
                    },
                    |s| s.opacity(0.48).cursor_default(),
                ),
            );
        let all = if self.search.truncated {
            "Shown matches only (truncated)"
        } else {
            "All matches"
        };
        let sidebar = col()
            .id("replace-review")
            .rows("Replace in Files", review.rows.len())
            .w(relative(0.28))
            .min_w(px(235.))
            .max_w(px(440.))
            .bg(rgb(colors.sidebar))
            .border_r_1()
            .border_color(rgb(colors.border))
            .child(
                row()
                    .h(px(30.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .gap(px(8.))
                    .id("review-toggle-all")
                    .named(Role::CheckBox, all)
                    .aria_toggled(toggled(count, review.checked.len()))
                    .cursor_pointer()
                    .hover(|s| s.hovered(colors))
                    .child(check(count, review.checked.len(), colors))
                    .child(all)
                    .on_click(
                        cx.listener(|app, _, w, cx| app.replacement_action(Action::All, w, cx)),
                    ),
            )
            .child(
                uniform_list(
                    ("replace-review-list", generation as usize),
                    review.rows.len(),
                    cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|index| {
                                let review = app.search.review.as_ref()?;
                                let item = *review.rows.get(index)?;
                                let range = review.range(item);
                                let count =
                                    review.checked[range.clone()].iter().filter(|&&b| b).count();
                                let hit = &app.search.matches[range.start];
                                let active = review.cursor == index;
                                let mut line = row()
                                    .id(("review-row", index))
                                    .named(Role::TreeItem, app.replacement_words(review, item))
                                    .branch(usize::from(item.hit.is_some()), None)
                                    .aria_position_in_set(index)
                                    .aria_selected(active)
                                    .cursor_pointer()
                                    .w_full()
                                    .h(px(27.))
                                    .gap(px(7.))
                                    .pr(px(10.))
                                    .pl(px(if item.hit.is_none() { 12. } else { 30. }))
                                    .when_else(
                                        active,
                                        |s| s.chosen(colors),
                                        |s| s.hover(|s| s.hovered(colors)),
                                    )
                                    .child(
                                        row()
                                            .id(("review-check", index))
                                            .named(Role::CheckBox, "Include")
                                            .aria_toggled(toggled(count, range.len()))
                                            .h_full()
                                            .flex_shrink_0()
                                            .child(check(count, range.len(), colors))
                                            .on_click(cx.listener(move |app, _, w, cx| {
                                                cx.stop_propagation();
                                                if app.search.generation == generation {
                                                    app.replacement_action(
                                                        Action::Toggle(index),
                                                        w,
                                                        cx,
                                                    );
                                                }
                                            })),
                                    )
                                    .on_click(cx.listener(move |app, _, w, cx| {
                                        if app.search.generation == generation {
                                            app.replacement_action(Action::Focus(index), w, cx);
                                        }
                                    }));
                                if item.hit.is_none() {
                                    let relative = app
                                        .workspace
                                        .project
                                        .relative(&hit.path)
                                        .display()
                                        .to_string();
                                    line = line
                                        .child(app.file_icons.file(
                                            &hit.path,
                                            document::language(&hit.path),
                                            cx,
                                        ))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(relative.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_color(rgb(colors.dim))
                                                .child(format!("{count}/{}", range.len())),
                                        )
                                        .tooltip(move |w, cx| {
                                            Tooltip::new(relative.clone()).build(w, cx)
                                        })
                                        .tooltip_show_delay(tip_delay::delay());
                                } else {
                                    line = line
                                        .child(div().text_color(rgb(colors.dim)).child(format!(
                                            "{}:{}",
                                            hit.start.line + 1,
                                            hit.start.character + 1
                                        )))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .child(search::snippet(hit, cx)),
                                        );
                                }
                                Some(line)
                            })
                            .collect()
                    }),
                )
                .track_scroll(&review.scroll)
                .flex_1()
                .min_h_0(),
            );
        let preview = col().flex_1().min_w_0().min_h_0().overflow_hidden().child(
            row()
                .h(px(30.))
                .flex_shrink_0()
                .px(px(12.))
                .border_b_1()
                .border_color(rgb(colors.border))
                .child(div().truncate().child(path)),
        );
        let preview = if let Some(diff) = &review.diff {
            preview.child(diff.render(false, cx))
        } else {
            let text = review.error.clone().unwrap_or_else(|| {
                if review.checked[current.clone()].contains(&true) {
                    "Preparing preview…".into()
                } else {
                    "No matches selected in this file.".into()
                }
            });
            preview.child(
                div()
                    .p(px(18.))
                    .text_color(rgb(if review.error.is_some() {
                        theme::named(cx, "errorForeground", colors.editor)
                    } else {
                        colors.dim
                    }))
                    .child(text),
            )
        };
        let shortcut = if cfg!(target_os = "macos") {
            "⌘ Enter"
        } else {
            "Ctrl+Enter"
        };
        col().absolute().left_0().top_0().size_full().pt(px(35.)).occlude()
            .children(webview_cutout(cx))
            .child(col().flex_1().min_h_0().bg(rgb(colors.editor)).text_size(px(12.))
                .child(actions)
                .child(row().items_stretch().flex_1().min_h_0().overflow_hidden().child(sidebar).child(preview))
                .child(row().flex_shrink_0().h(px(28.)).px(px(12.)).bg(rgb(colors.chrome)).border_t_1().border_color(rgb(colors.border))
                    .text_color(rgb(colors.dim)).child(div().truncate().child(format!("↑ ↓ Move   ·   ← → File   ·   Space Toggle   ·   Alt+F5 Next change   ·   {shortcut} Apply selected   ·   Esc Cancel")))))
    }
}
