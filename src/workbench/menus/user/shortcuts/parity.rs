//! Answers `npm run parity --prefix host`, which asks for the names of
//! commands and settings that this app has. Many of them are put together
//! from parts, so the sources alone can't tell.
use super::*;
use crate::workbench::view::preferences;
use std::collections::{BTreeSet, HashSet};

const SYSTEMS: [OperatingSystem; 3] = [
    OperatingSystem::Linux,
    OperatingSystem::Mac,
    OperatingSystem::Windows,
];

/// The commands that a shortcut can run without an extension.
fn commands() -> HashSet<&'static str> {
    let keys = |os| extra_keys(os).chain(rows::list_keys(os));
    let bound = SYSTEMS.into_iter().flat_map(keys).map(|(id, _)| id);
    COMMANDS.iter().map(|(id, _, _)| *id).chain(bound).collect()
}

#[test]
fn names_for_the_comparison_with_code_oss() {
    let own = commands();
    let known = |id: &str| {
        own.contains(canonical(id)) || own.contains(id) || user::input_action(id).is_some()
    };
    assert!(known("workbench.action.debug.stepOver"));
    assert!(!known("workbench.action.debug.stepSideways"));
    let settings: BTreeSet<_> = preferences::native().map(|row| row.key).collect();
    assert!(settings.contains("editor.tabSize"));
    // The file has the names to look for, and gets the answer.
    let Some(path) = std::env::var_os("CODE_GPUI_NAMES") else {
        return;
    };
    let asked = std::fs::read_to_string(&path).unwrap();
    let asked: Vec<String> = serde_json::from_str(&asked).unwrap();
    let commands: Vec<_> = asked.iter().filter(|id| known(id)).collect();
    let answer = json!({ "commands": commands, "settings": settings });
    std::fs::write(path, answer.to_string()).unwrap();
}
