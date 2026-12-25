//! The settings of Git: their rows on the settings page, and what they say
//! for the open folder.
use super::*;
use host::{Preference, PreferenceCollection};

pub(super) fn row(key: &str, title: &str, help: &str, default: Value) -> Preference {
    Preference {
        key: format!("git.{key}"),
        title: format!("Git · {title}"),
        help: help.into(),
        kind: match default {
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::Object(_) => "object",
            _ => "native",
        }
        .into(),
        scope: "resource".into(),
        choices: match default {
            Value::Bool(_) => vec![json!(true), json!(false)],
            _ => vec![],
        },
        default,
        ..Default::default()
    }
}

/// For one that is the same in every folder of the window.
pub(super) fn everywhere(row: Preference) -> Preference {
    Preference {
        scope: "window".into(),
        ..row
    }
}

pub(super) fn switch(key: &str, title: &str, help: &str) -> Preference {
    row(key, title, help, json!(is_on_at_first(key)))
}

/// The first choice is the usual one.
pub(super) fn choices(key: &str, title: &str, help: &str, all: &[(&str, &str)]) -> Preference {
    Preference {
        choices: all.iter().map(|(value, _)| json!(value)).collect(),
        descriptions: all.iter().map(|(_, text)| (*text).into()).collect(),
        ..row(key, title, help, json!(all[0].0))
    }
}

fn length(key: &str, title: &str, help: &str, default: u16) -> Preference {
    Preference {
        minimum: Some(0.),
        scope: "window".into(),
        ..row(key, title, help, json!(default))
    }
}

/// Settings that are on until somebody turns them off.
fn is_on_at_first(key: &str) -> bool {
    matches!(
        key,
        "autorefresh"
            | "confirmEmptyCommits"
            | "confirmForcePush"
            | "confirmNoVerifyCommit"
            | "confirmSync"
            | "detectSubmodules"
            | "discardUntrackedChangesToTrash"
            | "decorations.enabled"
            | "enableStatusBarSync"
            | "enabled"
            | "mergeEditor"
            | "openDiffOnClick"
            | "optimisticUpdate"
            | "pullTags"
            | "requireGitUserConfig"
            | "showCommitInput"
            | "showInlineOpenFileAction"
            | "showProgress"
            | "showReferenceDetails"
            | "suggestSmartCommit"
            | "terminalAuthentication"
            | "timeline.showAuthor"
            | "useEditorAsCommitInput"
            | "useForcePushIfIncludes"
            | "useForcePushWithLease"
            | "useIntegratedAskPass"
    )
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let own = [
        choices(
            "untrackedChanges",
            "Untracked Changes",
            "Where files show that Git does not know yet.",
            &[
                (
                    "mixed",
                    "Together with the other changes. Commands for all changes include them.",
                ),
                (
                    "separate",
                    "In a group of their own. Commands for all changes leave them out.",
                ),
                (
                    "hidden",
                    "Nowhere. Commands for all changes leave them out.",
                ),
            ],
        ),
        choices(
            "countBadge",
            "Count Badge",
            "Which changes of a repository count for the number on the Source Control icon.",
            &[
                ("all", "All changes."),
                ("tracked", "All but untracked files."),
                ("off", "None."),
            ],
        ),
        switch(
            "openDiffOnClick",
            "Open Diff on Click",
            "A click on a change compares it. Otherwise the click opens the file.",
        ),
        everywhere(switch(
            merge::offer::SETTING,
            "Merge Editor",
            "A click on a file with conflicts opens the merge editor. Otherwise it opens the file, with a button for the merge editor.",
        )),
        switch(
            "showInlineOpenFileAction",
            "Show Inline Open File Action",
            "Show a button in each change that opens the file.",
        ),
        switch(
            "alwaysShowStagedChangesResourceGroup",
            "Always Show Staged Changes Resource Group",
            "Show the group Staged Changes even if nothing is staged.",
        ),
        switch(
            "showCommitInput",
            "Show Commit Input",
            "Show the field for the message of the next commit.",
        ),
        switch(
            "enableSmartCommit",
            "Enable Smart Commit",
            "Commit all changes if nothing is staged.",
        ),
        choices(
            "smartCommitChanges",
            "Smart Commit Changes",
            "Which changes a commit includes if nothing is staged.",
            &[
                ("all", "All changes."),
                ("tracked", "Only files that Git knows already."),
            ],
        ),
        switch(
            "suggestSmartCommit",
            "Suggest Smart Commit",
            "Offer to commit all changes if nothing is staged.",
        ),
        choices(
            "promptToSaveFilesBeforeCommit",
            "Prompt to Save Files Before Commit",
            "Ask about files with unsaved changes before a commit.",
            &[
                ("always", "All files in the folder."),
                ("staged", "Only files with staged changes."),
                ("never", "Do not ask."),
            ],
        ),
        choices(
            "postCommitCommand",
            "Post Commit Command",
            "What to do after a commit.",
            &[
                ("none", "Nothing."),
                ("push", "Push the commit."),
                ("sync", "Pull and then push."),
            ],
        ),
        switch(
            "rememberPostCommitCommand",
            "Remember Post Commit Command",
            "Do the same after the next commit as you chose for the last one.",
        ),
        switch(
            "confirmSync",
            "Confirm Sync",
            "Ask before pulling and pushing.",
        ),
        switch(
            "enableCommitSigning",
            "Enable Commit Signing",
            "Sign commits with GPG, X.509 or SSH. Otherwise the configuration of Git decides.",
        ),
        switch(
            "alwaysSignOff",
            "Always Sign Off",
            "Add a line to each message that says who signs off the commit.",
        ),
        switch(
            "requireGitUserConfig",
            "Require Git User Config",
            "Commit only if Git knows your name and email. Otherwise Git may guess them.",
        ),
        switch(
            "allowNoVerifyCommit",
            "Allow No Verify Commit",
            "Allow commits that skip the pre-commit and commit-msg hooks.",
        ),
        switch(
            "confirmNoVerifyCommit",
            "Confirm No Verify Commit",
            "Ask before a commit that skips the hooks.",
        ),
        switch(
            "confirmEmptyCommits",
            "Confirm Empty Commits",
            "Ask before a commit without changes.",
        ),
        switch(
            "diagnosticsCommitHook.enabled",
            "Diagnostics Commit Hook: Enabled",
            "Ask before committing files that have problems.",
        ),
        Preference {
            collection: Some(Box::new(PreferenceCollection {
                entry: Some(Preference {
                    kind: "string".into(),
                    choices: ["error", "warning", "information", "hint", "none"]
                        .map(|level| json!(level))
                        .into(),
                    ..Default::default()
                }),
                ..Default::default()
            })),
            ..row(
                "diagnosticsCommitHook.sources",
                "Diagnostics Commit Hook: Sources",
                "Where such problems come from, and the least severe one that counts. The name * stands for all others.",
                json!({"*": "error"}),
            )
        },
        switch(
            "inputValidation",
            "Input Validation",
            "Show a note below the message if a line is too long or if there are only spaces.",
        ),
        length(
            "inputValidationLength",
            "Input Validation Length",
            "How long a line of the message can be without a note.",
            72,
        ),
        length(
            "inputValidationSubjectLength",
            "Input Validation Subject Length",
            "How long the first line can be. Write null in settings.json to allow as much as for the others.",
            50,
        ),
        switch(
            "discardUntrackedChangesToTrash",
            "Discard Untracked Changes to Trash",
            if cfg!(windows) {
                "Move untracked files to the Recycle Bin when you discard them. Otherwise they are deleted forever."
            } else {
                "Move untracked files to the Trash when you discard them. Otherwise they are deleted forever."
            },
        ),
        switch(
            "closeDiffOnOperation",
            "Close Diff on Operation",
            "Close the comparison of a file after its changes are staged, unstaged, committed or discarded.",
        ),
    ];
    repository_settings::preferences()
        .chain(finding_settings::preferences())
        .chain(helper_settings::preferences())
        .chain(limit_settings::preferences())
        .chain(own)
        .chain(branch_settings::preferences())
}

impl Workbench {
    pub(super) fn git_setting(&self, key: &str) -> &Value {
        self.git_setting_in(self.git_root(), key)
    }

    pub(super) fn git_setting_in(&self, root: &Path, key: &str) -> &Value {
        self.settings.at(Some(root), &format!("git.{key}"), "")
    }

    /// Whether a setting is on. The name comes without `git.`
    pub(in crate::workbench) fn git_setting_on(&self, key: &str) -> bool {
        self.git_setting(key)
            .as_bool()
            .unwrap_or_else(|| is_on_at_first(key))
    }

    pub(super) fn git_number(&self, key: &str) -> usize {
        self.git_setting(key).as_u64().unwrap_or_default() as usize
    }

    pub(super) fn git_setting_is(&self, key: &str, value: &str) -> bool {
        self.git_setting(key) == value
    }

    /// How long the first line and the others can be.
    pub(super) fn message_lengths(&self) -> [usize; 2] {
        let read = |key: &str| self.git_setting(key).as_u64().map(|count| count as usize);
        let all = read("inputValidationLength").unwrap_or(72);
        let key = "git.inputValidationSubjectLength";
        let layers = [&self.settings.workspace, &self.settings.user];
        let chosen = layers.iter().find_map(|layer| layer.get(key));
        let first = if chosen.is_some_and(Value::is_null) {
            all
        } else {
            read("inputValidationSubjectLength").unwrap_or(50)
        };
        [first, all]
    }

    /// The least severe problems that count, by where they come from.
    pub(super) fn problem_sources(&self) -> BTreeMap<String, String> {
        let key = "git.diagnosticsCommitHook.sources";
        let mut all = BTreeMap::from([("*".to_owned(), "error".to_owned())]);
        for (source, level) in self.settings.merged(Some(self.git_root()), key) {
            if let Some(level) = level.as_str() {
                all.insert(source, level.to_owned());
            }
        }
        all
    }
}

#[test]
fn rows_accept_their_own_defaults() {
    let rows = preferences().collect::<Vec<_>>();
    assert_eq!(rows.len(), 90);
    for row in rows {
        let fits = row.choices.is_empty() || row.choices.contains(&row.default);
        assert!(fits, "{}", row.key);
        assert!(row.descriptions.is_empty() || row.descriptions.len() == row.choices.len());
    }
}
