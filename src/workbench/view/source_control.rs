mod actions;
mod added;
mod artifacts;
mod commit;
pub(in crate::workbench) mod commit_card;
mod graph;
mod list;
mod message;
pub(in crate::workbench) mod pointing;
mod providers;
mod repositories;
mod submenus;
mod together;
use super::*;
use crate::workbench::list_commands::List;
use crate::workbench::locale::Textarea;
use crate::workbench::source_control::{Change, changes::Key, finding, staging, start};
use gpui::{AnimationExt as _, ClickEvent, rgba};
use gpui_kit::component::input::TextareaState;
use menus::MenuSpot;

pub(super) const LIST_TITLE: &str = "scm/repositories/title";

/// Repositories that are there, but do not open by themselves.
fn found_elsewhere(around: usize, foreign: usize, closed: usize) -> Vec<Item> {
    let mut all = vec![];
    if around > 0 {
        let text = if around == 1 {
            "A Git repository was found in the parent folders of the workspace or the open file(s)."
        } else {
            "Git repositories were found in the parent folders of the workspace or the open file(s)."
        };
        let more = "Use the git.openRepositoryInParentFolders setting to control whether Git repositories in parent folders of workspaces or open files are opened.";
        let lines = [(text, ""), ("Open Repository", finding::AROUND), (more, "")];
        all.push(Item::own("", 5., &lines));
    }
    if foreign > 0 {
        let text = if foreign == 1 {
            "The detected Git repository is potentially unsafe as the folder is owned by someone other than the current user."
        } else {
            "The detected Git repositories are potentially unsafe as the folders are owned by someone other than the current user."
        };
        let button = ("Manage Unsafe Repositories", finding::FOREIGN);
        all.push(Item::own("", 5., &[(text, ""), button]));
    }
    if closed > 0 {
        let (text, button) = if closed == 1 {
            (
                "A Git repository was found that was previously closed.",
                "Reopen Closed Repository",
            )
        } else {
            (
                "Git repositories were found that were previously closed.",
                "Reopen Closed Repositories",
            )
        };
        all.push(Item::own("", 5., &[(text, ""), (button, finding::REOPEN)]));
    }
    all
}

/// It says that something works, and not how long it takes.
fn moving_line(cx: &gpui::App) -> Div {
    let color = theme::ink(cx, "progressBar.background", 0x0e70c0ff, 0x0e70c0ff);
    let bar = div().absolute().h_full().bg(rgba(color));
    // As in VS Code: from one side to the other, and longer in the middle.
    let moves = gpui::Animation::new(std::time::Duration::from_secs(4)).repeat();
    let still = cx.reduce_motion();
    div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(px(2.))
        .overflow_hidden()
        .child(bar.with_animation("git-works", moves, move |bar, part| {
            if still {
                return bar.left_0().w_full();
            }
            let middle = 1. - (2. * part - 1.).abs();
            let width = 0.02 * (1. + 2. * middle);
            let center = 0.01 + 0.98 * part;
            bar.left(relative(center - width / 2.)).w(relative(width))
        }))
}

impl Workbench {
    /// The file from the top of its repository, and what it was before.
    fn change_tip(&self, change: &Change) -> String {
        let root = self.git_root();
        let inside = |path: &Path| {
            let path = path.strip_prefix(root).unwrap_or(path);
            path.to_string_lossy().into_owned()
        };
        let old = change.from.as_ref();
        match old.filter(|_| matches!(change.status.as_str(), "R" | "C")) {
            Some(old) => format!("{} → {}", inside(old), inside(&change.path)),
            None => inside(&change.path),
        }
    }

    pub(super) fn git_actions_button(&self, bar: &Bar, cx: &mut Context<Self>) -> Stateful<Div> {
        let git = self.scm.active.is_none() && self.git_enabled(self.git_root());
        let busy = git && (self.git_update.is_some() || self.git_commit.running);
        let bar = bar.clone();
        let more = tool_button("git.actions", "Views and More Actions…", cx)
            .child(icon(icons::ELLIPSIS, 16., theme::palette(cx).text))
            .when(busy, |s| s.opacity(0.5))
            .on_click(cx.listener(move |app, _, w, cx| {
                if busy {
                    return;
                }
                let mut menu = bar.above().submenu("View & Sort", app.view_and_sort());
                if let Some(views) = app.guests_menu(Builtin::Git) {
                    menu = menu.submenu("Views", views);
                }
                // The list has no title of its own here.
                let list = !app.view_locations.away(Inner::Repositories);
                let title = MenuSpot::new(LIST_TITLE, Some(0), json!({}));
                let add_title = |menu| match list {
                    true => app.spot_menu_whole(menu, &title),
                    false => menu,
                };
                if !git {
                    return app.open_menu("git", add_title(menu), w, cx);
                }
                menu = menu.separator();
                if app.repositories.all.len() > 1 {
                    menu = menu
                        .menu("Select Repository…", Box::new(Cmd("git.selectRepository")))
                        .separator();
                }
                if !app.repositories.finding.closed.is_empty() {
                    let reopen = Box::new(Cmd(finding::REOPEN));
                    menu = menu.menu("Reopen Closed Repositories…", reopen).separator();
                }
                menu = app.add_first_items(menu);
                menu = menu
                    .submenu("Commit", app.commit_menu())
                    .submenu("Changes", app.all_changes_menu());
                let menu = app.add_last_items(app.add_branch_menus(menu));
                let menu = app.add_to_repository(menu, "scm/title", app.git_root());
                app.open_menu("git", add_title(menu), w, cx);
            }));
        self.in_header(more, cx)
    }

    pub(super) fn changes(&self, cx: &mut Context<Self>) -> Div {
        if !self.trust.trusted {
            return self.restricted_panel("Git", cx);
        }
        let has_git = !self.repositories.all.is_empty();
        if self.workspace.project.is_empty() && !has_git && self.scm.active.is_none() {
            let own = self.repository_help();
            return (col().flex_1().min_h_0()).children(self.empty_view("workbench.scm", &own, cx));
        }
        let repos = self.repositories_here();
        col()
            .relative()
            .flex_1()
            .min_h_0()
            .when(self.git_shows_progress(), |s| s.child(moving_line(cx)))
            .when(!repos.is_empty(), |s| {
                s.child(self.repository_list(repos, cx))
            })
            .child(match self.scm.active {
                _ if self.changes.together.on => {
                    col().flex_1().min_h_0().child(self.change_list(cx))
                }
                Some(handle) => self.provider_view(handle, cx),
                None => self.git_changes(cx),
            })
            .when(self.shows_graph() && self.inner_shown(Inner::Graph), |s| {
                s.child(self.graph_section(cx))
            })
    }

    /// What to do without a repository.
    fn repository_help(&self) -> Vec<Item> {
        let project = &self.workspace.project;
        if !self.git_enabled(self.git_root()) {
            let text = "If you would like to use Git features, please enable Git in your settings.";
            let lines = [(text, ""), ("Open Settings", "settings")];
            return vec![Item::own("", 5., &lines)];
        }
        let finding = &self.repositories.finding;
        let (around, foreign, closed) = (
            finding.around.len(),
            finding.foreign.len(),
            finding.closed.len(),
        );
        if around + foreign + closed > 0 {
            return found_elsewhere(around, foreign, closed);
        }
        if project.is_empty() {
            let text = "In order to use Git features, you can open a folder containing a Git repository or clone from a URL.";
            let open = if project.file.is_some() {
                ("Add Folder", "addFolder")
            } else {
                ("Open Folder", "folder")
            };
            let clone = ("Clone Repository", "git.cloneRecursive");
            return vec![Item::own("", 5., &[(text, ""), open, clone])];
        }
        let text = if project.multi() {
            "The workspace currently open doesn't have any folders containing Git repositories. You can initialize a repository on a folder which will enable source control features powered by Git."
        } else {
            "The folder currently open doesn't have a Git repository. You can initialize a repository which will enable source control features powered by Git."
        };
        let init = ("Initialize Repository", start::INIT_HERE);
        vec![Item::own("", 5., &[(text, ""), init])]
    }

    fn git_changes(&self, cx: &mut Context<Self>) -> Div {
        let empty = col()
            .flex_1()
            .min_h_0()
            .when(!self.git.branch.is_empty(), |s| {
                s.children(self.commit_controls(cx))
            });
        if !self.lists_changes() {
            if self.git.error.is_none() && self.git.branch.is_empty() {
                let root = self.git_root();
                if self.git_folders.asked.as_deref() != Some(root) && self.git_enabled(root) {
                    // There may be one.
                    return empty;
                }
                let own = self.repository_help();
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
                    .child(gpui::text!(message)),
            );
        }
        empty.child(self.change_list(cx))
    }

    /// The field for a message. It grows with the text.
    fn message_box(
        &self,
        input: &Entity<TextareaState>,
        field: Option<usize>,
        readonly: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let button = self.message_button(field, cx);
        div()
            .relative()
            .flex_shrink_0()
            .key_context("ScmInput")
            .child(
                self.commit_text(Textarea::new(input), cx)
                    .field(theme::palette(cx))
                    .when(button.is_some(), |s| s.pr(px(42.)))
                    .readonly(readonly),
            )
            .children(button.map(|s| s.absolute().right(px(3.)).bottom(px(3.))))
    }

    pub(in crate::workbench) fn shows_commit_button(&self) -> bool {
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
        let status = match change.conflict {
            true => "!",
            false => &change.status,
        };
        let status_color = theme::git(cx, status, colors.sidebar).unwrap_or(colors.modified);
        let status = status.to_owned();
        let open = change.clone();
        // A click on the row does the other one of these.
        let compares = !self.git_setting_on("openDiffOnClick");
        let opens = self.git_setting_on("showInlineOpenFileAction");
        let bar = &self.row_bar(toolbars::rows::RESOURCE, cx);
        let tip = group.map_or_else(|| self.change_tip(change), |g| g.detail());
        let tip = self.tip_with_marks(tip, path);
        let title = group.map_or_else(|| name(path), |g| g.label(self.git_root()));
        let line = line.says(roles::words([&*title, &dir, changes::word(change)]));
        let folder = match group {
            None if !self.changes.is_tree() => &*dir,
            _ => "",
        };
        let [title, folder] = self.found_path(List::Changes, &title, folder, cx);
        line.group("change")
            .child(self.file_icons.file(path, document::language(path), cx))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .overflow_hidden()
                    .id(("git-path", ix))
                    .map(|s| self.tip(s, (List::Changes, ix), tip, cx))
                    .child(div().min_w_0().truncate().child(title))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .child(folder),
                    ),
            )
            .when(opens && (compares || change.status != "D"), |s| {
                let (tip, glyph, name, run) = if compares {
                    let run = staging::ROW_CHANGES;
                    ("Open Changes", icons::DIFF, "git.openChange", run)
                } else {
                    let run = staging::ROW_FILE;
                    ("Open File", icons::GO_TO_FILE, "git.openFile2", run)
                };
                let button = tool_button(("open-change", ix), tip, cx)
                    .size(px(20.))
                    .when(!shown, |s| {
                        s.invisible().group_hover("change", |s| s.visible())
                    })
                    .child(icon(glyph, 15., colors.text))
                    .on_click(self.here(cx, move |app, _: &ClickEvent, w, cx| {
                        cx.stop_propagation();
                        if compares {
                            app.compare_change(open.clone(), true, w, cx);
                        } else {
                            app.open_change(&open, w, cx);
                        }
                    }));
                let run = Some(Box::new(Cmd(run)) as Box<dyn gpui::Action>);
                s.children(self.on_row(bar, "open", (name, tip), run, button, cx))
            })
            .map(|s| match renamed {
                true => s.child(self.rename_button(ix, change, shown, cx)),
                false => self.act_buttons(s, bar, (ix, key), shown, cx),
            })
            .children(self.added_buttons(bar, (ix, key), shown, cx))
            .map(|s| self.mark_file(s, path, (In::Changes, false), cx))
            .child(
                label(status)
                    .flex_shrink_0()
                    .w(px(15.))
                    .text_color(rgb(status_color)),
            )
    }
}
