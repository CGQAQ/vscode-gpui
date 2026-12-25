//! What extensions add to the rows of Git, which has no provider in the host.
use super::*;
use crate::workbench::source_control::{
    artifacts::{Group, Item, What},
    graph::{
        RefKind,
        lanes::{Kind, Node},
    },
    ref_rows::Look,
};
use menus::MenuSpot;
use toolbars::{Bar, rows};

/// What VS Code calls the group.
fn group_name(group: Group) -> &'static str {
    match group {
        Group::Branches => "branches",
        Group::Stashes => "stashes",
        Group::Tags => "tags",
        Group::Worktrees => "worktrees",
    }
}

impl Workbench {
    fn git_spot(&self, key: &Key) -> Option<MenuSpot> {
        let (place, path) = match key {
            Key::Group(_) => ("scm/resourceGroup/context", Path::new("")),
            Key::Folder(_, path) => ("scm/resourceFolder/context", &**path),
            Key::File(_, path) => ("scm/resourceState/context", &**path),
            Key::Repository | Key::Message(_) => return None,
        };
        let group = key.group();
        let mut spot = MenuSpot::new(place, Some(group), Value::Null);
        if self.scm.active.is_some() || self.spot_entries(&spot).is_empty() {
            return None;
        }
        let changes = self.changes_in(group, path);
        let files = changes
            .map(|change| json!({"path":change.path, "from":change.from, "status":change.status}));
        let files: Vec<_> = files.collect();
        spot.target = json!({"group":group, "files":files});
        Some(spot)
    }

    pub(super) fn add_to_row(&self, menu: NativeMenu, key: &Key) -> NativeMenu {
        match self.git_spot(key) {
            Some(spot) => self.spot_menu(menu, &spot),
            None => menu,
        }
    }

    pub(super) fn added_buttons(
        &self,
        bar: &Bar,
        (ix, key): (usize, &Key),
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let place = ("change", shown);
        let spot = self.git_spot(key);
        let mut buttons = spot.map_or_else(Vec::new, |spot| {
            self.spot_buttons_on(Some(bar), &spot, place, cx)
        });
        let choose = move |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            app.changes.mark(ix);
            w.focus(&app.changes.focus, cx);
        };
        buttons.extend(self.hidden_in_row(bar, place, choose, cx));
        buttons
    }

    /// The menu of the view and that of a repository.
    pub(super) fn add_to_repository(
        &self,
        menu: NativeMenu,
        place: &'static str,
        root: &Path,
    ) -> NativeMenu {
        let spot = MenuSpot::new(place, Some(0), json!({"root":root}));
        self.spot_menu(menu, &spot)
    }

    pub(super) fn graph_spot(&self) -> MenuSpot {
        let root = self.graph.root();
        MenuSpot::new("scm/history/title", Some(0), json!({"root":root}))
    }

    pub(super) fn commit_spot(&self, node: &Node) -> MenuSpot {
        let commit = &node.commit;
        let names = commit.refs.iter().filter_map(|name| {
            let category = match name.kind {
                RefKind::Branch => "branches",
                RefKind::Remote => "remote branches",
                RefKind::Tag => "tags",
                RefKind::Commit => return None,
            };
            Some(json!({
                "id":name.id, "name":name.name, "revision":name.commit, "category":category
            }))
        });
        let names: Vec<_> = names.collect();
        let id = self.reference_look().short(&commit.id).to_owned();
        let current = node.kind == Kind::Head;
        let target = json!({"root":self.graph.root(), "current":current, "item":{
            "id":&*commit.id, "parentIds":commit.parents.iter().map(|id| &**id).collect::<Vec<_>>(),
            "subject":commit.subject, "message":commit.message, "displayId":id,
            "author":commit.author, "authorEmail":commit.email, "timestamp":commit.time,
            "references":names,
        }});
        MenuSpot::new("scm/historyItem/context", Some(current.into()), target)
    }

    pub(super) fn commit_added(
        &self,
        bar: &Bar,
        node: &Node,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        // Most windows have nothing here, and a graph has many rows.
        let menu = Some((node.kind == Kind::Head).into());
        let place = MenuSpot::new("scm/historyItem/context", menu, Value::Null);
        if !node.real() || self.spot_entries(&place).is_empty() {
            return vec![];
        }
        self.spot_buttons_on(Some(bar), &self.commit_spot(node), ("commit", true), cx)
    }

    /// The row for all branches of a repository, for example.
    pub(super) fn artifacts_spot(&self, root: &Path, group: Group) -> MenuSpot {
        let target = json!({"root":root, "group":group_name(group)});
        MenuSpot::new("scm/artifactGroup/context", Some(group as usize), target)
    }

    pub(super) fn artifact_spot(
        &self,
        root: &Path,
        group: Group,
        (index, item): (usize, &Item),
        checked_out: bool,
        look: &Look,
    ) -> MenuSpot {
        let (id, icon, time) = match &item.what {
            What::Ref(own) => {
                let icon = match group {
                    _ if checked_out => "target",
                    Group::Tags => "tag",
                    _ => "git-branch",
                };
                (item.id.clone(), icon, own.time)
            }
            What::Stash(stash) => (format!("stash@{{{index}}}"), "git-stash", stash.time),
            What::Tree(tree) => {
                let icon = if tree.main { "repo" } else { "worktree" };
                (item.id.clone(), icon, 0)
            }
        };
        let target = json!({
            "root":root, "group":group_name(group), "current":checked_out,
            "item":{
                "id":id, "name":item.name, "description":item.about(look), "icon":icon,
                "timestamp":(time > 0).then_some(time * 1000),
            },
        });
        let menu = 2 * group as usize + usize::from(checked_out);
        MenuSpot::new("scm/artifact/context", Some(menu), target)
    }

    pub(super) fn repository_added(
        &self,
        root: &Path,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let spot = MenuSpot::new("scm/repository", Some(0), json!({"root":root}));
        let bar = self.row_bar(rows::REPOSITORY, cx);
        let place = ("repository", false);
        let mut buttons = self.spot_buttons_on(Some(&bar), &spot, place, cx);
        buttons.extend(self.hidden_in_row(&bar, place, |_, _, _| {}, cx));
        buttons
    }
}
