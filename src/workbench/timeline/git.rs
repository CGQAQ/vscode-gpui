//! What is staged or changed but in no commit yet, and what the menu of a
//! row of Git does.
use super::{compare::Version, *};
use crate::workbench::{locale::say, menus::items::Row as Entry};
use gpui::ClipboardItem;
use source_control::Change;

pub(in crate::workbench) const COMMANDS: [(&str, &str); 6] = [
    ("git.timeline.openDiff", "Open Changes"),
    ("git.timeline.viewCommit", "Open Commit"),
    ("git.timeline.compareWithSelected", "Compare with Selected"),
    ("git.timeline.selectForCompare", "Select for Compare"),
    ("git.timeline.copyCommitId", "Copy Commit Hash"),
    ("git.timeline.copyCommitMessage", "Copy Commit Message"),
];

/// A change of the file that is in no commit yet.
#[derive(Clone, PartialEq)]
pub(in crate::workbench) struct Open {
    pub change: Change,
    pub time: i64,
}

impl Open {
    pub fn title(&self) -> &'static str {
        match self.change.staged {
            true => "Staged Changes",
            false => "Uncommitted Changes",
        }
    }
}

/// An entry of the menu, with the row that it belongs to.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct GitRow {
    id: &'static str,
    version: u64,
    index: usize,
}

fn now() -> i64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.unwrap_or_default().as_millis() as i64
}

impl Timeline {
    /// The row that says what is staged keeps its time while it is the same.
    pub(super) fn show_open(&mut self, changes: Vec<Change>) {
        let shown = self.rows.iter().filter_map(|row| match row {
            Row::Open(open) => Some(open),
            _ => None,
        });
        let shown: Vec<_> = shown.cloned().collect();
        if shown.iter().map(|open| &open.change).eq(&changes) {
            return;
        }
        let rows = changes.into_iter().map(|change| {
            let same = |open: &&Open| open.change.staged && open.change == change;
            let time = shown.iter().find(same).map_or_else(now, |open| open.time);
            Row::Open(Open { change, time })
        });
        let open: Vec<_> = rows.collect();
        self.change(|rows| {
            rows.retain(|row| !matches!(row, Row::Open(_)));
            rows.splice(0..0, open);
        });
    }

    /// Whether the menu of a row can compare it with an earlier choice.
    fn compares_with_chosen(&self) -> bool {
        let chosen = self.chosen.as_ref();
        chosen.is_some_and(|(path, _)| self.path() == Some(path))
    }

    /// What the menu of a commit has, or of changes that are in none yet, in
    /// the groups of the Git extension. All files of the commit can only show
    /// if its repository is open.
    pub(in crate::workbench) fn git_rows(&self, index: usize, opens: bool) -> Vec<Entry> {
        let is_commit = match self.rows.get(index) {
            Some(Row::Commit(_)) => true,
            Some(Row::Open(_)) => false,
            _ => return vec![],
        };
        if self.selection.many() && self.selection.contains(index) {
            return vec![];
        }
        let entries = COMMANDS.into_iter().filter_map(|(id, title)| {
            let (place, fits) = match id {
                "git.timeline.openDiff" => (("1_actions", 1.), true),
                "git.timeline.viewCommit" => (("1_actions", 2.), is_commit && opens),
                "git.timeline.compareWithSelected" => {
                    (("3_compare", 1.), self.compares_with_chosen())
                }
                "git.timeline.selectForCompare" => (("3_compare", 2.), true),
                "git.timeline.copyCommitId" => (("5_copy", 1.), is_commit),
                _ => (("5_copy", 2.), is_commit),
            };
            let version = self.version;
            fits.then(|| Entry {
                place,
                title: say(title).into(),
                action: Box::new(GitRow { id, version, index }),
                enabled: true,
                checked: false,
            })
        });
        entries.collect()
    }
}

impl Workbench {
    /// Show what is staged now, and what is not if the settings want it.
    pub(super) fn sync_open_changes(&mut self) {
        let Some(path) = self.timeline.path() else {
            return;
        };
        let found = || {
            let known = self.repositories.around(path)?;
            let git = self.state_of(known);
            // Git has to say so itself, or there is nothing to compare.
            if git.foreseen {
                return None;
            }
            let root = &known.place.root;
            let setting = |name: &str| self.settings.at(Some(root), name, "");
            let uncommitted = *setting("git.timeline.showUncommitted") == true;
            let mixed = !matches!(
                setting("git.untrackedChanges").as_str(),
                Some("separate" | "hidden")
            );
            let of_file =
                |change: &&Change| change.path.as_os_str() == path.as_os_str() && !change.conflict;
            let changes = git.changes.iter().filter(of_file);
            let mut changes: Vec<_> = changes
                .filter(|change| change.staged || uncommitted)
                .filter(|change| change.status != "U" || mixed)
                .cloned()
                .collect();
            changes.sort_by_key(|change| change.staged);
            Some(changes)
        };
        if let Some(changes) = found() {
            self.timeline.show_open(changes);
        }
    }

    pub(super) fn open_open_change(
        &mut self,
        change: Change,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.scm.active.is_some() || !self.git.changes.contains(&change) {
            let known = self.repositories.around(&change.path);
            let Some(id) = known.map(|known| known.id) else {
                return;
            };
            self.show_repository(source_control::repositories::Id::Git(id), w, cx);
        }
        self.compare_change(change, false, w, cx);
    }

    pub(in crate::workbench) fn run_git_row(
        &mut self,
        action: &GitRow,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action.version == self.timeline.version {
            self.act_on_git_row(action.id, action.index, w, cx);
        }
    }

    /// The same for the row that has the focus.
    pub(in crate::workbench) fn git_row_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.timeline.selection.focus {
            Some(index) => self.act_on_git_row(id, index, w, cx),
            None => self.message("info", "Select a commit in the Timeline first.", cx),
        }
    }

    fn act_on_git_row(&mut self, id: &str, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.require_trust(cx) || self.timeline_target() != self.timeline.target {
            return;
        }
        let state = &self.timeline;
        let Some(row @ (Row::Commit(_) | Row::Open(_))) = state.rows.get(index) else {
            return;
        };
        let (Some(version), Some(path)) = (Version::of(row), state.path()) else {
            return;
        };
        let path = path.to_owned();
        match (id, row) {
            ("git.timeline.openDiff", _) => {
                let version = state.version;
                self.open_timeline_item(version, index, w, cx);
            }
            ("git.timeline.viewCommit", Row::Commit(_)) => {
                if let Some(commit) = self.timeline_commit(index) {
                    self.open_commit(commit, w, cx);
                }
            }
            ("git.timeline.selectForCompare", _) => {
                self.timeline.chosen = Some((path, version));
                cx.notify();
            }
            ("git.timeline.compareWithSelected", _) => {
                if state.compares_with_chosen()
                    && let Some((_, chosen)) = state.chosen.clone()
                {
                    let chosen = state.version_now(chosen);
                    self.compare_versions([chosen, version], true, w, cx);
                }
            }
            ("git.timeline.copyCommitId", Row::Commit(commit)) => {
                clipboard::put(ClipboardItem::new_string(commit.hash.clone()), cx);
            }
            ("git.timeline.copyCommitMessage", Row::Commit(commit)) => {
                clipboard::put(ClipboardItem::new_string(commit.message.clone()), cx);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_belongs_to_the_rows_that_were_there() {
        let row = |version| GitRow {
            id: COMMANDS[0].0,
            version,
            index: 1,
        };
        assert!(row(1) == row(1) && row(1) != row(2));
        // Two titles would be the same entry for somebody who reads them.
        let titles: std::collections::BTreeSet<_> =
            COMMANDS.iter().map(|(_, title)| title).collect();
        assert_eq!(titles.len(), COMMANDS.len());
    }
}
