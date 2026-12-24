//! Commands that open the settings of one kind.

pub(in crate::workbench) const EDITORS: &str = "workbench.action.configureEditor";
pub(in crate::workbench) const TABS: &str = "workbench.action.configureEditorTabs";
pub(in crate::workbench) const TRUST: &str = "workbench.trust.configure";
pub(in crate::workbench) const ONLINE: &str = "settings.filterByOnline";

/// What a command searches for in the settings.
pub(super) fn query(id: &str) -> Option<&'static str> {
    Some(match id {
        EDITORS => "workbench.editor",
        TABS => "workbench.editor tab",
        TRUST => "@tag:workspaceTrust",
        ONLINE => "@tag:usesOnlineServices",
        _ => return None,
    })
}

/// Menus have these. The command palette leaves them out.
pub(super) fn hidden(id: &str) -> bool {
    matches!(id, EDITORS | TABS | ONLINE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::{COMMANDS, view::preferences};

    #[test]
    fn each_command_finds_settings() {
        for id in [EDITORS, TABS, TRUST, ONLINE] {
            assert!(COMMANDS.iter().any(|row| row.0 == id), "{id}");
            let words: Vec<_> = query(id).unwrap().split(' ').collect();
            let mut found = preferences::native().filter(|row| {
                let text = format!("{} {}", row.key, row.title).to_lowercase();
                words.iter().all(|word| text.contains(word))
            });
            assert!(
                matches!(id, TRUST | ONLINE) || found.next().is_some(),
                "{id}"
            );
        }
        assert_eq!(query("workbench.action.openSettings"), None);
    }
}
