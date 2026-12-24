//! The list of repositories above the changes.
use super::*;
use crate::workbench::locale::NativeMenu;
use crate::workbench::source_control::{
    finding,
    repositories::{self, Id, Kind, Repo},
};
use menus::ScmTarget;

const ROW: f32 = 22.;

impl Workbench {
    /// With one repository, its changes need no list above them.
    pub(super) fn listed_repositories(&self) -> Vec<Repo> {
        let repos = self.all_repositories();
        let always = self.settings.get("scm.alwaysShowRepositories", "") == true;
        if repos.len() > 1 || always || !self.scm.entries.is_empty() {
            repos
        } else {
            vec![]
        }
    }

    pub(super) fn repository_list(&self, repos: Vec<Repo>, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let number = |key| self.settings.get(key, "").as_f64();
        let most = match number("scm.repositories.visible") {
            Some(0.) => repos.len(),
            most => most.map_or(10, |most| most as usize),
        };
        let badge = self.settings.get("scm.providerCountBadge", "");
        let least = match badge.as_str() {
            Some("visible") => 0,
            Some("auto") => 1,
            _ => u64::MAX,
        };
        let mut list = col()
            .id("repositories")
            .rows("Repositories", repos.len())
            .key_context("ScmRepositories")
            .track_focus(&self.repositories.focus)
            .track_scroll(&self.repositories.scroll)
            .max_h(px(ROW * most as f32))
            .overflow_y_scroll();
        for (ix, repo) in repos.into_iter().enumerate() {
            list = list.child(self.repository_row(ix, repo, least, cx));
        }
        col()
            .min_h_0()
            .mb(px(6.))
            .pb(px(5.))
            .border_b_1()
            .border_color(rgb(colors.border))
            .child(list)
    }

    fn repository_row(
        &self,
        ix: usize,
        repo: Repo,
        least: u64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let shown = self.shown_repository() == Some(repo.id);
        let at = self.repositories.focused && self.repositories.at == Some(repo.id);
        let picture = |(name, ch)| self.product_icons.get(name, icons::drawn(ch));
        let glyph = match repo.kind {
            _ if shown && self.repositories.pinned => {
                self.product_icons.get("pinned", icons::pin())
            }
            Kind::Repository if shown => picture(("repo-selected", '\u{ec69}')),
            kind => picture(kind.glyph()),
        };
        let provider = match repo.id {
            Id::Provider(handle) => Some(ScmTarget {
                handle,
                group: None,
                resource: None,
                menu: 0,
            }),
            Id::Git(_) => None,
        };
        let known = match repo.id {
            Id::Git(id) => self.repositories.get(id),
            Id::Provider(_) => None,
        };
        let items = known.and_then(|known| self.repository_items(known));
        let (id, tip) = (repo.id, repo.title());
        let count = roles::counted(repo.count as usize, "change");
        list_row(ix, shown, colors)
            .says(roles::words([&*repo.name, &repo.note, &count]))
            .follows(at, self)
            .flex_shrink_0()
            .pl(px(if repo.inside { 28. } else { 12. }))
            .text_size(px(13.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(at, |s| s.border_color(rgb(colors.accent)))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .child(icon(glyph, 14., colors.sidebar_text))
            .child(div().min_w_0().truncate().child(repo.name.clone()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .child(repo.note.clone()),
            )
            .when_some(provider, |s, target| {
                self.scm_row_actions(s, target, true, cx)
            })
            .when_some(items, |s, ((sign, branch), sync)| {
                let tip = format!("{branch}, Checkout Branch/Tag...");
                let branch = self.repository_button(ix, id, Some("git.checkout"), tip, cx, |s| {
                    s.max_w(px(150.))
                        .child(icon(picture(sign), 14., colors.sidebar_text))
                        .child(div().min_w_0().truncate().child(branch))
                });
                s.child(branch).children(sync.map(|sync| {
                    let command = sync.command;
                    self.repository_button(ix, id, command, sync.tip, cx, |s| {
                        s.child(icon(picture(sync.sign), 14., colors.sidebar_text))
                            .when(!sync.text.is_empty(), |s| s.child(sync.text))
                    })
                }))
            })
            .when(repo.count >= least, |s| {
                s.child(count_badge(repo.count, colors))
            })
            .on_click(cx.listener(move |app, _, w, cx| {
                app.show_repository(id, w, cx);
                w.focus(&app.repositories.focus, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.repositories.at = Some(id);
                    let menu = app.repository_menu(&repo, provider);
                    #[cfg(feature = "smoke")]
                    if smoke::keeps_menu(&repo.name, event.position) {
                        return;
                    }
                    if !menu.is_empty() {
                        menu.show(event.position, w, cx);
                    }
                }),
            )
    }

    /// The branch or the sync state in a row. A click shows the repository
    /// first, so that the command is about this one.
    fn repository_button(
        &self,
        ix: usize,
        id: Id,
        command: Option<&'static str>,
        tip: String,
        cx: &mut Context<Self>,
        content: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let name = if command == Some("git.checkout") {
            "repository-branch"
        } else {
            "repository-sync"
        };
        let button = row()
            .id((name, ix))
            .flex_shrink_0()
            .gap(px(3.))
            .px(px(3.))
            .rounded(px(3.))
            .text_size(px(12.))
            .hover(|s| s.hovered(colors));
        content(button)
            .when(!tip.is_empty(), |s| {
                s.tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
            })
            .when_some(command, |s, command| {
                s.cursor_pointer()
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.show_repository(id, w, cx);
                        if app.shown_repository() == Some(id) {
                            app.git_command(command, w, cx);
                        }
                    }))
            })
    }

    fn repository_menu(&self, repo: &Repo, provider: Option<ScmTarget>) -> NativeMenu {
        let mut menu = provider.map_or_else(NativeMenu::new, |target| self.scm_menu(target));
        let Some(root) = &repo.root else {
            return menu;
        };
        if !menu.is_empty() {
            menu = menu.separator();
        }
        if matches!(repo.id, Id::Git(_)) {
            menu = menu.menu("Close Repository", Box::new(Cmd(finding::CLOSE_ROW)));
            if self.repositories.all.len() > 1 {
                let command = Cmd(finding::CLOSE_OTHER_ROWS);
                menu = menu.menu("Close Other Repositories", Box::new(command));
            }
            menu = menu.separator();
        }
        if matches!(repo.id, Id::Git(_)) && repo.kind == Kind::Worktree {
            menu = menu
                .menu(
                    "Open Worktree in Current Window",
                    Box::new(Cmd(finding::TREE_HERE)),
                )
                .menu(
                    "Open Worktree in New Window",
                    Box::new(Cmd(finding::TREE_NEW)),
                );
            if self.main_of(root).is_some() {
                menu = menu.menu("Delete Worktree", Box::new(Cmd(finding::TREE_DELETE)));
            }
            menu = menu.separator();
        }
        let kind = self
            .settings
            .get("terminal.sourceControlRepositoriesKind", "");
        if kind == "external" || kind == "both" {
            let command = Cmd(repositories::TERMINAL);
            menu = menu.menu("Open in External Terminal", Box::new(command));
        }
        if kind != "external" {
            let command = Cmd(repositories::SHELL);
            menu = menu.menu("Open in Integrated Terminal", Box::new(command));
        }
        menu
    }
}
