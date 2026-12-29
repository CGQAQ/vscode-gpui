//! The icons that a terminal can have, by the names that VS Code uses. The
//! font with the icons knows most of them.
use crate::workbench::icons;
use std::{collections::BTreeMap, sync::LazyLock};

static NAMES: LazyLock<BTreeMap<String, char>> = LazyLock::new(icons::names);

/// Second names of the same pictures.
const SAME: [(&str, &str); 33] = [
    ("alert", "warning"),
    ("clock", "history"),
    ("clone", "desktop-download"),
    ("compare-changes", "git-compare"),
    ("console", "terminal"),
    ("device-desktop", "vm"),
    ("eye-watch", "eye"),
    ("file-add", "new-file"),
    ("file-directory", "folder"),
    ("git-pull-request-label", "tag"),
    ("issue-closed", "pass"),
    ("issue-opened", "info"),
    ("keyboard", "record-keys"),
    ("light-bulb", "lightbulb"),
    ("log-in", "sign-in"),
    ("log-out", "sign-out"),
    ("logo-github", "github"),
    ("mark-github", "github"),
    ("microscope", "beaker"),
    ("more", "ellipsis"),
    ("pencil", "edit"),
    ("plus", "add"),
    ("primitive-dot", "circle-filled"),
    ("repl", "terminal"),
    ("repo-sync", "sync"),
    ("run", "play"),
    ("star", "star-empty"),
    ("stop", "error"),
    ("symbol-function", "symbol-method"),
    ("trashcan", "trash"),
    ("wrench", "symbol-property"),
    ("x", "close"),
    ("zap", "symbol-event"),
];

pub(super) fn named(name: &str) -> Option<&'static [u8]> {
    let same = SAME.iter().find(|(other, _)| *other == name);
    let name = same.map_or(name, |(_, name)| name);
    NAMES.get(name).map(|glyph| icons::drawn(*glyph))
}

/// All to choose from.
pub(super) fn names() -> impl Iterator<Item = &'static str> {
    NAMES.keys().map(String::as_str)
}

/// The icon of a well-known shell.
pub(super) fn of_shell(program: &str) -> Option<&'static str> {
    Some(match program {
        "bash" => "terminal-bash",
        "pwsh" | "powershell" => "terminal-powershell",
        "tmux" => "terminal-tmux",
        "cmd" => "terminal-cmd",
        _ => return None,
    })
}

/// The icon of a profile that comes with VS Code.
pub(super) fn of_profile(name: &str) -> Option<&'static str> {
    Some(match name {
        "PowerShell" | "Windows PowerShell" | "pwsh" => "terminal-powershell",
        "Command Prompt" => "terminal-cmd",
        "Git Bash" => "terminal-git-bash",
        "bash" | "bash (MSYS2)" => "terminal-bash",
        "tmux" => "terminal-tmux",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_have_the_names_of_vs_code() {
        for name in [
            "terminal",
            "terminal-bash",
            "terminal-cmd",
            "terminal-git-bash",
            "terminal-powershell",
            "tools",
            "debug",
            "rocket",
        ] {
            assert!(
                named(name).is_some_and(|svg| svg.starts_with(b"<svg")),
                "{name}"
            );
        }
        assert_eq!(named("plus"), named("add"));
        assert!(SAME.iter().all(|(name, _)| named(name).is_some()));
        assert!(names().count() > 500 && names().all(|name| name != "blank"));
        assert!(named("no such icon").is_none());
        for shell in ["bash", "pwsh", "powershell", "tmux", "cmd"] {
            assert!(of_shell(shell).and_then(named).is_some(), "{shell}");
        }
    }
}
