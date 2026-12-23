//! The list of repositories above the changes.
use super::*;
use crate::workbench::source_control::repositories::{self, Id, Repo};
use gpui_kit::component::native_menu::NativeMenu;
use menus::ScmTarget;

const ROW: f32 = 22.;

impl Workbench {
    /// With one repository, its changes need no list above them.
    pub(super) fn listed_repositories(&self) -> Vec<Repo> {
        let repos = self.all_repositories();
        let always = self.settings.get("scm.alwaysShowRepositories", "") == true
            && !self.workspace.project.is_empty();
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
        let shown = self.shown_repository() == repo.id;
        let at = self.repositories.focused && self.repositories.at == Some(repo.id);
        let glyph = if shown && self.repositories.pinned {
            self.product_icons.get("pinned", icons::pin())
        } else {
            self.product_icons.get("repo", icons::SOURCE_CONTROL)
        };
        let provider = match repo.id {
            Id::Provider(handle) => Some(ScmTarget {
                handle,
                group: None,
                resource: None,
                menu: 0,
            }),
            Id::Folder(_) => None,
        };
        let (id, tip) = (repo.id, repo.title());
        list_row(ix, shown, colors)
            .flex_shrink_0()
            .pl(px(12.))
            .text_size(px(13.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(at, |s| s.border_color(rgb(colors.accent)))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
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

    fn repository_menu(&self, repo: &Repo, provider: Option<ScmTarget>) -> NativeMenu {
        let mut menu = provider.map_or_else(NativeMenu::new, |target| self.scm_menu(target));
        if repo.root.is_none() {
            return menu;
        }
        if !menu.is_empty() {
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
