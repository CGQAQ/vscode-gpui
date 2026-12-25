//! The commands for other folders with a checkout of the same repository.
use super::*;
use crate::remote;
use crate::workbench::windows::Place;
use flow::{Flow, Step, Stop};
use repository::{
    furnish::Wanted,
    refs::Kind,
    tool::{Failure, Reason, Tool},
    worktrees::{Worktree, used_by},
};

const PLUS: char = '\u{ea60}';
const LIST_TREE: char = '\u{eb86}';

pub(super) fn handles(id: &str) -> bool {
    matches!(id, "git.createWorktree" | "git.deleteWorktree") || place(id).is_some()
}

/// Where a command shows a worktree, if it does that.
pub(super) fn place(id: &str) -> Option<Place> {
    match id {
        "git.openWorktree" => Some(Place::Same),
        "git.openWorktreeInNewWindow" => Some(Place::New),
        _ => None,
    }
}

/// The same command without a row in the list of repositories.
pub(super) fn of_row(id: &str) -> Option<&'static str> {
    match id {
        "git.repositories.openWorktree" => Some("git.openWorktree"),
        "git.repositories.openWorktreeInNewWindow" => Some("git.openWorktreeInNewWindow"),
        "git.repositories.deleteWorktree" => Some("git.deleteWorktree"),
        _ => None,
    }
}

/// A folder is named after its branch, without what all branches start with.
fn folder_name(name: &str, prefix: &str) -> String {
    name.strip_prefix(prefix).unwrap_or(name).replace('/', "-")
}

/// Worktrees are beside each other, in a folder beside the repository.
fn usual_parent(own: &Path, main: Option<&Path>) -> PathBuf {
    let around = own.parent().unwrap_or(own);
    if main.is_some_and(|main| main != own) {
        return around.to_owned();
    }
    let name = own.file_name().unwrap_or_default().to_string_lossy();
    around.join(format!("{name}.worktrees"))
}

/// The same folder with a number, if a worktree is there already.
fn free(path: PathBuf, taken: &[PathBuf]) -> PathBuf {
    if !taken.contains(&path) {
        return path;
    }
    let numbered = (1..).map(|count| {
        let mut path = path.clone().into_os_string();
        path.push(format!("-{count}"));
        PathBuf::from(path)
    });
    numbered
        .into_iter()
        .find(|path| !taken.contains(path))
        .unwrap()
}

/// What to check out, and in which new branch.
struct Source {
    from: String,
    branch: Option<String>,
}

impl Flow {
    async fn new_source(&mut self) -> Step<Source> {
        let branch = self.ask_branch_name(None).await?;
        Ok(Source {
            from: "HEAD".into(),
            branch: Some(branch),
        })
    }

    async fn pick_source(&mut self, trees: &[Worktree]) -> Step<Source> {
        let (look, refs) = (self.look()?, self.refs().await?);
        let mut rows = vec![ref_rows::command(refs.len(), "Create new branch...", PLUS)];
        rows.extend(look.rows(&refs, &branches::ALL, |item| !item.is_remote_head()));
        let placeholder = "Select a branch or tag to create the new worktree from";
        let (row, _) = self.choose(placeholder, rows).await?;
        let Some(item) = refs.get(row) else {
            return self.new_source().await;
        };
        let name = item.name.clone();
        if item.kind == Kind::Branch {
            if self.current()?.as_ref() == Some(&name) {
                let text =
                    format!("Branch \"{name}\" is already checked out in the current repository.");
                self.ask(&text, &["Create New Branch"]).await?;
                return self.new_source().await;
            }
            let full = format!("refs/heads/{name}");
            if let Some(tree) = trees.iter().find(|tree| tree.branch == full) {
                self.offer_worktree(&name, tree.path.clone()).await?;
                return Err(Stop::Quiet);
            }
        }
        Ok(Source {
            from: name,
            branch: None,
        })
    }

    /// A branch can only be checked out once.
    async fn offer_worktree(&mut self, branch: &str, path: PathBuf) -> Step {
        let text = format!(
            "Branch \"{branch}\" is already checked out in the worktree at \"{}\".",
            remote::label(&path)
        );
        let buttons = [
            "Open Worktree in Current Window",
            "Open Worktree in New Window",
        ];
        let answer = self.ask(&text, &buttons).await?;
        self.open_folder(path, [Place::Same, Place::New][answer])
    }

    /// Say where a branch is, or what else went wrong.
    pub(super) async fn used_elsewhere(&mut self, error: Failure) -> Step {
        match used_by(&self.root, &error) {
            Some((branch, path)) => self.offer_worktree(&branch, path).await,
            None => Err(Stop::Failed(error)),
        }
    }

    async fn ask_worktree_path(&mut self, name: &str, trees: &[Worktree]) -> Step<PathBuf> {
        let top = self.git(|git| Ok(git.top().to_owned())).await?;
        let main = trees.first().map(|tree| tree.path.as_path());
        let value = remote::label(&usual_parent(&top, main).join(name));
        let units = |text: &str| text.encode_utf16().count();
        let selection = [units(&value) - units(name), units(&value)];
        let taken: Vec<_> = trees.iter().map(|tree| tree.path.clone()).collect();
        let check: quick_input::Check = {
            let (taken, top) = (taken.clone(), top.clone());
            Box::new(move |value| {
                let is_taken = taken.contains(&ground::typed(&top, value));
                is_taken.then(|| host::InputValidation {
                    message: format!("A worktree already exists at \"{value}\"."),
                    severity: 2,
                })
            })
        };
        let prompt = "Please provide a worktree path";
        let path = self.input_from(
            prompt,
            "Worktree path".into(),
            value,
            Some(selection),
            Some(check),
        );
        let path = path.await?;
        if path.trim().is_empty() {
            return Err(Stop::Quiet);
        }
        Ok(free(ground::typed(&top, &path), &taken))
    }

    async fn create_worktree(&mut self) -> Step {
        let trees = self.git(|git| git.worktrees()).await?;
        let Source { from, branch } = self.pick_source(&trees).await?;
        let prefix = self.app(|app, _, _| app.branch_rules().prefix)?;
        let name = folder_name(branch.as_ref().unwrap_or(&from), &prefix);
        let path = self.ask_worktree_path(&name, &trees).await?;
        let to = path.clone();
        let done = self.git(move |git| git.add_worktree(&to, branch.as_deref(), &from));
        match done.await {
            Ok(()) => {
                let (root, tree) = (self.root.clone(), path.clone());
                self.app(|app, _, cx| {
                    app.look_again(cx);
                    app.furnish_worktree(&root, tree, cx);
                })?;
                // Mostly nothing else on screen shows it.
                Stop::info(format!(
                    "Created a worktree at \"{}\".",
                    remote::label(&path)
                ))
            }
            Err(Stop::Failed(error)) if error.reason == Reason::InWorktree => {
                self.used_elsewhere(error).await
            }
            Err(error) => Err(error),
        }
    }

    /// Choose one of all worktrees but the one of this folder.
    pub(super) async fn pick_worktree(
        &mut self,
        placeholder: &str,
        with_main: bool,
    ) -> Step<Worktree> {
        let look = self.look()?;
        let mut trees = (self.git(move |git| {
            let mut trees = git.worktrees()?;
            trees.retain(|tree| tree.path != git.top() && (with_main || !tree.main));
            Ok(trees)
        }))
        .await?;
        if trees.is_empty() {
            let text = "This repository has no worktrees.".into();
            return self.nothing(placeholder, text).await;
        }
        let rows = trees.iter().enumerate().map(|(handle, tree)| {
            let branch = tree.branch.strip_prefix("refs/heads/");
            let short = look.short(&tree.commit).to_owned();
            let about = [
                branch.unwrap_or("detached").into(),
                short,
                tree.subject.clone(),
            ];
            host::PickItem {
                handle,
                label: tree.name(),
                glyph: Some(icons::drawn(LIST_TREE)),
                description: Some(ref_rows::joined(&about)),
                detail: Some(remote::label(&tree.path)),
                ..Default::default()
            }
        });
        let (row, _) = self.choose(placeholder, rows.collect()).await?;
        Ok(trees.swap_remove(row))
    }

    async fn delete_worktree(&mut self, path: Option<PathBuf>) -> Step<PathBuf> {
        let tree = match path {
            Some(path) => path,
            None => {
                let placeholder = "Select a worktree to delete";
                self.pick_worktree(placeholder, false).await?.path
            }
        };
        let path = tree.clone();
        let done = self.git(move |git| git.remove_worktree(&path, false)).await;
        match done {
            Err(Stop::Failed(error)) if error.reason == Reason::HasChanges => {}
            done => return done.map(|_| tree),
        }
        let text = format!(
            "The worktree contains modified or untracked files. Do you want to force delete?\n\nWorktree: {}",
            remote::label(&tree)
        );
        self.ask(&text, &["Force Delete"]).await?;
        let path = tree.clone();
        self.git(move |git| git.remove_worktree(&path, true))
            .await?;
        Ok(tree)
    }

    async fn worktree_command(&mut self, id: &str, path: Option<PathBuf>) -> Step {
        match place(id) {
            Some(place) => {
                let path = match path {
                    Some(path) => path,
                    None => {
                        let placeholder = "Select a worktree to open";
                        self.pick_worktree(placeholder, true).await?.path
                    }
                };
                self.open_folder(path, place)
            }
            None if id == "git.createWorktree" => self.create_worktree().await,
            None => {
                let gone = self.delete_worktree(path).await?;
                self.app(|app, _, cx| {
                    app.leave_repositories(&[gone]);
                    app.look_again(cx);
                })
            }
        }
    }
}

/// What a new worktree could not get. The first reason is enough to go on.
fn missed(reasons: &[String], what: impl FnOnce(usize) -> String) -> Option<String> {
    let first = reasons.first()?;
    Some(format!("Failed to {}. {first}", what(reasons.len())))
}

impl Workbench {
    /// Bring what the settings want a new worktree to have, and then offer the
    /// tasks for it. Nobody waits for that.
    pub(super) fn furnish_worktree(&mut self, root: &Path, tree: PathBuf, cx: &mut Context<Self>) {
        let patterns = |name: &str| {
            let list = self.settings.at(Some(root), &format!("git.{name}"), "");
            let list = list.as_array().into_iter().flatten();
            list.filter_map(|line| line.as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        };
        let wanted = Wanted {
            copied: patterns("worktreeIncludeFiles"),
            shared: patterns("worktreeSymlinkFolders"),
        };
        let (from, to) = (root.to_owned(), tree.clone());
        let work = cx.background_spawn(async move { Tool::new(&from)?.furnish(&to, &wanted) });
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |app, cx| {
                let texts = match done {
                    Ok(done) => [
                        missed(&done.links, |count| {
                            format!("create {count} worktree folder symlink(s)")
                        }),
                        missed(&done.copies, |count| {
                            format!("copy {count} folder(s)/file(s) to the worktree")
                        }),
                    ],
                    Err(error) => {
                        let what = |_| "set up the worktree".into();
                        [missed(&[error.text()], what), None]
                    }
                };
                for text in texts.into_iter().flatten() {
                    app.message("warn", text, cx);
                }
                app.offer_worktree_tasks(tree, cx);
            });
        })
        .detach();
    }

    /// Extensions can name a worktree that is not open.
    pub(super) fn worktree_command(
        &mut self,
        id: &str,
        path: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = id.to_owned();
        self.git_flow(w, cx, async move |flow| {
            flow.worktree_command(&id, path).await
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_worktree_has_the_name_of_its_branch() {
        assert_eq!(folder_name("me/fix/it", "me/"), "fix-it");
        assert_eq!(folder_name("fix/it", ""), "fix-it");
        assert_eq!(folder_name("origin/main", "me/"), "origin-main");
        let own = Path::new("/work/app");
        let beside = Path::new("/work/app.worktrees");
        assert_eq!(usual_parent(own, None), beside);
        assert_eq!(usual_parent(own, Some(own)), beside);
        // From one worktree to the next.
        assert_eq!(usual_parent(&beside.join("one"), Some(own)), beside);
    }

    #[test]
    fn a_taken_folder_gets_a_number() {
        let taken = ["/w/a", "/w/a-1"].map(PathBuf::from);
        assert_eq!(free("/w/b".into(), &taken), Path::new("/w/b"));
        assert_eq!(free("/w/a".into(), &taken), Path::new("/w/a-2"));
    }
}
