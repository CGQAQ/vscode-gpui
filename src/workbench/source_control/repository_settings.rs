//! The settings for Git itself and for new repositories, and what follows
//! from them for the whole window.
use super::*;
use git_settings::{choices, row, switch};
use host::Preference;
use repository::program;

fn text(key: &str, title: &str, help: &str, default: Value) -> Preference {
    Preference {
        kind: "string".into(),
        ..row(key, title, help, default)
    }
}

pub(super) fn preferences() -> impl Iterator<Item = Preference> {
    let everywhere = |scope: &str, row: Preference| Preference {
        scope: scope.into(),
        ..row
    };
    [
        switch("enabled", "Enabled", "Use Git in this window."),
        everywhere(
            "machine",
            text(
                "path",
                "Path",
                "The Git program to use, as a full path. In settings.json it can also be a list, of which the first file that exists counts. Without it the system looks for Git.",
                Value::Null,
            ),
        ),
        everywhere(
            "window",
            switch(
                "autorefresh",
                "Autorefresh",
                "Look for changes by itself. Otherwise only Git: Refresh and the commands of Git do.",
            ),
        ),
        everywhere(
            "window",
            switch(
                "decorations.enabled",
                "Decorations: Enabled",
                "Show the state of files in the Explorer with colors and letters.",
            ),
        ),
        text(
            "defaultBranchName",
            "Default Branch Name",
            "The first branch of a new repository. If it is empty, the configuration of Git decides.",
            json!("main"),
        ),
        everywhere(
            "machine",
            text(
                "defaultCloneDirectory",
                "Default Clone Directory",
                "The folder that Git: Clone offers first.",
                Value::Null,
            ),
        ),
        everywhere(
            "window",
            choices(
                "openAfterClone",
                "Open After Clone",
                "Whether a new clone opens by itself.",
                &[
                    ("always", "In this window."),
                    ("alwaysNewWindow", "In a new window."),
                    (
                        "whenNoFolderOpen",
                        "In this window if no folder is open. Otherwise ask.",
                    ),
                    ("prompt", "Ask."),
                ],
            ),
        ),
    ]
    .into_iter()
}

impl Workbench {
    pub(in crate::workbench) fn git_enabled(&self, root: &Path) -> bool {
        self.git_setting_in(root, "enabled") != false
    }

    /// Only the user chooses a program, never an open folder.
    fn follow_program(&self) -> bool {
        program::follow(self.settings.user.get("git.path").unwrap_or(&Value::Null))
    }

    /// Follow the settings that change what Git does at all.
    pub(in crate::workbench) fn apply_git_settings(&mut self, cx: &mut Context<Self>) {
        self.count_again();
        let enabled = self.git_enabled(self.git_root());
        let was_enabled = std::mem::replace(&mut self.git_folders.enabled, enabled);
        let reads_again = self.finds_others() || self.reads_differently();
        if !self.follow_program() && was_enabled == enabled && !reads_again {
            return;
        }
        self.look_again(cx);
        self.refresh_git_gutters(cx);
        self.sync_blame(true, cx);
        self.refresh_timeline(false, cx);
    }

    /// Read everything again, also if nobody expects a change.
    pub(in crate::workbench) fn look_again(&mut self, cx: &mut Context<Self>) {
        self.repositories.finding.hurry();
        self.read_git(cx);
    }
}
