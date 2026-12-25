//! Take what somebody has changed in a worktree to the main folder of its
//! repository.
use super::*;
use flow::{Flow, Step, Stop};
use repository::{discovery::Kind, tool::Reason};
use std::collections::BTreeSet;

pub(super) const MIGRATE: &str = "git.migrateWorktreeChanges";

/// Names of files that a list shows before it only counts them.
const MOST: usize = 5;

fn clash(root: &Path, files: &[PathBuf]) -> String {
    let names = files.iter().take(MOST);
    let names: Vec<_> = names.map(|file| ground::part(root, file)).collect();
    let rest = match files.len().saturating_sub(MOST) {
        0 => String::new(),
        1 => "\n and 1 more file...".into(),
        count => format!("\n and {count} more files..."),
    };
    format!(
        "Your local changes to the following files would be overwritten by merge:\n {}{rest}\n\nPlease stage, commit, or stash your changes in the repository before migrating changes.",
        names.join("\n ")
    )
}

fn head(repo: &Repository) -> &str {
    repo.own_branch().unwrap_or(repo.head())
}

impl Flow {
    async fn migrate(&mut self) -> Step {
        let trees = self.git(|git| {
            let mut trees = git.worktrees()?;
            trees.retain(|tree| !tree.main && tree.path != git.top());
            Ok(trees)
        });
        let mut trees = trees.await?;
        let tree = match trees.len() {
            1 => trees.swap_remove(0),
            _ => {
                let placeholder = "Select a worktree to migrate changes from";
                self.pick_worktree(placeholder, false).await?
            }
        };
        // The one of another computer has its real path already.
        let from = workspace::canonicalize(&tree.path).unwrap_or(tree.path);
        let (root, reading) = (from.clone(), self.app(|app, _, _| app.reading(&from))?);
        let load = self.background(async move { Repository::load_as(&root, reading) });
        let there = load.await;
        if let Some(error) = there.error {
            return Err(Stop::Say("error", error));
        }
        if there.changes.is_empty() {
            return Stop::info("There are no changes in the selected worktree to migrate.");
        }
        let top = self.git(|git| Ok(git.top().to_owned())).await?;
        let own = self.changes()?;
        let own = own.iter().filter(|change| !change.staged);
        let own: BTreeSet<_> = own
            .filter_map(|change| change.path.strip_prefix(&top).ok())
            .collect();
        let changed: BTreeSet<_> = (there.changes.iter())
            .filter_map(|change| change.path.strip_prefix(&from).ok())
            .collect();
        let both: Vec<_> = changed.intersection(&own).map(PathBuf::from).collect();
        if !both.is_empty() {
            return Err(Stop::Say("error", clash(&top, &both)));
        }
        let text = "Proceed with migrating changes to the current repository?\n\nThis will apply the worktree's changes to this repository and discard changes in the worktree.\nThis is IRREVERSIBLE!";
        self.ask(text, &["Proceed"]).await?;
        let to = self.app(|app, _, _| head(&app.git).to_owned())?;
        let name = format!("migration:{}-{to}", head(&there));
        self.wrote_files = true;
        let done = self.git(move |git| git.take_changes(&from, &name)).await;
        self.app(|app, _, cx| app.look_again(cx))?;
        match done {
            Err(Stop::Failed(error)) if error.reason == Reason::StashConflict => Stop::warn(
                "There are merge conflicts from migrating changes. Please resolve them before committing.",
            ),
            done => done,
        }
    }
}

impl Workbench {
    pub(super) fn migrate_changes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let shown = self
            .repositories
            .shown
            .and_then(|id| self.repositories.get(id));
        if let Some(place) = shown.map(|known| &known.place)
            && place.kind == Kind::Worktree
        {
            let Some(main) = self.main_of(&place.root) else {
                let text = "Open the repository that this worktree belongs to first.";
                return self.message("info", text, cx);
            };
            self.show_repository(repositories::Id::Git(main), w, cx);
        }
        self.git_flow(w, cx, async |flow| flow.migrate().await);
    }
}

#[test]
fn a_long_list_of_files_is_counted() {
    let files = |count| -> Vec<PathBuf> {
        (0..count)
            .map(|ix| PathBuf::from(format!("{ix}.txt")))
            .collect()
    };
    let clash = |files: &[PathBuf]| clash(Path::new("/work"), files);
    assert!(clash(&files(2)).contains("merge:\n 0.txt\n 1.txt\n\nPlease"));
    assert!(clash(&files(6)).contains("\n 4.txt\n and 1 more file...\n\nPlease"));
    assert!(clash(&files(9)).contains("\n and 4 more files...\n\n"));
}
