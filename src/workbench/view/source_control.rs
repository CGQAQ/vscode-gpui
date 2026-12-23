mod actions;
mod providers;
use super::*;
use crate::workbench::source_control::Change;
use gpui_kit::component::input::Textarea;

impl Workbench {
    pub(super) fn git_actions_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        use gpui_kit::component::native_menu::NativeMenu;
        let busy = self.git_update.is_some() || self.git_commit.running;
        tool_button("git.actions", "Git Actions", cx)
            .child(icon(icons::ELLIPSIS, 16., theme::palette(cx).text))
            .when(busy, |s| s.opacity(0.5))
            .on_click(cx.listener(move |app, _, w, cx| {
                if busy {
                    return;
                }
                let mut menu = NativeMenu::new();
                if let Some(views) = app.guests_menu(Builtin::Git) {
                    menu = menu.submenu("Views", views).separator();
                }
                if app.workspace.project.folders.len() > 1 {
                    menu = menu
                        .menu("Select Repository…", Box::new(Cmd("git.selectRepository")))
                        .separator();
                }
                menu.menu("Fetch…", Box::new(Cmd("git.fetch")))
                    .menu("Pull (Fast-Forward Only)…", Box::new(Cmd("git.pull")))
                    .menu("Push…", Box::new(Cmd("git.push")))
                    .separator()
                    .menu("Stash…", Box::new(Cmd("git.stash")))
                    .menu(
                        "Stash (Include Untracked)…",
                        Box::new(Cmd("git.stashIncludeUntracked")),
                    )
                    .menu("Apply Stash…", Box::new(Cmd("git.stashApply")))
                    .show(w.mouse_position(), w, cx);
            }))
    }

    pub(super) fn changes(&self, cx: &mut Context<Self>) -> Div {
        if !self.trust.trusted {
            return self.restricted_panel("Git", cx);
        }
        if self.workspace.project.is_empty() && self.scm.active.is_none() {
            let text = "Open a folder that contains a Git repository.";
            return self.no_folder("workbench.scm", text, cx);
        }
        if self.scm.entries.is_empty() {
            return self.git_changes(cx);
        }
        col()
            .flex_1()
            .min_h_0()
            .child(self.provider_picker(cx))
            .child(match self.scm.active {
                Some(handle) => self.provider_view(handle, cx),
                None => self.git_changes(cx),
            })
    }

    fn git_changes(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let empty = col()
            .flex_1()
            .min_h_0()
            .when(self.workspace.project.folders.len() > 1, |s| {
                let tip = format!("Select Repository — {}", self.git_root().display());
                s.child(
                    row()
                        .id("git.selectRepository")
                        .h(px(30.))
                        .mx(px(12.))
                        .mb(px(6.))
                        .px(px(6.))
                        .flex_shrink_0()
                        .gap(px(6.))
                        .rounded(px(3.))
                        .text_size(px(12.))
                        .bg(rgb(colors.input))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(colors.hover)))
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .child(icon(icons::SOURCE_CONTROL, 14., colors.sidebar_text))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(self.git_folder_name().to_owned()),
                        )
                        .child(icon(icons::CHEVRON_DOWN, 14., colors.sidebar_text))
                        .on_click(cx.listener(|app, _, w, cx| {
                            app.git_command("git.selectRepository", w, cx)
                        })),
                )
            })
            .when(!self.git.branch.is_empty(), |s| {
                s.child(self.commit_controls(cx))
            });
        if self.git.changes.is_empty() {
            if self.git.error.is_none() && self.git.branch.is_empty() {
                let own = [Item::fallback("No Git repository found.")];
                // Other providers have their own content.
                let view = self.scm.entries.is_empty().then_some("workbench.scm");
                return empty.children(self.empty_view(view.unwrap_or_default(), &own, cx));
            }
            let message = (self.git.error.clone()).unwrap_or_else(|| "No changes.".into());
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
        let grouped = self.git.grouped_changes().then(|| {
            self.git
                .changes
                .iter()
                .enumerate()
                .skip(staged)
                .filter_map(|(i, c)| self.git.visible_change(c).then_some(i))
                .collect::<Vec<_>>()
        });
        let working = grouped
            .as_ref()
            .map_or(self.git.changes.len() - staged, Vec::len);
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
                                grouped
                                    .as_ref()
                                    .map_or(staged + row_ix - 1, |indices| indices[row_ix - 1])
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

    fn commit_controls(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let running = self.git_commit.running;
        let enabled = !running
            && self.git_update.is_none()
            && self.git.changes.first().is_some_and(|c| c.staged)
            && !self.git.changes.iter().any(|c| c.conflict)
            && !self.git_commit.input.read(cx).value().trim().is_empty();
        col()
            .h(px(90.))
            .flex_shrink_0()
            .px(px(12.))
            .gap(px(6.))
            .child(
                div()
                    .h(px(48.))
                    .flex_shrink_0()
                    .capture_key_down(cx.listener(|app, e: &KeyDownEvent, w, cx| {
                        if e.keystroke.key == "enter"
                            && e.keystroke.modifiers == gpui::Modifiers::secondary_key(cx)
                            && !app.git_commit.input.read(cx).is_composing()
                        {
                            w.prevent_default();
                            cx.stop_propagation();
                            app.commit_staged(w, cx);
                        }
                    }))
                    .child(
                        self.commit_text(Textarea::new(&self.git_commit.input), cx)
                            .h(px(48.))
                            .readonly(running),
                    ),
            )
            .child(
                row()
                    .id("git.commitStaged")
                    .h(px(26.))
                    .justify_center()
                    .gap(px(5.))
                    .rounded(px(2.))
                    .text_size(px(12.))
                    .bg(rgb(colors.button))
                    .text_color(rgb(colors.button_text))
                    .child("✓")
                    .child(if running { "Committing…" } else { "Commit" })
                    .when(!enabled, |s| s.opacity(0.5))
                    .when(enabled, |s| {
                        s.cursor_pointer()
                            .hover(|s| s.bg(rgb(colors.button_hover)))
                            .on_click(cx.listener(|app, _, w, cx| app.commit_staged(w, cx)))
                    }),
            )
    }

    fn change_row(&self, ix: usize, change: &Change, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let path = &change.path;
        let current = matches!(self.tabs.get(self.active),Some(Tab::Diff(editor,_))
            if editor.git.as_ref().is_some_and(|(file,staged)|file==path && *staged==change.staged));
        let relative = path.strip_prefix(self.git_root()).unwrap_or(path);
        let dir = relative
            .parent()
            .map_or_else(String::new, |p| p.to_string_lossy().into_owned());
        let group = self.git.rename_for(change);
        let action = if group.is_some_and(|r| r.both()) {
            "Resolve Rename Conflict"
        } else if change.staged {
            "Unstage Changes"
        } else if change.conflict {
            "Open Merge Editor"
        } else {
            "Stage Changes"
        };
        let glyph = if change.conflict {
            icons::DIFF
        } else if change.staged {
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
        let tip = group.map_or_else(|| relative.to_string_lossy().into_owned(), |g| g.detail());
        let title = group.map_or_else(|| name(path), |g| g.label(self.git_root()));
        let status = group.map_or_else(
            || change.status.clone(),
            |g| if g.both() { "RR".into() } else { "RD".into() },
        );
        list_row(ix, current, colors)
            .group("change")
            .pl(px(21.))
            .child(self.file_icons.file(path, document::language(path), cx))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .overflow_hidden()
                    .id(("git-path", ix))
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .child(div().min_w_0().truncate().child(title))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .child(if group.is_none() { dir } else { String::new() }),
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
                        if self.git_update.is_some() || self.git_commit.running {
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
                label(status)
                    .flex_shrink_0()
                    .w(px(if group.is_some() { 20. } else { 15. }))
                    .text_color(rgb(status_color)),
            )
            .on_click(cx.listener(move |app, _, w, cx| app.compare_change(diff.clone(), w, cx)))
    }
}
