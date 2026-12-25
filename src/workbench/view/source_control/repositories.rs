//! The list of repositories above the changes.
use super::*;
use crate::workbench::locale::NativeMenu;
use crate::workbench::source_control::{
    artifacts::Line,
    finding,
    repositories::{self, Id, Kind, Repo},
};
use menus::ScmTarget;

const ROW: f32 = 22.;

impl Workbench {
    /// With one repository, its changes need no list above them.
    pub(in crate::workbench) fn listed_repositories(&self) -> Vec<Repo> {
        let repos = self.all_repositories();
        let always = self.settings.get("scm.alwaysShowRepositories", "") == true;
        let always = always || self.repositories.wanted || self.shows_artifacts();
        let always = always || self.view_locations.away(Inner::Repositories);
        if repos.len() > 1 || always || !self.scm.entries.is_empty() {
            repos
        } else {
            vec![]
        }
    }

    /// Those that Source Control lists itself.
    pub(super) fn repositories_here(&self) -> Vec<Repo> {
        match self.inner_shown(Inner::Repositories) {
            true => self.listed_repositories(),
            false => vec![],
        }
    }

    pub(super) fn repository_list(&self, repos: Vec<Repo>, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let number = |key| self.settings.get(key, "").as_f64();
        let count = self.repository_lines(&repos).len();
        let most = match number("scm.repositories.visible") {
            Some(0.) => count,
            most => most.map_or(10, |most| most as usize),
        };
        let list = (self.repository_box(&repos, cx))
            .h(px(ROW * count.min(most) as f32))
            .min_h(px(ROW));
        col()
            .min_h_0()
            .mb(px(6.))
            .pb(px(5.))
            .border_b_1()
            .border_color(rgb(colors.border))
            .child(list)
    }

    pub(in crate::workbench::view) fn repository_box(
        &self,
        repos: &[Repo],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let lines = self.repository_lines(repos);
        let (id, part) = (self.repositories.at, &self.repositories.part);
        let at =
            (lines.iter()).position(|line| Some(repos[line.repo].id) == id && line.part == *part);
        // Without artifacts, the rows have no arrows.
        let edge = match lines.iter().any(|line| line.open.is_some()) {
            true => 4.,
            false => 12.,
        };
        let depths = lines.iter().map(|line| line.depth).collect();
        let list = uniform_list(
            "repository-rows",
            lines.len(),
            cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                app.repository_rows(range, cx)
            }),
        );
        div()
            .id("repositories")
            .rows("Repositories", repos.len())
            .key_context("ScmRepositories")
            .track_focus(&self.repositories.focus)
            .child(tree_lines::with_guides(
                (list.size_full().track_scroll(&self.repositories.scroll))
                    .with_decoration(self.bars(&self.repositories.scroll)),
                self.tree_guides(edge, depths, at),
            ))
    }

    fn repository_rows(
        &self,
        range: std::ops::Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let repos = self.listed_repositories();
        let lines = self.repository_lines(&repos);
        let look = self.reference_look();
        let chosen: Vec<_> = (self.chosen_repositories().iter())
            .map(|repo| repo.id)
            .collect();
        let row = |ix: usize| {
            let line = lines.get(ix)?;
            let repo = &repos[line.repo];
            match line.part {
                None => {
                    let chosen = chosen.contains(&repo.id);
                    Some(self.repository_row(ix, line, repo.clone(), chosen, cx))
                }
                Some(_) => self.artifact_row(ix, line, repo, &look, cx),
            }
        };
        range.filter_map(row).collect()
    }

    fn repository_row(
        &self,
        ix: usize,
        line: &Line,
        repo: Repo,
        chosen: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let shown = self.shown_repository() == Some(repo.id);
        let own = self.repositories.part.is_none() && self.repositories.at == Some(repo.id);
        let at = self.repositories.focused && own;
        let picture = |(name, ch)| self.product_icons.get(name, icons::drawn(ch));
        let glyph = match repo.kind {
            _ if shown && self.repositories.pinned => {
                self.product_icons.get("pinned", icons::pin())
            }
            Kind::Repository if chosen => picture(("repo-selected", '\u{ec69}')),
            kind => picture(kind.glyph()),
        };
        let provider = self.title_of(repo.id);
        let (id, tip) = (repo.id, repo.title());
        let count = roles::counted(repo.count as usize, "change");
        let (open, turned) = (line.open, id);
        let bar = self.row_buttons("repository", own.then_some(&self.repositories.focus), &id);
        let line = list_row(ix, chosen, colors)
            .says(roles::words([&*repo.name, &repo.note, &count]))
            .branch(line.depth, open)
            .follows(at, self)
            .flex_shrink_0()
            .map(|s| match open {
                None if repo.inside => s.pl(px(20. + self.indent_of(line.depth))),
                None => s.pl(px(12.)),
                Some(_) => s.pl(px(4. + self.indent_of(line.depth))).child(
                    div()
                        .id(("repository-twistie", ix))
                        .flex_shrink_0()
                        .child(self.chevron(open, cx))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            cx.stop_propagation();
                            if let Id::Git(id) = turned {
                                app.turn_artifact(id, None, cx);
                            }
                        })),
                ),
            })
            .text_size(px(13.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(at, |s| s.border_color(rgb(colors.accent)))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay());
        let line = self.repository_content(line, (ix, glyph), &repo, provider, cx);
        bar.close(line, cx)
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                app.choose_repository(id, event.modifiers(), w, cx);
                w.focus(&app.repositories.focus, cx);
                if let (Id::Git(id), 2, Some(_)) = (id, event.click_count(), open) {
                    app.turn_artifact(id, None, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    app.open_repository_menu(&repo, event, w, cx);
                }),
            )
    }

    /// Where a provider has its commands for a repository.
    pub(super) fn title_of(&self, id: Id) -> Option<ScmTarget> {
        let Id::Provider(handle) = id else {
            return None;
        };
        Some(ScmTarget {
            handle,
            group: None,
            resource: None,
            menu: ScmTarget::TITLE,
        })
    }

    /// The name of a repository, its branch, and what else its row has.
    pub(super) fn repository_content(
        &self,
        line: Stateful<Div>,
        (ix, glyph): (usize, &[u8]),
        repo: &Repo,
        provider: Option<ScmTarget>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let id = repo.id;
        let badge = self.settings.get("scm.providerCountBadge", "");
        let least = match badge.as_str() {
            Some("visible") => 0,
            Some("auto") => 1,
            _ => u64::MAX,
        };
        let picture = |(name, ch)| self.product_icons.get(name, icons::drawn(ch));
        let known = match id {
            Id::Git(id) => self.repositories.get(id),
            Id::Provider(_) => None,
        };
        let items = known.and_then(|known| self.repository_items(known));
        let root = repo.root.as_ref().filter(|_| matches!(id, Id::Git(_)));
        let added = root.map(|root| self.repository_added(root, cx));
        line.group("repository")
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
                let menu = ScmTarget::INLINE;
                let s = self.scm_row_actions(s, ScmTarget { menu, ..target }, false, cx);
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
            .children(added.into_iter().flatten())
            .when(repo.count >= least, |s| {
                s.child(count_badge(repo.count, colors))
            })
    }

    pub(super) fn open_repository_menu(
        &mut self,
        repo: &Repo,
        event: &gpui::MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        (self.repositories.at, self.repositories.part) = (Some(repo.id), None);
        let menu = self.repository_menu(repo, self.title_of(repo.id));
        if !menu.is_empty() {
            menu_key::show(&repo.name, menu, event.position, w, cx);
        }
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
        let named = !tip.is_empty();
        let button = content(button)
            .when(!tip.is_empty(), |s| {
                s.named(Role::Button, tip.clone())
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
            })
            .when_some(command, |s, command| {
                s.cursor_pointer()
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        if app.go_to_repository(id, w, cx) {
                            app.git_command(command, w, cx);
                        }
                    }))
            });
        match command.is_some() && named {
            true => self.in_row(name, button, cx),
            false => button,
        }
    }

    fn repository_menu(&self, repo: &Repo, provider: Option<ScmTarget>) -> NativeMenu {
        let mut menu = NativeMenu::new();
        if let Some(target) = provider {
            menu = self.scm_menu(target);
            let own = ScmTarget {
                menu: ScmTarget::CONTEXT,
                ..target
            };
            menu = self.add_scm_menu(menu, own, None);
        }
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
        if matches!(repo.id, Id::Git(_)) {
            menu = self.add_to_repository(menu, "scm/sourceControl", root);
        }
        menu
    }
}
