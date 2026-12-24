//! The settings that say when Git asks in the window.
use super::*;
use git_settings::{everywhere, switch};
use host::Preference;

pub(super) fn preferences() -> impl Iterator<Item = Preference> {
    let new_terminals = "It needs a new terminal after a change.";
    [
        everywhere(switch(
            "useEditorAsCommitInput",
            "Use Editor As Commit Input",
            "Open an editor for the message if you commit without one.",
        )),
        switch(
            "verboseCommit",
            "Verbose Commit",
            "Show the changes below the message in that editor.",
        ),
        everywhere(switch(
            "useIntegratedAskPass",
            "Use Integrated Ask Pass",
            "Ask for user names, passwords and passphrases in the window.",
        )),
        everywhere(switch(
            "terminalAuthentication",
            "Terminal Authentication",
            &format!(
                "Do the same for Git in terminals, except for passphrases of SSH. {new_terminals}"
            ),
        )),
        everywhere(switch(
            "terminalGitEditor",
            "Terminal Git Editor",
            &format!("Open messages of Git in terminals in an editor as well. {new_terminals}"),
        )),
    ]
    .into_iter()
}
