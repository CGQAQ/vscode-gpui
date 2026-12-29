//! Answers `npm run parity --prefix host`, which asks for the names of
//! commands and settings that this app has. Many of them are put together
//! from parts, so the sources alone can't tell.
use super::*;
use crate::default_keys;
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

/// The list of all commands as it is on another system. Some of its keys depend
/// on that, so they are read from the source.
fn commands_on(os: OperatingSystem) -> Vec<(&'static str, &'static str, String)> {
    let source = include_str!("../../../mod.rs").replace("\r\n", "\n");
    let (_, list) = source.split_once("pub const COMMANDS:").unwrap();
    let (list, _) = list.split_once("\n];").unwrap();
    let mut rows: Vec<String> = vec![];
    for line in list.lines().skip(1) {
        // Only the first line of a row stands four spaces from the edge.
        if line.starts_with("    ") && !line[4..].starts_with([' ', ')', '/']) {
            rows.push(String::new());
        }
        rows.last_mut().unwrap().push_str(line);
    }
    assert_eq!(rows.len(), COMMANDS.len());
    (COMMANDS.iter().zip(rows))
        .map(|(&(id, title, keys), row)| {
            let named = NAMED.iter().find_map(|(file, name)| {
                let choice = file
                    .split_once(&format!("const {name}: &str = if cfg!("))?
                    .1;
                row.contains(&format!("::{name}")).then_some(choice)
            });
            let choice = row.split_once("if cfg!(").map(|(_, choice)| choice);
            let choice = choice.or(named);
            // Some titles depend on the system as well.
            let choice = choice.filter(|choice| chosen(choice, this_system()) != title);
            let keys = choice.map_or(keys, |choice| {
                assert_eq!(chosen(choice, this_system()), keys, "{id}");
                chosen(choice, os)
            });
            let keys = keys.to_owned();
            (id, title, keys)
        })
        .collect()
}

/// Files with keys that have a name of their own.
const NAMED: [(&str, &str); 6] = [
    (include_str!("../../../code_actions.rs"), "FIX_KEY"),
    (include_str!("../../../code_actions.rs"), "AUTO_KEY"),
    (include_str!("../../../file_commands.rs"), "REVEAL_KEY"),
    (include_str!("../../../file_commands.rs"), "CONSOLE_KEY"),
    (include_str!("../../../file_commands.rs"), "COPY_PATH_KEY"),
    (
        include_str!("../../../file_commands.rs"),
        "COPY_RELATIVE_KEY",
    ),
];

/// The text that `cfg!(a) { "b" } else { "c" }` stands for.
fn chosen(choice: &str, os: OperatingSystem) -> &str {
    let (system, rest) = choice.split_once(") {").unwrap();
    let is_here = match system {
        "windows" | "target_os = \"windows\"" => os == OperatingSystem::Windows,
        "target_os = \"macos\"" => os == OperatingSystem::Mac,
        "target_os = \"linux\"" => os == OperatingSystem::Linux,
        system => panic!("{system}"),
    };
    let (yes, no) = rest.split_once("} else ").unwrap();
    if !is_here && let Some(next) = no.strip_prefix("if cfg!(") {
        return chosen(next, os);
    }
    let text = if is_here { yes } else { no };
    text.split('"').nth(1).unwrap()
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

/// Answers `npm run settings --prefix host` with the rows of the Settings page.
#[test]
fn settings_for_the_comparison_with_code_oss() {
    let rows: Vec<_> = (preferences::native())
        .map(|row| {
            json!({
                "id": row.key, "help": row.help, "notes": row.descriptions, "kind": row.kind, "scope": row.scope, "default": row.default,
                "choices": row.choices, "minimum": row.minimum, "maximum": row.maximum,
                "above": row.above, "below": row.below, "pattern": row.pattern,
                "deprecated": row.deprecated, "parts": row.collection.map(|parts| json!({
                    "entry": parts.entry.map(|entry| json!({"kind": entry.kind, "choices": entry.choices})),
                    "fields": parts.fields.iter().map(|field| &field.key).collect::<Vec<_>>(),
                })),
            })
        })
        .collect();
    assert!(rows.len() > 900, "{}", rows.len());
    if let Some(path) = std::env::var_os("CODE_GPUI_SETTINGS") {
        std::fs::write(path, json!(rows).to_string()).unwrap();
    }
}

#[test]
fn keys_for_the_comparison_with_code_oss() {
    let mut answer = serde_json::Map::new();
    for os in SYSTEMS {
        let commands = commands_on(os);
        let listed: Vec<_> = commands
            .iter()
            .map(|(id, _, keys)| (*id, &**keys))
            .collect();
        let mut rows = vec![];
        let mut put = |id: &str, keys: &str, sort: &str, place: &str| {
            let written = native_keys(keys, os);
            let Some(strokes) = parse_strokes(&written, os) else {
                panic!("{id}: {written:?}");
            };
            rows.push(json!({
                "id": canonical(id),
                "key": key_text(&strokes, os),
                sort: place,
            }));
        };
        for key in default_keys::all(os, &listed) {
            put(
                key.id,
                &key.keys,
                key.place.as_deref().unwrap_or("everywhere"),
                "",
            );
        }
        for (id, keys) in extra_keys(os) {
            put(id, keys, "list", "text");
        }
        for (place, keys) in rows::places(os) {
            for (id, keys) in keys {
                put(id, keys, "list", place);
            }
        }
        let parts = crate::workbench::part_keys::all();
        for entry in crate::workbench::page_keys::all().chain(parts) {
            if !entry.key(os).is_empty() {
                put(entry.id, entry.key(os), "when", entry.when);
            }
        }
        for (id, keys) in crate::workbench::quick_access::keys::held(os) {
            put(id, &keys, "list", "quick input");
        }
        answer.insert(format!("{os:?}"), json!(rows));
    }
    // The file has VS Code's names of commands, and gets those of the app.
    let Some(path) = std::env::var_os("CODE_GPUI_KEYS") else {
        return;
    };
    let asked = std::fs::read_to_string(&path).unwrap();
    let asked: Vec<String> = serde_json::from_str(&asked).unwrap();
    let names: HashMap<_, _> = asked.iter().map(|id| (id, canonical(id))).collect();
    answer.insert("names".into(), json!(names));
    std::fs::write(path, Value::from(answer).to_string()).unwrap();
}

fn this_system() -> OperatingSystem {
    if cfg!(windows) {
        OperatingSystem::Windows
    } else if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else {
        OperatingSystem::Linux
    }
}
