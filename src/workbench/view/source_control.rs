mod actions;
mod commit;
mod graph;
mod list;
mod providers;
mod repositories;
use super::*;
use crate::workbench::source_control::{Change, changes::Key};
use gpui_kit::component::input::{Textarea, TextareaState};

impl Workbench {
    pub(super) fn git_actions_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        use gpui_kit::component::native_menu::NativeMenu;
        let git = self.scm.active.is_none();
        let busy = git && (self.git_update.is_some() || self.git_commit.running);
        tool_button("git.actions", "Views and More Actions…", cx)
            .child(icon(icons::ELLIPSIS, 16., theme::palette(cx).text))
            .when(busy, |s| s.opacity(0.5))
            .on_click(cx.listener(move |app, _, w, cx| {
                if busy {
                    return;
                }
                let mut menu = NativeMenu::new().submenu("View & Sort", app.view_and_sort());
                if let Some(views) = app.guests_menu(Builtin::Git) {
                    menu = menu.submenu("Views", views);
                }
                if !git {
                    return menu.show(w.mouse_position(), w, cx);
                }
                menu = menu.separator();
                if app.workspace.project.folders.len() > 1 {
                    menu = menu
                        .menu("Select Repository…", Box::new(Cmd("git.selectRepository")))
                        .separator();
                }
                menu = menu
                    .submenu("Commit", app.commit_menu())
                    .submenu("Changes", app.all_changes_menu())
                    .separator();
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
        let repos = self.listed_repositories();
        col()
            .flex_1()
            .min_h_0()
            .when(!repos.is_empty(), |s| {
                s.child(self.repository_list(repos, cx))
            })
            .child(match self.scm.active {
                Some(handle) => self.provider_view(handle, cx),
                None => self.git_changes(cx),
            })
            .when(self.shows_graph(), |s| s.child(self.graph_section(cx)))
    }

    fn git_changes(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        // The list of repositories does the same.
        let choose =
            self.workspace.project.folders.len() > 1 && self.listed_repositories().is_empty();
        let empty = col()
            .flex_1()
            .min_h_0()
            .when(choose, |s| {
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
                s.children(self.commit_controls(cx))
            });
        if !self.lists_changes() {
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
        empty.child(self.change_list(cx))
    }

    /// The field for a message. It grows with the text.
    fn message_box(&self, input: &Entity<TextareaState>, readonly: bool, cx: &gpui::App) -> Div {
        div().flex_shrink_0().key_context("ScmInput").child(
            self.commit_text(Textarea::new(input), cx)
                .readonly(readonly),
        )
    }

    pub(super) fn shows_commit_button(&self) -> bool {
        self.settings.get("scm.showActionButton", "") != false
    }

    fn change_row(
        &self,
        ix: usize,
        line: Stateful<Div>,
        change: &Change,
        key: &Key,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let path = &change.path;
        let shown = self.shows_actions(Some(key));
        let relative = path.strip_prefix(self.git_root()).unwrap_or(path);
        let dir = relative
            .parent()
            .map_or_else(String::new, |p| p.to_string_lossy().into_owned());
        let group = self.git.rename_for(change);
        let renamed = group.is_some_and(|rename| rename.both());
        let status_color = match change.status.as_str() {
            "A" | "U" => colors.added,
            "D" => 0xef7777,
            _ if change.conflict => 0xef7777,
            _ => colors.modified,
        };
        let open = change.clone();
        // A click on the row does the other one of these.
        let compares = !self.git_setting_on("openDiffOnClick");
        let opens = !compares && self.git_setting_on("showInlineOpenFileAction");
        let tip = group.map_or_else(|| relative.to_string_lossy().into_owned(), |g| g.detail());
        let title = group.map_or_else(|| name(path), |g| g.label(self.git_root()));
        let status = group.map_or_else(
            || change.status.clone(),
            |g| if g.both() { "RR".into() } else { "RD".into() },
        );
        line.group("change")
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
                            .when(group.is_none() && !self.changes.is_tree(), |s| s.child(dir)),
                    ),
            )
            .when(compares || opens && change.status != "D", |s| {
                let (tip, glyph) = if compares {
                    ("Open Changes", icons::DIFF)
                } else {
                    ("Open File", icons::GO_TO_FILE)
                };
                s.child(
                    tool_button(("open-change", ix), tip, cx)
                        .size(px(20.))
                        .when(!shown, |s| {
                            s.invisible().group_hover("change", |s| s.visible())
                        })
                        .child(icon(glyph, 15., colors.text))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            if compares {
                                app.compare_change(open.clone(), true, w, cx);
                            } else {
                                app.open_change(&open, w, cx);
                            }
                        })),
                )
            })
            .map(|s| match renamed {
                true => s.child(self.rename_button(ix, change, shown, cx)),
                false => self.act_buttons(s, ix, key, shown, cx),
            })
            .child(
                label(status)
                    .flex_shrink_0()
                    .w(px(if group.is_some() { 20. } else { 15. }))
                    .text_color(rgb(status_color)),
            )
    }
}
