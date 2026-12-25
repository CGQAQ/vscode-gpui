//! The menus of Git. The table has their entries. This says what their
//! conditions ask for, what the entries do where they stand, and how the
//! buttons look.
use super::*;
use crate::workbench::{
    source_control::{
        artifacts::Group,
        changes::{self, together},
        files, finding, graph, groups,
        repositories::{self, Id, Kind, Repo},
        staging,
    },
    toolbars::rows::{FOLDER, GROUP, RESOURCE},
};
use menus::{
    items::{Fact, Facts, Row, flag},
    rows::{RowMenu, Tool, tools, tools_in},
};
use std::path::PathBuf;

const TITLE: &str = toolbars::CHANGES;
/// The list of repositories.
const LIST: &str = "SCMSourceControlTitle";
/// Below this width the buttons of a repository are in its menu.
const ROOM: f32 = 320.;

/// A command of a menu for one of several repositories.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct OnRepository {
    root: PathBuf,
    id: &'static str,
}

impl OnRepository {
    pub(super) fn on(root: &Path, id: &'static str) -> Box<dyn gpui::Action> {
        let root = root.to_owned();
        Box::new(Self { root, id })
    }
}

/// The same command for the chosen change, and not for the file in the editor.
fn for_change(id: &'static str) -> &'static str {
    match id {
        "git.openChange" => staging::ROW_CHANGES,
        "git.openFile" | "git.openFile2" => staging::ROW_FILE,
        "git.openHEADFile" => files::ROW_HEAD,
        "git.stage" => staging::ROW_STAGE,
        "git.unstage" => staging::ROW_UNSTAGE,
        "git.clean" => staging::ROW_DISCARD,
        "git.ignore" => files::ROW_IGNORE,
        _ => id,
    }
}

/// The same for the chosen repository, if the command has to know it.
fn for_repository(id: &'static str) -> Option<&'static str> {
    Some(match id {
        finding::CLOSE => finding::CLOSE_ROW,
        finding::CLOSE_OTHERS => finding::CLOSE_OTHER_ROWS,
        "git.openWorktree" => finding::TREE_HERE,
        "git.openWorktreeInNewWindow" => finding::TREE_NEW,
        "git.deleteWorktree2" => finding::TREE_DELETE,
        repositories::SHELL | repositories::TERMINAL => id,
        _ => return None,
    })
}

/// The picture of a button and its name in VS Code.
pub(super) fn glyph(id: &str) -> (&'static str, &'static [u8]) {
    let (name, letter) = match id {
        "git.stage"
        | "git.stageAll"
        | "git.stageAllMerge"
        | "git.stageAllTracked"
        | "git.stageAllUntracked" => return ("add", icons::ADD),
        "git.unstage" | "git.unstageAll" => return ("remove", icons::DASH),
        "git.openChange" => return ("compare-changes", icons::DIFF),
        "git.openFile2" => return ("go-to-file", icons::GO_TO_FILE),
        "git.refresh" | graph::REFRESH => return ("refresh", icons::REFRESH),
        together::COLLAPSE_ALL => return ("collapse-all", icons::COLLAPSE),
        together::EXPAND_ALL => return ("expand-all", icons::expand_all()),
        graph::CURRENT => return ("target", icons::target()),
        "git.clean" | "git.cleanAll" | "git.cleanAllTracked" | "git.cleanAllUntracked" => {
            ("discard", '\u{eae2}')
        }
        changes::LIST_TOO => ("list-flat", '\u{eb84}'),
        changes::TREE_TOO => ("list-tree", '\u{eb86}'),
        "git.commit" => ("check", '\u{eab2}'),
        "git.fetchAll" => ("git-fetch", '\u{ec1d}'),
        "git.pullRef" => ("repo-pull", '\u{eb40}'),
        "git.pushRef" => ("repo-push", '\u{eb41}'),
        "git.publish" => ("cloud-upload", '\u{eac3}'),
        finding::REOPEN => ("repo", '\u{ea62}'),
        "git.repositories.createBranch"
        | "git.repositories.createTag"
        | "git.repositories.createWorktree"
        | "git.repositories.stash" => ("plus", '\u{ea60}'),
        "git.repositories.checkout" => ("target", '\u{ebf8}'),
        "git.repositories.stashApply" => ("git-stash-apply", '\u{ec27}'),
        "git.repositories.openWorktreeInNewWindow" => ("folder-opened", '\u{eaf7}'),
        _ => ("diff-multiple", '\u{ec23}'),
    };
    (name, icons::drawn(letter))
}

/// The place of a button for the keys. It stays when the command changes.
fn place(id: &'static str) -> &'static str {
    match id {
        "git.stage" | "git.unstage" => "index",
        "git.clean" => "discard",
        "git.openChange" | "git.openFile2" => "open",
        _ => id,
    }
}

fn menu_of_row(key: &Key) -> &'static str {
    match key {
        Key::Folder(..) => FOLDER,
        Key::File(..) => RESOURCE,
        _ => GROUP,
    }
}

fn group_name(group: usize) -> &'static str {
    match group {
        groups::STAGED => "index",
        groups::MERGE => "merge",
        groups::UNTRACKED => "untracked",
        _ => "workingTree",
    }
}

fn count(count: usize) -> std::borrow::Cow<'static, str> {
    count.to_string().into()
}

impl Workbench {
    /// What VS Code's Git tells every condition.
    pub(in crate::workbench) fn git_state_facts(&self, cx: &gpui::App) -> Vec<Fact> {
        let all = &self.repositories;
        let rebasing = self.git.progress.rebasing.is_some();
        vec![
            ("operationInProgress", flag(self.git_is_busy(cx))),
            ("gitOpenRepositoryCount", count(all.all.len())),
            ("git.closedRepositoryCount", count(all.finding.closed.len())),
            ("gitRebaseInProgress", flag(rebasing)),
            ("gitVersion2.35", flag(true)),
            ("git.missing", flag(false)),
        ]
    }

    /// What the menus ask about a repository.
    fn repository_facts(&self, id: Option<usize>, cx: &gpui::App) -> Vec<Fact> {
        let known = id.and_then(|id| self.repositories.get(id));
        let rebasing = known.is_some_and(|known| {
            let git = self.state_of(known);
            git.progress.rebasing.is_some()
        });
        let kind = match known.map_or(Kind::Repository, |known| known.place.kind) {
            Kind::Repository => "repository",
            Kind::Submodule => "submodule",
            Kind::Worktree => "worktree",
        };
        let mut facts = self.git_state_facts(cx);
        facts.extend([
            ("scmProvider", "git".into()),
            ("scmProviderContext", kind.into()),
            ("scmProviderHasRootUri", flag(known.is_some())),
            ("gitRebaseInProgress", flag(rebasing)),
            // The menus of VS Code ask for these, but its Git never says them.
            ("gitState", "idle".into()),
            ("gitFreshRepository", flag(false)),
            ("listMultiSelection", flag(false)),
        ]);
        facts
    }

    fn facts_of_change(&self, key: &Key, cx: &gpui::App) -> Vec<Fact> {
        let mut facts = self.repository_facts(self.repositories.shown, cx);
        facts.push(("scmResourceGroup", group_name(key.group()).into()));
        facts
    }

    /// The buttons of a row of changes, and those that extensions add.
    pub(super) fn change_tools(
        &self,
        line: Stateful<Div>,
        (ix, key): (usize, &Key),
        change: Option<&Change>,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let menu = menu_of_row(key);
        let bar = &self.row_bar(menu, cx);
        let path = match key {
            Key::Folder(_, path) | Key::File(_, path) => Some(path),
            _ => None,
        };
        let is_gone = change.is_some_and(|change| change.status == "D");
        let renamed = change.filter(|change| {
            let rename = self.git.rename_for(change);
            rename.is_some_and(|rename| rename.both())
        });
        let facts = self.plain_facts().with(self.facts_of_change(key, cx));
        let tools = tools(menu, &facts).into_iter();
        let line = line.children(tools.filter_map(|tool| {
            match (tool.id, renamed) {
                ("git.openFile2", _) if is_gone => return None,
                // Both sides have renamed the file, so staging it would not
                // be enough.
                ("git.stage", Some(change)) => {
                    return Some(self.rename_button(ix, change, shown, cx));
                }
                _ => {}
            }
            let (id, group, path) = (tool.id, key.group(), path.cloned());
            let button = self.row_tool(&tool, ix, cx).when(!shown, |s| {
                s.invisible().group_hover("change", |s| s.visible())
            });
            let enabled = tool.enabled;
            let button = button.on_click(self.here(cx, move |app, _: &ClickEvent, w, cx| {
                cx.stop_propagation();
                match &path {
                    _ if !enabled => {}
                    Some(path) => app.change_command(id, group, path, w, cx),
                    None => app.git_command(id, w, cx),
                }
            }));
            let run = || Box::new(Cmd(for_change(id))) as Box<dyn gpui::Action>;
            let run = enabled.then(run);
            self.on_row(bar, place(id), (id, tool.title), run, button, cx)
        }));
        line.children(self.added_buttons(bar, (ix, key), shown, cx))
    }

    fn row_tool(&self, tool: &Tool, ix: usize, cx: &gpui::App) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let (name, glyph) = glyph(tool.id);
        let color = if tool.enabled {
            colors.text
        } else {
            colors.dim
        };
        tool_button((tool.id, ix), tool.title, cx)
            .size(px(20.))
            .child(icon(self.product_icons.get(name, glyph), 16., color))
    }

    /// The menu of a row of changes.
    pub(super) fn change_row_menu(&self, key: &Key, cx: &gpui::App) -> RowMenu {
        let state = match self.change_of_worktree() {
            Some(_) if matches!(key, Key::File(..)) => "worktree",
            _ => "",
        };
        RowMenu::new(menu_of_row(key))
            .with(self.facts_of_change(key, cx))
            .with([("scmResourceState", state.into())])
            .act(|id| Some(Box::new(Cmd(for_change(id)))))
    }

    /// The one repository that the title is about. If the list has several of
    /// them, their rows have the commands.
    fn titled_repository(&self) -> Option<&Path> {
        let (several, _) = self.changes.together.folds();
        let is_git = self.scm.active.is_none() && self.repositories.shown.is_some();
        let root = self.git_root();
        (is_git && !several && self.git_enabled(root)).then_some(root)
    }

    fn title_facts(&self, cx: &gpui::App) -> Vec<Fact> {
        let mut facts = match self.titled_repository() {
            Some(_) => self.repository_facts(self.repositories.shown, cx),
            None => vec![],
        };
        let (any, all) = self.changes.together.folds();
        facts.extend([
            ("view", "workbench.scm".into()),
            ("scmRepositoryCount", count(self.all_repositories().len())),
            ("scmViewIsAnyRepositoryCollapsible", flag(any)),
            ("scmViewAreAllRepositoriesCollapsed", flag(all)),
        ]);
        let look = self.change_list_context();
        facts.extend(look.map(|(name, value)| (name, value.into())));
        facts
    }

    fn title_spot(&self) -> Option<MenuSpot> {
        let root = self.titled_repository()?;
        Some(MenuSpot::new("scm/title", Some(0), json!({"root":root})))
    }

    /// The buttons in the title of Source Control.
    pub(in crate::workbench::view) fn git_title(
        &self,
        bar: &Bar,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        if !self.runs_programs() || self.all_repositories().is_empty() {
            let views = self.guests_button(Builtin::Git, bar, cx);
            return views.into_iter().collect();
        }
        let facts = self.plain_facts().with(self.title_facts(cx));
        let own = self.table_tools(bar, TITLE, &facts, cx);
        let added = self.title_spot();
        let added = added.map(|spot| self.spot_title_tools(&spot, cx));
        let mut buttons = menus::between(own, added.into_iter().flatten());
        let bar = bar.clone();
        let more = self.more_button("git.actions", cx);
        let more = more.on_click(cx.listener(move |app, _, w, cx| {
            let menu = app.git_title_menu(&bar, w, cx);
            app.open_menu("git", menu, w, cx);
        }));
        buttons.push(self.in_header(more, cx));
        buttons
    }

    pub(super) fn more_button(&self, id: &'static str, cx: &gpui::App) -> Stateful<Div> {
        let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
        let glyph = icon(glyph, 16., theme::palette(cx).icon);
        tool_button(id, "Views and More Actions…", cx).child(glyph)
    }

    fn table_tools(
        &self,
        bar: &Bar,
        menu: &'static str,
        facts: &Facts,
        cx: &mut Context<Self>,
    ) -> Vec<(f64, Stateful<Div>)> {
        let tools = tools_in(menu, "navigation", facts).into_iter();
        let buttons =
            tools.filter_map(|tool| Some((tool.order, self.title_button(bar, &tool, None, cx)?)));
        buttons.collect()
    }

    /// A button of the table in a title, for this repository if there are more.
    pub(super) fn title_button(
        &self,
        bar: &Bar,
        tool: &Tool,
        root: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (name, glyph) = glyph(tool.id);
        let glyph = self.product_icons.get(name, glyph);
        // Below the field for a message are buttons with the same commands.
        let id = SharedString::from(format!("title.{}", tool.id));
        let button = tool_button(id, tool.title, cx)
            .child(icon(glyph, 16., theme::palette(cx).icon))
            .when(!tool.enabled, |s| s.opacity(0.4));
        let id = tool.id;
        let run = match root {
            Some(root) => OnRepository::on(root, id),
            None => Box::new(Cmd(id)),
        };
        let root = root.map(Path::to_owned);
        let press = cx.listener(move |app: &mut Self, _: &ClickEvent, w, cx| match &root {
            Some(root) => {
                let root = root.clone();
                app.run_on_repository(&OnRepository { root, id }, w, cx);
            }
            None => app.command(&Cmd(id), w, cx),
        });
        let button = button.when(tool.enabled, |s| s.on_click(press));
        let run = tool.enabled.then_some(run);
        self.on_bar_as(bar, id, tool.title, run, button, cx)
    }

    /// What the title has no button for.
    pub(in crate::workbench) fn git_title_menu(
        &self,
        bar: &Bar,
        w: &Window,
        cx: &gpui::App,
    ) -> NativeMenu {
        let mut above = bar.above();
        if let Some(views) = self.guests_menu(Builtin::Git) {
            above = above.submenu("Views", views).separator();
        }
        let extra = |title: &'static str, id, order| Row {
            place: ("0_view&sort", order),
            title: crate::workbench::locale::translated(title),
            action: Box::new(Cmd(id)),
            enabled: true,
            checked: false,
        };
        let spot = self.title_spot();
        let several = self.repositories.all.len() > 1 && spot.is_some();
        // The list of repositories has no title of its own here.
        let list = !self.view_locations.away(Inner::Repositories);
        let closed = list && !self.repositories.finding.closed.is_empty();
        let rows = [
            several.then(|| extra("Select Repository…", "git.selectRepository", 2.)),
            closed.then(|| extra("Reopen Closed Repositories…", finding::REOPEN, 3.)),
        ];
        let root = self.git_root().to_owned();
        let menu = RowMenu::new(TITLE)
            .with(self.title_facts(cx))
            .more(rows.into_iter().flatten())
            .act(move |id| match for_repository(id) {
                Some(_) => Some(OnRepository::on(&root, id)),
                None => Some(Box::new(Cmd(id))),
            });
        let mut items = self.items_with(menu, spot.as_ref(), w, cx);
        items.leave_out("navigation");
        let menu = items.after(above);
        match list {
            true => self.spot_menu_whole(menu, &list_spot()),
            false => menu,
        }
    }

    /// The buttons in the title of the list of repositories, if it has one.
    pub(in crate::workbench::view) fn list_title(
        &self,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let bar = self.toolbar(LIST, cx);
        let facts = self.plain_facts().with(self.git_state_facts(cx));
        let own = self.table_tools(&bar, LIST, &facts, cx);
        let added = self.spot_title_tools(&list_spot(), cx);
        let mut buttons = menus::between(own, added);
        let more = self.more_button("scm-list-more", cx);
        let more = more.on_click(cx.listener(move |app, _, w, cx| {
            let mut items = app.items_with(RowMenu::new(LIST), Some(&list_spot()), w, cx);
            items.leave_out("navigation");
            app.open_menu(LIST, items.after(bar.above()), w, cx);
        }));
        buttons.push(self.in_header(more, cx));
        buttons
    }

    /// How the changes are shown, and in which order.
    pub(in crate::workbench) fn view_and_sort(&self, w: &Window, cx: &gpui::App) -> NativeMenu {
        self.menu_of(RowMenu::new("SCMViewSort"), None, w, cx)
    }

    /// The buttons in the row of a repository. In the list of changes they are
    /// those of the title.
    pub(super) fn repository_tools(
        &self,
        ix: usize,
        (id, root): (usize, &Path),
        menu: &'static str,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let (place, group, view) = match menu {
            TITLE => ("scm/title", "navigation", "workbench.scm"),
            _ => ("scm/repository", "inline", Inner::Repositories.view()),
        };
        let color = theme::palette(cx).sidebar_text;
        let spot = MenuSpot::new(place, Some(0), json!({"root":root}));
        let bar = self.row_bar(menu, cx);
        let facts = self.plain_facts().with(self.repository_facts(Some(id), cx));
        let is_wide = self.view_width(view) >= ROOM;
        let tools = tools_in(menu, group, &facts).into_iter();
        let tools = tools.filter(|_| is_wide).filter_map(|tool| {
            let (name, glyph) = glyph(tool.id);
            let glyph = self.product_icons.get(name, glyph);
            let run = OnRepository {
                root: root.to_owned(),
                id: tool.id,
            };
            let command = run.clone();
            let enabled = tool.enabled;
            let button = tool_button((tool.id, ix), tool.title, cx)
                .size(px(18.))
                .child(icon(glyph, 15., color))
                .when(!enabled, |s| s.opacity(0.5))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    if enabled {
                        app.run_on_repository(&command, w, cx);
                    }
                }));
            let run = enabled.then(|| Box::new(run) as Box<dyn gpui::Action>);
            self.on_row(&bar, tool.id, (tool.id, tool.title), run, button, cx)
        });
        let mut buttons: Vec<_> = tools.collect();
        buttons.extend(self.spot_buttons_on(Some(&bar), &spot, ("repository", true), cx));
        let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
        let root = root.to_owned();
        let more = tool_button(("repository-more", ix), "More Actions…", cx)
            .size(px(18.))
            .child(icon(glyph, 15., color))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                let own = root.clone();
                let own = RowMenu::new(menu)
                    .with(app.repository_facts(Some(id), cx))
                    .act(move |id| Some(OnRepository::on(&own, id)));
                let mut items = app.items_with(own, Some(&spot), w, cx);
                if is_wide {
                    items.leave_out("navigation");
                }
                app.open_menu(menu, items.after(bar.above()), w, cx);
            }));
        buttons.push(self.in_row("more", more, cx));
        buttons
    }

    pub(in crate::workbench) fn run_on_repository(
        &mut self,
        OnRepository { root, id }: &OnRepository,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut all = self.repositories.all.iter();
        let known = all.find(|known| known.place.root == *root);
        let Some(own) = known.map(|known| Id::Git(known.id)) else {
            return;
        };
        if let Some(id) = for_repository(id) {
            (self.repositories.at, self.repositories.part) = (Some(own), None);
            self.command(&Cmd(id), w, cx);
        } else if self.go_to_repository(own, w, cx) {
            self.command(&Cmd(id), w, cx);
        }
    }

    /// The menu of a row in the list of repositories.
    pub(super) fn repository_menu(&self, repo: &Repo, w: &Window, cx: &gpui::App) -> NativeMenu {
        let menu = RowMenu::new("SCMSourceControl");
        let root = repo.root.as_deref();
        if let (Id::Git(id), Some(root)) = (repo.id, root) {
            let spot = MenuSpot::new("scm/sourceControl", Some(0), json!({"root":root}));
            let own = root.to_owned();
            let menu = menu
                .with(self.repository_facts(Some(id), cx))
                .act(move |id| Some(OnRepository::on(&own, id)));
            return self.menu_of(menu, Some(&spot), w, cx);
        }
        let menu = menu.with([("scmProviderHasRootUri", flag(root.is_some()))]);
        let own = self.menu_of(menu, None, w, cx);
        let Some(target) = self.title_of(repo.id) else {
            return own;
        };
        let context = menus::ScmTarget {
            menu: menus::ScmTarget::CONTEXT,
            ..target
        };
        (self.add_scm_menu(self.scm_menu(target), context, None)).then(own)
    }

    /// What the title and the rows of the graph ask about its repository.
    pub(super) fn graph_names(&self, cx: &gpui::App) -> Vec<Fact> {
        const NAMES: [&str; 5] = [
            "scmHistoryItemCount",
            "scmHistoryViewMode",
            "scmCurrentHistoryItemRefInFilter",
            "scmCurrentHistoryItemRefHasRemote",
            "scmCurrentHistoryItemRefHasBase",
        ];
        let own = self.graph_repository().map(|known| known.id);
        let mut facts = self.repository_facts(own.or(self.repositories.shown), cx);
        let state = self.graph_facts();
        let names = NAMES.into_iter();
        facts.extend(names.filter_map(|name| Some((name, state.get(name)?.to_owned().into()))));
        facts.push(("scm.providerCount", count(self.all_repositories().len())));
        facts
    }

    /// The same for the row of a branch, a stash, a tag or a worktree, or for
    /// the row of all of them.
    pub(super) fn artifact_facts(
        &self,
        id: usize,
        group: Group,
        checked_out: bool,
        cx: &gpui::App,
    ) -> Vec<Fact> {
        let mut facts = self.repository_facts(Some(id), cx);
        let group = added::group_name(group);
        facts.extend([
            ("scmArtifactGroup", group.into()),
            ("scmArtifactGroupId", group.into()),
            ("scmArtifactIsHistoryItemRef", flag(checked_out)),
        ]);
        facts
    }
}

fn list_spot() -> MenuSpot {
    MenuSpot::new(LIST_TITLE, Some(0), json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use menus::items::{Items, TABLE};

    fn facts(own: &[(&'static str, &'static str)]) -> Facts<'static> {
        let git = [
            ("scmProvider", "git"),
            ("operationInProgress", "false"),
            ("gitVersion2.35", "true"),
        ];
        let all = git.into_iter().chain(own.iter().copied());
        Facts::default().with(all.map(|(name, value)| (name, value.into())))
    }

    fn titles(menu: &str, own: &[(&'static str, &'static str)]) -> Vec<String> {
        let mut items = Items::of(menu, &facts(own), &|id| Some(Box::new(Cmd(id))));
        items.leave_out("inline");
        items.titles()
    }

    #[test]
    fn a_group_has_the_buttons_that_fit_it() {
        let ids = |menu, group| {
            let tools = tools(menu, &facts(&[("scmResourceGroup", group)])).into_iter();
            tools.map(|tool| tool.id).collect::<Vec<_>>()
        };
        assert_eq!(
            ids(GROUP, "workingTree"),
            ["git.viewChanges", "git.cleanAll", "git.stageAll"]
        );
        assert_eq!(
            ids(GROUP, "index"),
            ["git.viewStagedChanges", "git.unstageAll"]
        );
        assert_eq!(ids(GROUP, "merge"), ["git.stageAllMerge"]);
        assert_eq!(ids(FOLDER, "workingTree"), ["git.clean", "git.stage"]);
        assert_eq!(
            ids(RESOURCE, "untracked"),
            ["git.openFile2", "git.clean", "git.stage"]
        );
        assert_eq!(ids(RESOURCE, "index"), ["git.openFile2", "git.unstage"]);
    }

    #[test]
    fn a_file_has_the_menu_of_vs_code() {
        let menu = |group| titles(RESOURCE, &[("scmResourceGroup", group)]);
        assert_eq!(
            menu("untracked"),
            [
                "Open Changes",
                "Open File",
                "Open File (HEAD)",
                "Discard Changes",
                "Stage Changes",
                "Add to .gitignore"
            ]
        );
        assert_eq!(
            menu("merge"),
            ["Open File", "Stage Changes", "Reveal in Explorer View"]
        );
    }

    #[test]
    fn only_a_worktree_opens_in_another_window() {
        let menu = |kind| titles("git.worktrees", &[("scmProviderContext", kind)]);
        assert_eq!(menu("repository"), ["Create Worktree…"]);
        assert_eq!(menu("worktree").len(), 3);
        assert!(menu("submodule").is_empty());
    }

    #[test]
    fn the_branch_that_is_checked_out_stays() {
        let states = |current| {
            let facts = facts(&[
                ("scmArtifactGroupId", "branches"),
                ("scmArtifactIsHistoryItemRef", current),
            ]);
            let shown = TABLE["SCMArtifactContext"].iter();
            let shown = shown.filter(|entry| entry.is_shown(&facts) && entry.group != "inline");
            let off = shown.filter(|entry| !entry.is_enabled(&facts));
            off.map(|entry| entry.title).collect::<Vec<_>>()
        };
        assert_eq!(states("true"), ["Checkout", "Delete"]);
        assert!(states("false").is_empty());
    }

    #[test]
    fn a_command_for_a_row_is_another_one() {
        assert_eq!(for_change("git.stage"), staging::ROW_STAGE);
        assert_eq!(for_change("git.stageAll"), "git.stageAll");
        assert_eq!(for_repository("git.close"), Some(finding::CLOSE_ROW));
        assert_eq!(for_repository("git.pull"), None);
    }
}
