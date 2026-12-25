//! Stage, unstage and discard whole files.
use super::*;
use crate::workbench::explorer::MOVE_TO_TRASH;
use flow::{Flow, Step, Stop};
use groups::{CHANGES, MERGE, STAGED, UNTRACKED};
use repository::Move;
use std::io::BufRead;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Act {
    Stage,
    Unstage,
    Discard,
}

/// What the menu of a row does with it.
pub(in crate::workbench) const ROW_STAGE: &str = "codeGPUI.git.stageRow";
const ROW_UNSTAGE: &str = "codeGPUI.git.unstageRow";
const ROW_DISCARD: &str = "codeGPUI.git.discardRow";
pub(in crate::workbench) const ROW_CHANGES: &str = "codeGPUI.git.openRowChanges";
pub(in crate::workbench) const ROW_FILE: &str = "codeGPUI.git.openRowFile";

impl Act {
    pub fn title(self) -> &'static str {
        match self {
            Self::Stage => "Stage Changes",
            Self::Unstage => "Unstage Changes",
            Self::Discard => "Discard Changes",
        }
    }

    /// The command that extensions and settings know.
    pub fn command(self) -> &'static str {
        match self {
            Self::Stage => "git.stage",
            Self::Unstage => "git.unstage",
            Self::Discard => "git.clean",
        }
    }

    pub fn row_command(self) -> &'static str {
        match self {
            Self::Stage => ROW_STAGE,
            Self::Unstage => ROW_UNSTAGE,
            Self::Discard => ROW_DISCARD,
        }
    }
}

/// What can be done with the files of a group. The last one is the usual one.
pub(in crate::workbench) fn acts_on(group: usize) -> &'static [Act] {
    match group {
        STAGED => &[Act::Unstage],
        MERGE => &[Act::Stage],
        _ => &[Act::Discard, Act::Stage],
    }
}

/// Which files a command is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    /// Those of the selected row, or the one in the editor.
    Chosen,
    All,
    Tracked,
    Untracked,
    Merge,
}

fn parse(id: &str) -> Option<(Act, Which)> {
    use {Act::*, Which::*};
    Some(match id {
        "git.stage" | "git.stageFile" => (Stage, Chosen),
        "git.stageAll" => (Stage, All),
        "git.stageAllTracked" => (Stage, Tracked),
        "git.stageAllUntracked" => (Stage, Untracked),
        "git.stageAllMerge" => (Stage, Merge),
        "git.unstage" | "git.unstageFile" => (Unstage, Chosen),
        "git.unstageAll" => (Unstage, All),
        "git.clean" => (Discard, Chosen),
        "git.cleanAll" => (Discard, All),
        "git.cleanAllTracked" => (Discard, Tracked),
        "git.cleanAllUntracked" => (Discard, Untracked),
        _ => return None,
    })
}

pub(super) fn handles(id: &str) -> bool {
    parse(id).is_some()
}

/// How long the lines are that Git writes around both sides of a conflict.
const MARKER: usize = 7;
/// They are longer in a file that both sides have renamed.
pub(super) const RENAMED_MARKER: usize = 8;

fn is_marker(line: &[u8], size: usize) -> bool {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let Some(sign) = line.first() else {
        return false;
    };
    let rest = &line[line.iter().take_while(|&char| char == sign).count()..];
    line.len() - rest.len() == size
        && match sign {
            b'=' => rest.is_empty(),
            b'<' | b'>' => rest.first().is_some_and(u8::is_ascii_whitespace),
            _ => false,
        }
}

pub(super) fn has_markers(path: &Path, size: usize) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut file = std::io::BufReader::new(file);
    let mut line = vec![];
    while file
        .read_until(b'\n', &mut line)
        .is_ok_and(|count| count > 0)
    {
        if is_marker(&line, size) {
            return true;
        }
        line.clear();
    }
    false
}

pub(super) fn conflicts_question(count: usize, first: &str) -> String {
    if count > 1 {
        format!("Are you sure you want to stage {count} files with merge conflicts?")
    } else {
        format!("Are you sure you want to stage {first} with merge conflicts?")
    }
}

/// The question about files that Git does not know, and the button for them.
fn untracked_question(count: usize, first: &str, trash: bool) -> (String, String) {
    let one = count == 1;
    let mut text = if one {
        format!("Are you sure you want to DELETE the following untracked file: '{first}'?")
    } else {
        format!("Are you sure you want to DELETE the {count} untracked files?")
    };
    let these = if one { "this file" } else { "these files" };
    if trash {
        let bin = if cfg!(windows) {
            "Recycle Bin"
        } else {
            "Trash"
        };
        text += &format!("\n\nYou can restore {these} from the {bin}.");
        return (text, MOVE_TO_TRASH.into());
    }
    let these = if one { "This file" } else { "These files" };
    text += &format!("\n\nThis is IRREVERSIBLE!\n{these} will be FOREVER LOST if you proceed.");
    (text, delete(count))
}

fn delete(count: usize) -> String {
    if count == 1 {
        "Delete File".into()
    } else {
        format!("Delete All {count} Files")
    }
}

const LOST: &str =
    "This is IRREVERSIBLE!\nYour current working set will be FOREVER LOST if you proceed.";

fn tracked_question(count: usize, first: &str, all_deleted: bool) -> (String, String) {
    match (all_deleted, count) {
        (true, 1) => (
            format!("Are you sure you want to restore '{first}'?"),
            "Restore File".into(),
        ),
        (true, _) => (
            format!("Are you sure you want to restore ALL {count} files?"),
            format!("Restore All {count} Files"),
        ),
        (false, 1) => (
            format!("Are you sure you want to discard changes in '{first}'?"),
            "Discard File".into(),
        ),
        (false, _) => (
            format!("Are you sure you want to discard ALL changes in {count} files?\n\n{LOST}"),
            format!("Discard All {count} Files"),
        ),
    }
}

/// Both kinds at once. The first button leaves the untracked files alone.
fn mixed_question(untracked: &str, tracked: &[Change], count: usize) -> (String, [String; 2]) {
    let many = tracked.len();
    let (question, button) = if many == 1 {
        let first = name(&tracked[0].path);
        (
            format!("Are you sure you want to discard changes in '{first}'?"),
            "Discard 1 Tracked File".into(),
        )
    } else {
        (
            format!("Are you sure you want to discard ALL changes in {many} files?"),
            format!("Discard All {many} Tracked Files"),
        )
    };
    let text = format!("{untracked}\n\n{question}\n\n{LOST}");
    (text, [button, format!("Discard All {count} Files")])
}

fn paths(changes: &[Change]) -> Vec<PathBuf> {
    changes.iter().map(|change| change.path.clone()).collect()
}

impl Flow {
    async fn stage(&mut self, changes: Vec<Change>) -> Step {
        let (merge, mut rest): (Vec<_>, Vec<_>) =
            changes.into_iter().partition(|change| change.conflict);
        let (deleted, merge): (Vec<_>, Vec<_>) = merge
            .into_iter()
            .partition(|change| matches!(change.status.as_str(), "UD" | "DU"));
        let looked = self.git(move |_| {
            let is_open = |change: &Change| {
                !matches!(change.status.as_str(), "UU" | "AA") || has_markers(&change.path, MARKER)
            };
            Ok(merge.into_iter().partition::<Vec<_>, _>(is_open))
        });
        let (open, solved) = looked.await?;
        if let Some(first) = open.first() {
            let text = conflicts_question(open.len(), &name(&first.path));
            self.ask(&text, &["Yes"]).await?;
        }
        for change in deleted {
            self.stage_deletion(&change).await?;
        }
        rest.extend(solved);
        rest.extend(open);
        let paths = paths(&rest);
        let done = paths.clone();
        self.git(move |git| git.add(&paths, false)).await?;
        self.foresee(|git| git.foresee(Move::Stage, &done))?;
        self.close_diffs(&[], &done)
    }

    /// One side has changed the file, and the other one has deleted it.
    async fn stage_deletion(&mut self, change: &Change) -> Step {
        let file = name(&change.path);
        let (text, keep) = if change.status == "UD" {
            (
                format!("File \"{file}\" was deleted by them and modified by us."),
                "Keep Our Version",
            )
        } else {
            (
                format!("File \"{file}\" was deleted by us and modified by them."),
                "Keep Their Version",
            )
        };
        let text = format!("{text}\n\nWhat would you like to do?");
        let deletes = self.ask(&text, &[keep, "Delete File"]).await? == 1;
        self.wrote_files |= deletes;
        let paths = [change.path.clone()];
        self.git(move |git| {
            if deletes {
                git.remove(&paths)
            } else {
                git.add(&paths, false)
            }
        })
        .await
    }

    async fn unstage(&mut self, changes: Vec<Change>) -> Step {
        let done = paths(&changes);
        // The old name of a file goes back too, or it would stay deleted.
        let renamed = changes.iter().filter(|change| change.status == "R");
        let old = renamed.filter_map(|change| change.from.clone());
        let paths: Vec<_> = done.iter().cloned().chain(old).collect();
        self.git(move |git| git.unstage(Some(&paths))).await?;
        self.foresee(|git| git.foresee(Move::Unstage, &done))?;
        self.close_diffs(&done, &[])
    }

    async fn discard(&mut self, changes: Vec<Change>) -> Step {
        let count = changes.len();
        let (mut untracked, tracked): (Vec<_>, Vec<_>) =
            changes.into_iter().partition(Change::is_untracked);
        let trash = self.is_on("discardUntrackedChangesToTrash")?;
        let first = |changes: &[Change]| changes.first().map(|change| name(&change.path));
        if untracked.is_empty() {
            let all_deleted = tracked.iter().all(|change| change.status == "D");
            let first = first(&tracked).ok_or(Stop::Quiet)?;
            let (text, button) = tracked_question(count, &first, all_deleted);
            self.ask(&text, &[&button]).await?;
        } else {
            let first = first(&untracked).unwrap_or_default();
            let (text, button) = untracked_question(untracked.len(), &first, trash);
            if tracked.is_empty() {
                self.ask(&text, &[&button]).await?;
            } else {
                let (text, [some, all]) = mixed_question(&text, &tracked, count);
                if self.ask(&text, &[&some, &all]).await? == 0 {
                    untracked.clear();
                }
            }
        }
        self.wrote_files = true;
        let done = [paths(&untracked), paths(&tracked)].concat();
        let untracked = paths(&untracked);
        self.delete(untracked.clone(), trash).await?;
        self.app(|app, w, cx| {
            for path in untracked.iter().filter(|path| !path.exists()) {
                // Text that nobody has saved is still worth keeping.
                if app.index(path).is_some_and(|ix| !app.tabs[ix].dirty()) {
                    app.close_deleted(path, w, cx);
                }
            }
        })?;
        let tracked = paths(&tracked);
        self.git(move |git| git.restore(&tracked)).await?;
        self.foresee(|git| git.foresee(Move::Discard, &done))?;
        self.close_diffs(&[], &done)
    }

    async fn delete(&mut self, paths: Vec<PathBuf>, trash: bool) -> Step {
        if paths.is_empty() {
            return Ok(());
        }
        if trash {
            let (root, files) = (self.root.clone(), paths.clone());
            let failed = self.git(move |_| {
                let trash = |path: &PathBuf| workspace::operations::trash(&root, path);
                Ok(files.iter().any(|path| trash(path).is_err()))
            });
            if !failed.await? {
                return Ok(());
            }
            let bin = if cfg!(windows) {
                "Recycle Bin"
            } else {
                "Trash"
            };
            let text = format!(
                "Failed to delete using the {bin}. Do you want to permanently delete instead?"
            );
            self.ask(&text, &[&delete(paths.len())]).await?;
        }
        self.git(move |git| {
            let left: Vec<_> = paths.into_iter().filter(|path| path.exists()).collect();
            git.delete_untracked(&left)
        })
        .await
    }

    /// Comparisons of these files say nothing any more. The first ones are
    /// those of what was staged.
    pub(super) fn close_diffs(&mut self, staged: &[PathBuf], changed: &[PathBuf]) -> Step {
        self.app(|app, w, cx| {
            if !app.git_setting_on("closeDiffOnOperation") {
                return;
            }
            for ix in (0..app.tabs.len()).rev() {
                let shown = match &app.tabs[ix] {
                    Tab::Diff(editor, _) => editor.git.iter().cloned().collect(),
                    Tab::Changes(page) => page.git_files(),
                    _ => vec![],
                };
                let is_done = |(path, is_staged): &(PathBuf, bool)| {
                    let done = if *is_staged { staged } else { changed };
                    done.contains(path)
                };
                if !shown.is_empty() && shown.iter().all(is_done) {
                    app.close(ix, w, cx);
                }
            }
        })
    }

    /// The same changes as Git sees them now.
    fn still(&mut self, wanted: &[(PathBuf, bool)]) -> Step<Vec<Change>> {
        let is_wanted = |change: &Change| {
            let mut wanted = wanted.iter();
            wanted.any(|(path, staged)| change.path == *path && change.staged == *staged)
        };
        let mut changes = self.changes()?;
        changes.retain(is_wanted);
        Ok(changes)
    }

    pub(super) async fn act(&mut self, act: Act, wanted: &[(PathBuf, bool)]) -> Step {
        let changes = self.still(wanted)?;
        if changes.is_empty() {
            return Ok(());
        }
        match act {
            Act::Stage => self.stage(changes).await,
            Act::Unstage => self.unstage(changes).await,
            Act::Discard => self.discard(changes).await,
        }
    }

    pub(super) async fn discard_all(&mut self) -> Step {
        self.act_on_all(Act::Discard, Which::All).await
    }

    async fn act_on_all(&mut self, act: Act, which: Which) -> Step {
        let untracked = self.app(|app, _, _| app.untracked())?;
        let mixed = untracked == groups::Untracked::Mixed;
        let changes = self.changes()?;
        let some = |fits: &dyn Fn(usize, &Change) -> bool| -> Vec<Change> {
            let fits = |change: &&Change| {
                groups::group(change, untracked).is_some_and(|group| fits(group, change))
            };
            changes.iter().filter(fits).cloned().collect()
        };
        let tracked = some(&|group, change| group == CHANGES && !change.is_untracked());
        let new = some(&|_, change| change.is_untracked());
        match (act, which) {
            (Act::Stage, Which::All) if !(tracked.is_empty() && new.is_empty()) => {
                let done = [paths(&tracked), paths(&new)].concat();
                self.git(move |git| git.add_all(!mixed)).await?;
                let staged = if mixed { &done } else { &paths(&tracked) };
                self.foresee(|git| git.foresee(Move::Stage, staged))?;
                self.close_diffs(&[], &done)
            }
            (Act::Stage, Which::Tracked) => self.stage(tracked).await,
            (Act::Stage, Which::Untracked) => self.stage(new).await,
            (Act::Stage, Which::Merge) => self.stage(some(&|group, _| group == MERGE)).await,
            (Act::Unstage, _) => {
                let done = paths(&some(&|group, _| group == STAGED));
                self.git(|git| git.unstage(None)).await?;
                self.foresee(|git| git.foresee(Move::Unstage, &done))?;
                self.close_diffs(&done, &[])
            }
            (Act::Discard, Which::All) => {
                let all = some(&|group, _| group == CHANGES);
                if all.is_empty() {
                    return Ok(());
                }
                self.discard(all).await
            }
            (Act::Discard, Which::Tracked) if !tracked.is_empty() => self.discard(tracked).await,
            (Act::Discard, Which::Untracked) if !new.is_empty() => self.discard(new).await,
            _ => Ok(()),
        }
    }
}

impl Workbench {
    /// Stage, unstage or discard files of the list.
    pub(in crate::workbench) fn act_on_changes(
        &mut self,
        act: Act,
        wanted: Vec<(PathBuf, bool)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !wanted.is_empty() {
            self.git_flow(w, cx, async move |flow| flow.act(act, &wanted).await);
        }
    }

    /// The files below a folder in one group, or a single one.
    pub(in crate::workbench) fn changes_below(
        &self,
        group: usize,
        path: &Path,
    ) -> Vec<(PathBuf, bool)> {
        let mut wanted = vec![];
        for change in self.changes_in(group, path) {
            wanted.push((change.path.clone(), change.staged));
            // One row stands for all names of a file that both sides renamed.
            if let Some(rename) = self.git.rename_for(change).filter(|rename| rename.both()) {
                let names = rename.paths().filter(|name| *name != change.path);
                wanted.extend(names.map(|name| (name.to_owned(), change.staged)));
            }
        }
        wanted
    }

    pub(in crate::workbench) fn changes_in(
        &self,
        group: usize,
        path: &Path,
    ) -> impl Iterator<Item = &Change> {
        let grouping = self.grouping();
        let changes = self.git.changes.iter();
        changes
            .filter(move |change| grouping(change) == Some(group) && change.path.starts_with(path))
    }

    /// A command from the menu of the selected row.
    pub(in crate::workbench) fn change_row_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use changes::Key::{File, Folder};
        if !self.enter_selected(w, cx) {
            return;
        }
        let Some(File(group, path) | Folder(group, path)) = self.changes.selected.clone() else {
            return;
        };
        let act = match id {
            ROW_STAGE => Act::Stage,
            ROW_UNSTAGE => Act::Unstage,
            ROW_DISCARD => Act::Discard,
            files::ROW_IGNORE => {
                return self.git_flow(w, cx, async move |flow| flow.ignore(path).await);
            }
            _ => {
                let grouping = self.grouping();
                let mut changes = self.git.changes.iter();
                let is_it = |c: &&Change| c.path == path && grouping(c) == Some(group);
                let Some(change) = changes.find(is_it).cloned() else {
                    return;
                };
                drop(grouping);
                match id {
                    ROW_CHANGES => self.compare_change(change, false, w, cx),
                    files::ROW_HEAD => self.open_head(change, w, cx),
                    _ => self.open_change(&change, w, cx),
                }
                return;
            }
        };
        if self.require_trust(cx) {
            self.act_on_changes(act, self.changes_below(group, &path), w, cx);
        }
    }

    pub(super) fn staging_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some((act, which)) = parse(id) else {
            return;
        };
        if which != Which::Chosen {
            return self.git_flow(w, cx, async move |flow| flow.act_on_all(act, which).await);
        }
        let Some((path, shows_staged)) = self.changed_file() else {
            return;
        };
        if act == Act::Discard && shows_staged {
            // Nothing in the working tree belongs to that comparison.
            return;
        }
        if !self.enter_around(&path, w, cx) {
            return;
        }
        let staged = act == Act::Unstage;
        self.git_flow(w, cx, async move |flow| {
            let mut changes = flow.changes()?.into_iter();
            if !changes.any(|change| change.path == path && change.staged == staged) {
                return Stop::info(if staged {
                    "No staged changes for this file."
                } else {
                    "No unstaged changes for this file."
                });
            }
            flow.act(act, &[(path, staged)]).await
        });
    }

    /// The same for a file that an extension names.
    pub(super) fn stage_named(
        &mut self,
        id: &str,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let act = parse(id).filter(|(_, which)| *which == Which::Chosen);
        if let Some((act, _)) = act {
            let wanted = vec![(path.to_owned(), act == Act::Unstage)];
            self.act_on_changes(act, wanted, w, cx);
        }
        act.is_some()
    }

    /// What the buttons and the menu of a group do.
    pub(in crate::workbench) fn group_actions(
        &self,
        group: usize,
    ) -> Vec<(&'static str, &'static str, Act)> {
        use Act::*;
        let mixed = self.untracked() == groups::Untracked::Mixed;
        match group {
            STAGED => vec![("git.unstageAll", "Unstage All Changes", Unstage)],
            MERGE => vec![("git.stageAllMerge", "Stage All Merge Changes", Stage)],
            UNTRACKED => vec![
                (
                    "git.cleanAllUntracked",
                    "Discard All Untracked Changes",
                    Discard,
                ),
                (
                    "git.stageAllUntracked",
                    "Stage All Untracked Changes",
                    Stage,
                ),
            ],
            _ if mixed => vec![
                ("git.cleanAll", "Discard All Changes", Discard),
                ("git.stageAll", "Stage All Changes", Stage),
            ],
            _ => vec![
                (
                    "git.cleanAllTracked",
                    "Discard All Tracked Changes",
                    Discard,
                ),
                ("git.stageAllTracked", "Stage All Tracked Changes", Stage),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_markers_count() {
        for line in [
            "<<<<<<< HEAD\n",
            "=======\r\n",
            ">>>>>>> topic",
            "<<<<<<<\tx",
        ] {
            assert!(is_marker(line.as_bytes(), MARKER), "{line:?}");
            assert!(!is_marker(line.as_bytes(), RENAMED_MARKER), "{line:?}");
            let longer = format!("{}{line}", &line[..1]);
            assert!(is_marker(longer.as_bytes(), RENAMED_MARKER), "{line:?}");
        }
        for line in [
            "<<<<<<<",
            "<<<<<<<<",
            "======= x",
            " =======",
            "========",
            "",
        ] {
            assert!(!is_marker(line.as_bytes(), MARKER), "{line:?}");
        }
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "one\n=======\ntwo").unwrap();
        assert!(has_markers(file.path(), MARKER));
        std::fs::write(file.path(), "one\n").unwrap();
        assert!(!has_markers(file.path(), MARKER));
        assert!(!has_markers(Path::new("missing"), MARKER));
    }

    #[test]
    fn questions_say_what_would_be_lost() {
        let (text, button) = untracked_question(1, "a.txt", false);
        assert_eq!(
            text,
            "Are you sure you want to DELETE the following untracked file: 'a.txt'?\n\nThis is IRREVERSIBLE!\nThis file will be FOREVER LOST if you proceed."
        );
        assert_eq!(button, "Delete File");
        let (text, button) = untracked_question(2, "a.txt", true);
        assert!(text.starts_with("Are you sure you want to DELETE the 2 untracked files?\n\nYou can restore these files from the "));
        assert_eq!(button, MOVE_TO_TRASH);
        assert_eq!(untracked_question(3, "", false).1, "Delete All 3 Files");

        let ask = |count, deleted| tracked_question(count, "a.txt", deleted);
        assert_eq!(
            ask(1, false).0,
            "Are you sure you want to discard changes in 'a.txt'?"
        );
        assert!(ask(2, false).0.ends_with(LOST));
        assert_eq!(ask(2, false).1, "Discard All 2 Files");
        assert_eq!(ask(1, true).1, "Restore File");
        assert_eq!(
            ask(4, true).0,
            "Are you sure you want to restore ALL 4 files?"
        );
        assert!(conflicts_question(1, "a.txt").contains("stage a.txt with"));
        assert!(conflicts_question(2, "a.txt").contains("stage 2 files with"));
    }

    #[test]
    fn commands_know_their_files() {
        assert_eq!(parse("git.cleanAll"), Some((Act::Discard, Which::All)));
        assert_eq!(parse("git.stageAllMerge"), Some((Act::Stage, Which::Merge)));
        assert!(!handles("git.stageChange") && !handles("git.cleanAllMerge"));
    }
}
