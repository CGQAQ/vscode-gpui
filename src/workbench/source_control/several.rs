//! Changes of Git in one tab with several files: a group of Source Control,
//! a commit, or a stash.
use super::*;
use crate::workspace::tree::path_key;
use diff::many::{Entry, Opening};
use groups::{CHANGES, STAGED, UNTRACKED, Untracked};
use repository::{
    graph::{self as history, Changed},
    versions::{self, Content, Version},
};
use serde::{Deserialize, Serialize};
use staging::Act;
use timeline::Row;

const STAGED_CHANGES: &str = "git.viewStagedChanges";
const UNTRACKED_CHANGES: &str = "git.viewUntrackedChanges";
const ALL_CHANGES: &str = "git.viewChanges";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, STAGED_CHANGES | UNTRACKED_CHANGES | ALL_CHANGES)
}

/// The command that shows all files of a group, with its title.
pub(in crate::workbench) fn command_of(group: usize) -> Option<(&'static str, &'static str)> {
    Some(match group {
        STAGED => (STAGED_CHANGES, "Open Staged Changes"),
        CHANGES => (ALL_CHANGES, "Open Changes"),
        UNTRACKED => (UNTRACKED_CHANGES, "Open Untracked Changes"),
        _ => return None,
    })
}

/// A group that a list follows, with the name that VS Code gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Followed {
    Index,
    WorkingTree,
    Untracked,
}

impl Followed {
    fn of(id: &str) -> Self {
        match id {
            STAGED_CHANGES => Self::Index,
            UNTRACKED_CHANGES => Self::Untracked,
            _ => Self::WorkingTree,
        }
    }

    fn group(self) -> usize {
        match self {
            Self::Index => STAGED,
            Self::WorkingTree => CHANGES,
            Self::Untracked => UNTRACKED,
        }
    }

    fn nothing(self) -> &'static str {
        match self {
            Self::Index => "The repository does not have any staged changes.",
            Self::WorkingTree => "The repository does not have any changes.",
            Self::Untracked => "The repository does not have any untracked changes.",
        }
    }
}

/// Where a list of files comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::workbench) struct Origin {
    /// The folder of the workspace.
    pub root: PathBuf,
    /// Without a group, the list never changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    group: Option<Followed>,
}

impl Origin {
    /// For a list that shows what two commits have.
    pub(super) fn fixed(root: PathBuf) -> Self {
        Self { root, group: None }
    }

    pub fn group(&self) -> Option<usize> {
        self.group.map(Followed::group)
    }
}

/// What to show of the history of a repository.
pub(in crate::workbench) struct Span {
    pub root: PathBuf,
    pub title: String,
    /// The start of the address, which says what this is.
    pub scheme: &'static str,
    /// Commits, each with the one that it is compared with. Nothing is
    /// before the first commit.
    pub parts: Vec<(String, Option<String>)>,
    /// A file, and a line in it, to begin with.
    pub reveal: Option<(PathBuf, Option<usize>)>,
}

impl Span {
    fn address(&self) -> String {
        let scheme = format!("{}:", self.scheme);
        let root = crate::address::with(&scheme, &self.root).unwrap_or(scheme);
        let parts = self.parts.iter().map(|(commit, parent)| {
            let parent = parent.as_deref().unwrap_or_default();
            format!("{parent}..{commit}")
        });
        let parts = parts.collect::<Vec<_>>().join(",");
        format!("{}/{parts}", root.replacen(":///", ":/", 1))
    }

    fn files(&self) -> anyhow::Result<Vec<(PathBuf, Entry)>> {
        let mut files = vec![];
        for (commit, parent) in &self.parts {
            let parent = parent.as_deref();
            let changed = history::changed(&self.root, commit, parent)?;
            let entry = |file: Changed| (file.path.clone(), between(&file, commit, parent));
            files.extend(changed.into_iter().map(entry));
        }
        Ok(files)
    }
}

/// A commit in the Timeline, and the file that is shown there.
pub(in crate::workbench) struct OpenCommit {
    root: PathBuf,
    commit: String,
    path: PathBuf,
}

fn between(file: &Changed, commit: &str, parent: Option<&str>) -> Entry {
    let side = |id: &str, path: &Path| Version::Commit(id.into()).address(path);
    let parent = parent.filter(|_| file.status != "A");
    let commit = (file.status != "D").then_some(commit);
    Entry {
        original: parent.and_then(|id| side(id, &file.before)),
        modified: commit.and_then(|id| side(id, &file.path)),
        open: None,
    }
}

/// The files of a group, each with a mark that is another one when Git has
/// other versions of the file.
fn listed(repo: &Repository, group: usize, untracked: Untracked) -> Vec<(Entry, u64)> {
    let changes = repo.changes.iter();
    let mut changes: Vec<_> = changes
        .filter(|change| groups::group(change, untracked) == Some(group))
        .collect();
    changes.sort_by_cached_key(|change| path_key(&change.path));
    let entry = |change: &Change| {
        let [original, modified] = change.addresses();
        let open = crate::address::of(&change.path)
            .filter(|_| change.status != "D" && !change.is_submodule());
        let entry = Entry {
            original,
            modified,
            open,
        };
        (entry, change.mark())
    };
    let files = changes.into_iter().map(entry);
    files.filter(|(entry, _)| !entry.uri().is_empty()).collect()
}

impl Workbench {
    pub(super) fn view_group(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.load_group(Followed::of(id), None, w, cx);
    }

    /// Show the group of a changed file, beginning with that file. The keys
    /// stay in the list of changes.
    pub(in crate::workbench) fn view_change_in_group(
        &mut self,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.changes.rows.get(row).map(|row| row.key.clone());
        let Some(changes::Key::File(group, path)) = found else {
            return;
        };
        if let Some(handle) = self.scm.active {
            let resource = self.provided_resource(row);
            if let Some(resource) = resource.filter(|_| self.require_git(cx)) {
                self.send(
                    json!({"type":"scm", "op":"several", "handle":handle, "group":group,
                    "resource":resource, "preserveFocus":true}),
                );
            }
        } else if let Some((id, _)) = command_of(group) {
            self.load_group(Followed::of(id), Some(path), w, cx);
        }
    }

    fn load_group(
        &mut self,
        followed: Followed,
        reveal: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.git_root().to_owned();
        let (from, reading) = (root.clone(), self.reading(&root));
        let load = cx.background_spawn(async move { Repository::load_as(&from, reading) });
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let git = load.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.git_root() != root || !app.require_git(cx) {
                    return;
                }
                if app.git != git && app.git_update.is_none() {
                    app.git = git;
                    app.update_git_lists(cx);
                }
                app.show_group(followed, root, reveal, w, cx);
            });
        }));
    }

    fn show_group(
        &mut self,
        followed: Followed,
        root: PathBuf,
        reveal: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(error) = &self.git.error {
            return self.message("error", error.clone(), cx);
        }
        let group = followed.group();
        let files = listed(&self.git, group, self.untracked());
        if files.is_empty() {
            return self.message("info", followed.nothing(), cx);
        }
        let repository = crate::address::of(&root);
        let query = json!({"repositoryUri": repository.unwrap_or_default(), "groupId": followed});
        let placement = host::Placement {
            preserve_focus: reveal.is_some(),
            ..Default::default()
        };
        let reveal = reveal.and_then(|path| {
            let mut files = files.iter();
            files.position(|(entry, _)| diff::commands::place(entry.uri()).as_ref() == Some(&path))
        });
        let opening = Opening {
            label: format!("Git: {}", groups::title(group)),
            address: Some(format!("scm-multi-diff-source:?{query}")),
            files: files.iter().map(|(entry, _)| entry.clone()).collect(),
            reveal: reveal.map(|at| (at, None)),
            git: Some(Origin {
                root,
                group: Some(followed),
            }),
        };
        let ix = self.show_multi_diff(opening, placement, w, cx);
        if let Some(Tab::Changes(page)) = self.tabs.get_mut(ix) {
            page.follow(files);
        }
    }

    pub(in crate::workbench) fn view_span(
        &mut self,
        span: Span,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_git(cx) {
            return;
        }
        let load = cx.background_spawn(async move { (span.files(), span) });
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let (files, span) = load.await;
            let _ = this.update_here(cx, |app, w, cx| {
                let files = match files {
                    Ok(files) => files,
                    Err(error) => {
                        let text = format!("{} • {error:#}", span.title);
                        return app.message("error", text, cx);
                    }
                };
                let reveal = span.reveal.as_ref().and_then(|(path, line)| {
                    let at = files.iter().position(|(file, _)| file == path)?;
                    Some((at, *line))
                });
                let opening = Opening {
                    address: Some(span.address()),
                    label: span.title,
                    files: files.into_iter().map(|(_, entry)| entry).collect(),
                    reveal,
                    git: Some(Origin::fixed(span.root)),
                };
                app.show_multi_diff(opening, host::Placement::default(), w, cx);
            });
        }));
    }

    /// Show a commit of which only the name is known.
    pub(in crate::workbench) fn view_commit(
        &mut self,
        root: PathBuf,
        commit: String,
        reveal: Option<(PathBuf, Option<usize>)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_git(cx) {
            return;
        }
        let (from, id) = (root.clone(), commit.clone());
        let load = cx.background_spawn(async move { versions::about(&from, &id) });
        // The files are read by another task, which would take the place of
        // this one in `git_diff`.
        cx.spawn_in(w, async move |this, cx| {
            let about = load.await;
            let _ = this.update_here(cx, |app, w, cx| match about {
                Ok((parent, subject)) => {
                    let span = Span {
                        root,
                        title: format!("{} - {subject}", app.short_commit(&commit)),
                        scheme: "scm-history-item",
                        parts: vec![(commit, parent)],
                        reveal,
                    };
                    app.view_span(span, w, cx);
                }
                Err(error) => app.message("error", format!("{error:#}"), cx),
            });
        })
        .detach();
    }

    /// The commit of a row in the Timeline.
    pub(in crate::workbench) fn timeline_commit(&self, row: usize) -> Option<OpenCommit> {
        let Row::Commit(revision) = self.timeline.rows.get(row)? else {
            return None;
        };
        let (_, path) = revision.paths();
        Some(OpenCommit {
            root: self.repository_of(self.timeline.path()?)?.to_owned(),
            commit: revision.hash.clone(),
            path,
        })
    }

    pub(in crate::workbench) fn open_commit(
        &mut self,
        commit: OpenCommit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let OpenCommit { root, commit, path } = commit;
        self.view_commit(root, commit, Some((path, None)), w, cx);
    }

    pub(in crate::workbench) fn short_commit<'a>(&self, id: &'a str) -> &'a str {
        let length = self.git_number("commitShortHashLength").clamp(7, 64);
        id.get(..length).unwrap_or(id)
    }

    /// Whether versions of this folder can be read. The user can close it, or
    /// turn Git off, while tabs show its changes.
    pub(in crate::workbench) fn reads_git(&self, root: &Path) -> bool {
        let known = self.repositories.around(root);
        let known = known.is_some_and(|known| known.place.root == root);
        self.git_may_run() && known && self.git_enabled(root)
    }

    /// The lists in tabs that follow a group.
    fn followed(&self) -> impl Iterator<Item = (usize, &Origin, usize)> {
        let tabs = self.tabs.iter().enumerate();
        tabs.filter_map(|(ix, tab)| match tab {
            Tab::Changes(page) => {
                let origin = page.git.as_ref()?;
                Some((ix, origin, origin.group()?))
            }
            _ => None,
        })
    }

    /// Whether a list in sight follows the repository of the side bar.
    pub(super) fn follows_git(&self) -> bool {
        let root = self.git_root();
        self.followed()
            .any(|(ix, origin, _)| origin.root == root && self.groups.visible(ix))
    }

    /// Show what Git said last in all lists that follow it.
    pub(super) fn update_git_lists(&mut self, cx: &mut Context<Self>) {
        let git = std::mem::take(&mut self.git);
        let root = self.git_root().to_owned();
        self.update_lists_of(&root, &git, cx);
        self.git = git;
    }

    pub(super) fn update_lists_of(
        &mut self,
        root: &Path,
        repo: &Repository,
        cx: &mut Context<Self>,
    ) {
        // Before it is read, or if that fails, nothing is known.
        if repo.error.is_some() || repo.branch.is_empty() {
            return;
        }
        let untracked = self.untracked_in(root);
        let lists: Vec<_> = self
            .followed()
            .filter(|(_, origin, _)| origin.root == root)
            .map(|(ix, _, group)| (ix, listed(repo, group, untracked)))
            .collect();
        let mut changed = false;
        for (ix, files) in lists {
            if let Some(Tab::Changes(page)) = self.tabs.get_mut(ix) {
                changed |= page.follow(files);
            }
        }
        if changed {
            self.sync_tabs();
            cx.notify();
        }
    }

    /// Repositories of lists in sight that the side bar does not show.
    pub(super) fn other_followed(&self) -> Vec<PathBuf> {
        let shown = self.git_root();
        let mut roots: Vec<_> = self
            .followed()
            .filter(|(ix, origin, _)| origin.root != shown && self.groups.visible(*ix))
            .map(|(_, origin, _)| origin.root.clone())
            .filter(|root| self.reads_git(root))
            .collect();
        roots.sort_unstable();
        roots.dedup();
        roots
    }

    /// Stage, unstage or discard one file of a list.
    pub(in crate::workbench) fn act_on_listed(
        &mut self,
        origin: &Origin,
        path: PathBuf,
        act: Act,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.git_is_busy(cx) || !self.require_git(cx) {
            return;
        }
        if origin.root != self.git_root() {
            let known = self.repositories.around(&origin.root);
            let Some(known) = known.filter(|known| known.place.root == origin.root) else {
                return;
            };
            let id = repositories::Id::Git(known.id);
            self.show_repository(id, w, cx);
        }
        let staged = origin.group() == Some(STAGED);
        self.act_on_changes(act, vec![(path, staged)], w, cx);
    }

    /// Open one version of a file, only to read it.
    pub(in crate::workbench) fn open_version(
        &mut self,
        (root, uri, label): (PathBuf, &str, Option<&str>),
        line: Option<Pos>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((version, path)) = Version::parse(uri).filter(|_| self.reads_git(&root)) else {
            return;
        };
        let label = match &version {
            _ if let Some(label) = label => label,
            Version::Head => "HEAD",
            Version::Index => "Index",
            Version::Submodule => "Working Tree",
            Version::Commit(id) => self.short_commit(id),
        };
        let title = format!("{} ({label})", name(&path));
        let fallback = self.comparison_encoding(&path);
        let (from, uri) = (path.clone(), uri.to_owned());
        let load = cx.background_spawn(async move { version.read(&root, &from, fallback) });
        cx.spawn_in(w, async move |this, cx| {
            let content = load.await;
            let _ = this.update_here(cx, |app, w, cx| match content {
                Ok(Content::Text(text, _)) => {
                    app.show_version(&path, uri, title, text, line, w, cx);
                }
                Ok(Content::Data) => {
                    app.message("info", format!("\"{title}\" is not a text file."), cx);
                }
                Err(error) => app.message("error", format!("{title} • {error:#}"), cx),
            });
        })
        .detach();
    }

    /// Show the versions of a picture in a tab of its own.
    pub(in crate::workbench) fn open_listed_pictures(
        &mut self,
        root: PathBuf,
        entry: &Entry,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.reads_git(&root) {
            return;
        }
        let uris = [entry.original.clone(), entry.modified.clone()];
        let path = diff::commands::place(entry.uri()).unwrap_or_default();
        let editors = self.page_editors(&path);
        let editor = match self.compares_images(&path) {
            true => editors.usual,
            false => editors.usual.or(editors.binary),
        };
        let title = name(&path);
        // A picture that is new or gone has only one address.
        let addresses = uris
            .clone()
            .map(|uri| uri.unwrap_or_else(|| entry.uri().into()));
        let read = move |uri: Option<String>| -> anyhow::Result<_> {
            let Some(uri) = uri else { return Ok(None) };
            if let Some((version, path)) = Version::parse(&uri) {
                return version.picture(&root, &path);
            }
            let path = diff::commands::file_uri(&uri);
            path.map(|path| {
                versions::check_file(&path)?;
                Ok(media::viewer::Source::File(path))
            })
            .transpose()
        };
        let load = cx.background_spawn(async move {
            let [before, after] = uris;
            anyhow::Ok([read(before)?, read(after)?])
        });
        self.git_diff = Some(cx.spawn_in(w, async move |this, cx| {
            let sources = load.await;
            let _ = this.update_here(cx, |app, w, cx| match sources {
                Ok(sources) => {
                    let versions = Versions {
                        title,
                        addresses,
                        sources,
                        origin: Default::default(),
                    };
                    app.show_versions(versions, editor, host::Placement::default(), w, cx);
                }
                Err(error) => app.message("error", format!("{title} • {error:#}"), cx),
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_a_commit_has_the_sides_that_it_needs() {
        let base = std::env::temp_dir();
        let (old, new) = ("a".repeat(40), "b".repeat(40));
        let sides = |status: &str, before: &str, parent: Option<&str>| {
            let file = Changed {
                status: status.into(),
                path: base.join("new.txt"),
                before: base.join(before),
            };
            let entry = between(&file, &new, parent);
            [entry.original, entry.modified].map(|uri| {
                let (version, path) = Version::parse(&uri?)?;
                let Version::Commit(id) = version else {
                    return None;
                };
                Some((id[..1].to_owned(), name(&path)))
            })
        };
        let some = |id: &str, name: &str| Some((id.to_owned(), name.to_owned()));
        let new = some("b", "new.txt");
        let old = Some(old.as_str());
        let same = some("a", "new.txt");
        assert_eq!(sides("M", "new.txt", old), [same.clone(), new.clone()]);
        let moved = some("a", "old.txt");
        assert_eq!(sides("R", "old.txt", old), [moved, new.clone()]);
        assert_eq!(sides("A", "new.txt", old), [None, new.clone()]);
        assert_eq!(sides("A", "new.txt", None), [None, new]);
        assert_eq!(sides("D", "new.txt", old), [same, None]);
    }

    #[test]
    fn every_group_has_its_command() {
        for group in [STAGED, CHANGES, UNTRACKED] {
            let (id, title) = command_of(group).unwrap();
            assert!(handles(id));
            assert_eq!(Followed::of(id).group(), group);
            let mut commands = crate::workbench::COMMANDS.iter();
            assert!(commands.any(|c| c.0 == id && c.1 == format!("Git: {title}")));
        }
        assert!(command_of(groups::MERGE).is_none());
    }

    #[test]
    fn a_list_knows_after_a_restart_what_it_follows() {
        let origin = Origin {
            root: "/a".into(),
            group: Some(Followed::WorkingTree),
        };
        let json = json!({"root": "/a", "group": "workingTree"});
        assert_eq!(serde_json::to_value(&origin).unwrap(), json);
        assert_eq!(serde_json::from_value::<Origin>(json).unwrap(), origin);
        let commit = Origin {
            root: "/a".into(),
            group: None,
        };
        let json = json!({"root": "/a"});
        assert_eq!(serde_json::to_value(&commit).unwrap(), json);
        assert_eq!(serde_json::from_value::<Origin>(json).unwrap(), commit);
    }
}
