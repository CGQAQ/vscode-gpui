//! The settings that say which repositories a window opens by itself.
use super::*;
use git_settings::{choices, everywhere, row, switch};
use host::Preference;

fn list(key: &str, title: &str, help: &str, default: &[&str]) -> Preference {
    Preference {
        kind: "array".into(),
        collection: Some(settings::collection::text_schema()),
        ..row(key, title, help, json!(default))
    }
}

fn number(key: &str, title: &str, help: &str, default: u16) -> Preference {
    Preference {
        kind: "integer".into(),
        minimum: Some(if key == "repositoryScanMaxDepth" {
            -1.
        } else {
            0.
        }),
        ..row(key, title, help, json!(default))
    }
}

pub(super) fn preferences() -> impl Iterator<Item = Preference> {
    [
        everywhere(Preference {
            choices: vec![
                json!(true),
                json!(false),
                json!("subFolders"),
                json!("openEditors"),
            ],
            descriptions: [
                "In the folders of the window, below them and beside open files.",
                "Only in the folders of the window themselves.",
                "Also below the folders of the window.",
                "Also beside open files.",
            ]
            .map(Into::into)
            .into(),
            kind: "native".into(),
            ..row(
                "autoRepositoryDetection",
                "Auto Repository Detection",
                "Where to look for repositories.",
                json!(true),
            )
        }),
        number(
            "repositoryScanMaxDepth",
            "Repository Scan Max Depth",
            "How many folders deep to look for repositories below a folder of the window. -1 has no limit.",
            1,
        ),
        list(
            "repositoryScanIgnoredFolders",
            "Repository Scan Ignored Folders",
            "Names of folders that the search for repositories leaves out.",
            &["node_modules"],
        ),
        list(
            "scanRepositories",
            "Scan Repositories",
            "More folders with repositories, as paths from the folder of the window.",
            &[],
        ),
        list(
            "worktreeIncludeFiles",
            "Worktree Include Files",
            "Files that a new worktree gets as copies, such as .env, with the patterns of a .gitignore file. Only files that Git ignores count.",
            &[],
        ),
        list(
            "worktreeSymlinkFolders",
            "Worktree Symlink Folders",
            "Folders that a new worktree shares with the repository, such as node_modules/, with the patterns of a .gitignore file. Only folders that Git ignores count.",
            &[],
        ),
        everywhere(list(
            "ignoredRepositories",
            "Ignored Repositories",
            "Repositories that never open, as full paths or as paths from a folder of the window.",
            &[],
        )),
        switch(
            "detectSubmodules",
            "Detect Submodules",
            "Open the submodules of a repository too.",
        ),
        number(
            "detectSubmodulesLimit",
            "Detect Submodules Limit",
            "How many submodules of a repository open by themselves.",
            10,
        ),
        switch(
            "ignoreSubmodules",
            "Ignore Submodules",
            "Leave submodules out of the changes of the repository around them.",
        ),
        switch(
            "detectWorktrees",
            "Detect Worktrees",
            "Open the other worktrees of a repository too.",
        ),
        number(
            "detectWorktreesLimit",
            "Detect Worktrees Limit",
            "How many worktrees of a repository open by themselves.",
            50,
        ),
        choices(
            "openRepositoryInParentFolders",
            "Open Repository In Parent Folders",
            "What to do with a repository that is around the folder of the window or around an open file.",
            &[
                ("prompt", "Ask."),
                ("always", "Open it."),
                ("never", "Leave it closed."),
            ],
        ),
    ]
    .into_iter()
}
