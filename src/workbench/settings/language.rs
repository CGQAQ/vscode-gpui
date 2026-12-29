//! ConfigurationModel combines identical ordered identifier lists in place,
//! applies overlapping lists in first-seen order, then applies the single ID.
use super::*;
use std::collections::{BTreeMap, HashMap, HashSet};

/// What Code - OSS sets for single languages, such as tabs for Go. As there,
/// a general setting of the user doesn't change it, but one in `[go]` does.
pub(super) static DEFAULTS: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../host/src/language-defaults.json"))
        .expect("the bundled defaults of languages are valid")
});

pub(super) fn identifiers(mut key: &str) -> Option<Vec<&str>> {
    let mut ids = vec![];
    let mut seen = HashSet::new();
    while !key.is_empty() {
        let (id, rest) = key.strip_prefix('[')?.split_once(']')?;
        if id.is_empty() {
            return None;
        }
        let id = id.trim();
        if !id.is_empty() && seen.insert(id) {
            ids.push(id);
        }
        key = rest;
    }
    (!ids.is_empty()).then_some(ids)
}

/// The language of a block that has only one.
fn alone(key: &str) -> Option<&str> {
    let id = key.strip_prefix('[')?.strip_suffix(']')?;
    (!id.contains(['[', ']'])).then(|| id.trim())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"#+-._".contains(&c))
}

fn group_key(ids: &[&str]) -> String {
    format!("[{}]", ids.join("]["))
}

pub(super) fn filter(id: &str) -> Result<String> {
    if valid_id(id) {
        return Ok(id.to_string());
    }
    if id.len() <= 1024
        && let Some(ids) = identifiers(id)
        && ids.len() <= 16
        && ids.iter().all(|id| valid_id(id))
        && group_key(&ids) == id
    {
        return Ok(if ids.len() == 1 { ids[0] } else { id }.to_string());
    }
    anyhow::bail!("Use @lang:rust or a group such as @lang:[rust][go] with distinct IDs.")
}

pub(super) fn groups(layer: &Value) -> impl Iterator<Item = String> + '_ {
    layer
        .as_object()
        .into_iter()
        .flat_map(|obj| obj.keys())
        .filter_map(|key| {
            let ids = identifiers(key)?;
            if ids.len() < 2 {
                return None;
            }
            filter(&group_key(&ids)).ok()
        })
}

pub(super) fn members(language: &str) -> Vec<&str> {
    identifiers(language).unwrap_or_default()
}

// ConfigurationService.writeConfigurationValue sorts identifiers for new
// groups but reuses an existing group in its original order for edits.
pub(super) fn target(language: &str, layer: Option<&Value>) -> Result<String> {
    if !language.starts_with('[') {
        return Ok(language.to_owned());
    }
    let mut ids = identifiers(language).context("Invalid language group")?;
    ids.sort_unstable();
    let mut existing = None;
    if let Some(object) = layer.and_then(Value::as_object) {
        for key in object.keys() {
            if let Some(mut other) = identifiers(key) {
                other.sort_unstable();
                if other == ids {
                    ensure!(
                        existing.is_none(),
                        "Multiple groups have these languages. Use Open Settings (JSON)."
                    );
                    ensure!(
                        key.len() <= 1024 && !key.contains(char::is_control),
                        "Use Open Settings (JSON) to edit this language group."
                    );
                    existing = Some(key.as_str());
                }
            }
        }
    }
    Ok(existing
        .map(str::to_owned)
        .unwrap_or_else(|| group_key(&ids)))
}

pub(super) fn tag(language: &str) -> String {
    if language.starts_with('[') {
        language.to_owned()
    } else {
        format!("[{language}]")
    }
}

/// Layers are listed from least to most specific. Return the contributing
/// layer, original JSON key (if language-specific), and value for the UI too.
pub(super) fn resolve<'a>(
    layers: &[Option<&'a Value>],
    key: &str,
    language: &str,
) -> Option<(usize, &'a str, &'a Value)> {
    let mut result = None;
    let mut priority = 0;
    visit(layers, key, language, |rank, i, tag, value| {
        if rank >= priority {
            priority = rank;
            result = Some((i, tag, value));
        }
    });
    result
}

/// Puts one value over another. Objects keep what only one of them has.
fn over(below: &mut Value, above: &Value) {
    match (below, above) {
        (Value::Object(below), Value::Object(above)) => {
            for (key, value) in above {
                match below.get_mut(key) {
                    Some(old) => over(old, value),
                    None => {
                        below.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (below, above) => *below = above.clone(),
    }
}

/// All that the layers say about a setting, for those that are objects.
pub(super) fn joined(layers: &[Option<&Value>], key: &str, language: &str) -> Option<Value> {
    // Blocks for the same languages are joined before they count.
    let mut ranks = BTreeMap::new();
    visit(layers, key, language, |rank, _, _, value| {
        over(ranks.entry(rank).or_insert(Value::Null), value);
    });
    // And those for languages before they change what is there for all.
    let general = ranks.remove(&0);
    let own = ranks.into_values().reduce(|mut below, above| {
        over(&mut below, &above);
        below
    });
    match (general, own) {
        (Some(mut general), Some(own)) => {
            over(&mut general, &own);
            Some(general)
        }
        (general, own) => general.or(own),
    }
}

// Compound settings need every contributing layer, in the exact same order
// as the ordinary resolver, to show and reset individual overrides.
pub(super) fn visit<'a>(
    layers: &[Option<&'a Value>],
    key: &str,
    language: &str,
    mut push: impl FnMut(usize, usize, &'a str, &'a Value),
) {
    let mut order = HashMap::new();
    let group = identifiers(language);
    for (i, layer) in layers.iter().enumerate() {
        let Some(object) = layer.and_then(Value::as_object) else {
            continue;
        };
        if let Some(value) = object.get(key) {
            push(0, i, "", value);
        }
        if language.is_empty() {
            continue;
        }
        for (name, block) in object {
            if !name.starts_with('[') || !block.is_object() {
                continue;
            }
            // Every frame looks up many settings, and most blocks are for one
            // other language.
            if group.is_none() && alone(name).is_some_and(|id| id != language) {
                continue;
            }
            let Some(ids) = identifiers(name) else {
                continue;
            };
            let value = block.get(key);
            if let Some(wanted) = &group {
                // The group editor shows just this group, not the value
                // of one arbitrarily selected member.
                if &ids == wanted
                    && let Some(value) = value
                {
                    push(usize::MAX, i, name, value);
                }
            } else if ids.contains(&language) {
                if ids.len() == 1 {
                    if let Some(value) = value {
                        push(usize::MAX, i, name, value);
                    }
                } else {
                    // Even a block without this setting establishes its rank.
                    let next = order.len();
                    let rank = *order.entry(ids).or_insert(next);
                    if let Some(value) = value {
                        push(rank + 1, i, name, value);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_groups_follow_configuration_model_order_and_source() -> Result<()> {
        let root = PathBuf::from("api");
        let project = workspace::Project::single(root.clone());
        let schema = host::Preference {
            key: "editor.tabSize".into(),
            scope: "language-overridable".into(),
            default: json!(4),
            ..Default::default()
        };
        let settings = Settings {
            user: jsonc(
                r#"{
                "[rust][typescript]": {}, // reserves an earlier rank
                "[go][rust]": {"editor.tabSize": 3},
                "[go]": {"editor.tabSize": 5},
                "[ broken ][unused]": {"editor.tabSize": 7},
                "[go][rust] trailing": {"editor.tabSize": 31}
            }"#,
            )?,
            workspace: json!({
                "editor.tabSize": 1,
                "[rust][typescript]": {"editor.tabSize": 6},
                "[go][rust]": {"editor.insertSpaces": false}
            }),
            folders: vec![(
                root.clone(),
                json!({
                    "editor.tabSize": 2, "[go][java]": {"editor.tabSize": 8}
                }),
            )],
            ..Default::default()
        };
        let folder = Scope::Folder(root.clone());
        for (id, width, source) in [
            ("rust", 3, "User [go][rust]"),
            ("go", 5, "User [go]"),
            ("java", 8, "Folder · api [go][java]"),
            ("typescript", 6, "Workspace [rust][typescript]"),
            ("broken", 7, "User [ broken ][unused]"),
            ("python", 2, "Folder · api"),
        ] {
            assert_eq!(settings.tab_size(Some(&root), id).tab_size, width);
            let (value, origin) = folder.effective(&settings, &schema, id, &project);
            assert_eq!(*value, width);
            assert_eq!(origin, source);
        }
        assert!(settings.tab_size(Some(&root), "rust").hard_tabs);
        assert_eq!(settings.get("editor.tabSize", "java"), 1);
        // The independent group editor must not pick a member's single-language value.
        assert_eq!(
            folder.effective(&settings, &schema, "[go][java]", &project),
            (&json!(8), "Folder · api [go][java]".into())
        );
        assert!(folder.slot(&settings, &schema.key, "java").is_none());
        assert_eq!(
            folder.slot(&settings, &schema.key, "[go][java]"),
            Some(&json!(8))
        );
        Ok(())
    }

    #[test]
    fn a_block_for_one_language_is_known_without_a_list() {
        assert_eq!(alone("[go]"), Some("go"));
        assert_eq!(alone("[ go ]"), Some("go"));
        for key in ["[go][rust]", "[go", "[go] x", "go"] {
            assert_eq!(alone(key), None, "{key}");
        }
        let layer = json!({"[rust]": {"x": 1}, "[ go ]": {"x": 2}, "[]": {"x": 3}, "x": 4});
        let value = |language| resolve(&[Some(&layer)], "x", language).unwrap().2.clone();
        assert_eq!(["rust", "go", "c"].map(value), [1, 2, 4]);
    }

    #[test]
    fn distinct_group_order_is_preserved_when_resolving_overrides() {
        let user = json!({"[rust][go]":{"x":3}});
        let workspace = json!({"[go][rust]":{"x":4}});
        let folder = json!({"[rust][go]":{"x":5}});
        let layers = [Some(&user), Some(&workspace), Some(&folder)];
        assert_eq!(
            resolve(&layers, "x", "go"),
            Some((1, "[go][rust]", &json!(4)))
        );
        assert_eq!(
            resolve(&layers, "x", "[rust][go]"),
            Some((2, "[rust][go]", &json!(5)))
        );
    }

    #[test]
    fn group_edits_preserve_original_spelling_metadata_single_languages_and_siblings() -> Result<()>
    {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("demo.code-workspace");
        let raw = "\u{feff}{\r\n \"folders\": [], // preserve\r\n \"settings\": {\r\n \"[go]\": {\"x\": 3}, \"[rust][go]\": {\"x\": 4, /* local */ \"y\": true,},\r\n },\r\n}\r\n";
        fs::write(&path, raw)?;
        let layer = jsonc(raw)?;
        let selected = target("[go][rust]", layer.get("settings"))?;
        assert_eq!(selected, "[rust][go]");
        let save = |old: &Value, new: Option<&Value>| {
            Scope::Workspace.save(&path, true, &selected, "x", Some(old), new)
        };
        let snapshot = save(&json!(4), Some(&json!(10)))?;
        assert_eq!(snapshot[&selected]["x"], 10);
        let after = raw.replace(": 4,", ": 10,");
        assert_eq!(fs::read_to_string(&path)?, after);
        assert!(save(&json!(4), None).is_err());
        assert_eq!(fs::read_to_string(&path)?, after);
        save(&json!(10), None)?;
        assert_eq!(fs::read_to_string(&path)?, raw.replace("\"x\": 4,", ""));
        Ok(())
    }

    #[test]
    fn new_group_sorts_ids_and_rejects_reordered_or_ambiguous_disk_targets() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.json");
        let tag = target("[rust][go]", None)?;
        assert_eq!(tag, "[go][rust]");
        let save = || Scope::User.save(&path, false, &tag, "x", None, Some(&json!(7)));
        assert_eq!(save()?, json!({"[go][rust]":{"x":7}}));
        for changed in [
            r#"{"[rust][go]":{"y":true}}"#,
            r#"{"[go][rust]":{},"[rust][go]":{}}"#,
            r#"{"[go][rust]":false}"#,
        ] {
            fs::write(&path, changed)?;
            assert!(save().is_err());
            assert_eq!(fs::read_to_string(&path)?, changed);
        }
        Ok(())
    }
}
