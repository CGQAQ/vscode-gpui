//! Settings of earlier versions of Code - OSS, such as `"editor.wordWrap": true`.
//! They count as if they had the names and values of today. In the files of the
//! user they are also written that way when a window starts, as Code - OSS does
//! it. Files of folders stay as they are, because others may read them, too.
use super::*;
use serde_json::Map;
use std::{collections::BTreeMap, sync::LazyLock};

const TYPES: &str = "editor.suggest.filteredTypes";

type Cases<T> = BTreeMap<String, Vec<(Value, T)>>;

/// The extension host has the same rules, see old-settings.mjs.
#[derive(serde::Deserialize)]
struct Rules {
    /// Other values of a setting. Without a new one it goes.
    values: Cases<Value>,
    /// Values that mean one or more other settings.
    cases: Cases<Map<String, Value>>,
    /// Other names.
    names: BTreeMap<String, String>,
    /// Other values inside of a setting.
    members: Cases<Value>,
    /// The settings for the kinds of suggestions in `TYPES`.
    kinds: BTreeMap<String, String>,
    /// The old settings for the sound and the announcement of a signal.
    signals: BTreeMap<String, [Option<String>; 2]>,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../host/src/old-settings.json"))
        .expect("Invalid old-settings.json")
});

/// All names that something here looks for.
pub(super) fn names() -> impl Iterator<Item = &'static str> {
    let rules = &*RULES;
    let signals = rules.signals.values().flatten().flatten();
    let names = rules.values.keys().chain(rules.cases.keys());
    let names = names.chain(rules.names.keys()).chain(rules.members.keys());
    let names = names.chain(signals).map(String::as_str);
    names.chain([TYPES])
}

fn matching<'a, T>(cases: &'a [(Value, T)], value: &Value) -> Option<&'a T> {
    let mut cases = cases.iter();
    cases.find(|(old, _)| old == value).map(|(_, new)| new)
}

/// A new name wins over its old one.
fn add(settings: &mut Map<String, Value>, name: &str, value: Value) {
    settings.entry(name).or_insert(value);
}

fn renew_block(settings: &mut Map<String, Value>) {
    let rules = &*RULES;
    for (key, cases) in &rules.values {
        let Some(value) = settings.get_mut(key) else {
            continue;
        };
        match matching(cases, value) {
            Some(Value::Null) => drop(settings.shift_remove(key)),
            Some(new) => value.clone_from(new),
            None => {}
        }
    }
    for (key, cases) in &rules.cases {
        let new = settings.get(key).and_then(|value| matching(cases, value));
        let Some(new) = new else {
            continue;
        };
        settings.shift_remove(key);
        for (name, value) in new {
            add(settings, name, value.clone());
        }
    }
    for (key, name) in &rules.names {
        if let Some(value) = settings.shift_remove(key) {
            add(settings, name, value);
        }
    }
    for (key, cases) in &rules.members {
        let members = settings.get_mut(key).and_then(Value::as_object_mut);
        for value in members.into_iter().flat_map(Map::values_mut) {
            if let Some(new) = matching(cases, value) {
                value.clone_from(new);
            }
        }
    }
    if let Some(types) = settings
        .get(TYPES)
        .filter(|types| types.is_object())
        .cloned()
    {
        settings.shift_remove(TYPES);
        let hidden = rules.kinds.iter().filter(|(kind, _)| types[*kind] == false);
        for (_, name) in hidden {
            add(settings, name, json!(false));
        }
    }
    for (name, old) in &rules.signals {
        let mut signal = Map::new();
        for (part, key) in ["sound", "announcement"].into_iter().zip(old) {
            let value = key.as_ref().and_then(|key| settings.shift_remove(key));
            let value = match value {
                Some(Value::Bool(true)) => json!("auto"),
                Some(Value::Bool(false)) => json!("off"),
                Some(value) => value,
                None => continue,
            };
            signal.insert(part.into(), value);
        }
        if !signal.is_empty() {
            add(settings, name, Value::Object(signal));
        }
    }
}

/// Gives settings the names and values of today.
pub(super) fn renew(settings: &mut Map<String, Value>) {
    renew_block(settings);
    let blocks = settings.iter_mut().filter(|(key, _)| key.starts_with('['));
    for block in blocks.filter_map(|(_, block)| block.as_object_mut()) {
        renew_block(block);
    }
}

/// Changes one object of a file. What can't change without losing a comment
/// stays.
fn renew_text(
    text: &mut String,
    outer: Option<&str>,
    old: &Map<String, Value>,
    new: &Map<String, Value>,
) {
    let mut change = |key: &str, value: Option<&Value>| {
        let keys: Vec<_> = outer.into_iter().chain([key]).collect();
        if let Ok(changed) = storage::change(text, &keys, value) {
            *text = changed;
        }
    };
    // First what comes, so that no object is empty in between.
    for (key, value) in new {
        let is_language = outer.is_none() && key.starts_with('[');
        if !is_language && old.get(key) != Some(value) {
            change(key, Some(value));
        }
    }
    for key in old.keys().filter(|key| !new.contains_key(*key)) {
        change(key, None);
    }
}

/// The text of a file with the names and values of today, if there is anything
/// old in it.
fn renewed(text: &str) -> Option<String> {
    let old = jsonc(text).ok()?;
    let mut new = old.clone();
    renew(new.as_object_mut()?);
    let (old, new) = (old.as_object()?, new.as_object()?);
    let mut next = text.to_owned();
    renew_text(&mut next, None, old, new);
    for (key, block) in new.iter().filter(|(key, _)| key.starts_with('[')) {
        if let (Some(old), Some(new)) = (old[key].as_object(), block.as_object()) {
            renew_text(&mut next, Some(key), old, new);
        }
    }
    (next != text).then_some(next)
}

/// Writes the new names and values into a file of the user. If that doesn't
/// work, they count all the same.
fn renew_file(path: &Path) -> Result<()> {
    if path.is_symlink() {
        return Ok(());
    }
    let (new, file) = settings_file(path)?;
    let sound = !new && file.encoding == document::Encoding::Utf8;
    if let Some(next) = sound.then(|| renewed(&file.text)).flatten() {
        put(path, &next, &file, new, file.crlf)?;
    }
    Ok(())
}

impl Workbench {
    /// Edits in an open file come first.
    pub(in crate::workbench) fn renew_old_settings(&self, files: &Files) {
        for path in files.all() {
            let real = workspace::canonicalize(path).unwrap_or_else(|_| path.to_owned());
            let edited = self.index(&real).is_some_and(|ix| self.tabs[ix].dirty());
            if !edited {
                let _ = renew_file(path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_names_and_values_mean_what_they_did() -> Result<()> {
        let cases = include_str!("../../../host/test/old-settings-fixture.json");
        let cases: Vec<(String, Value, Value)> = serde_json::from_str(cases)?;
        assert!(cases.len() > 9);
        for (name, mut old, new) in cases {
            renew(old.as_object_mut().unwrap());
            assert_eq!(old, new, "{name}");
        }
        Ok(())
    }

    #[test]
    fn settings_inside_of_others_are_found_too() {
        let mut old = json!({"editor": {"wordWrap": true, "renderIndentGuides": false,
            "tabSize": 2}, "[css]": {"editor": {"lineNumbers": false}}});
        spread(&mut old);
        assert_eq!(old["editor.wordWrap"], "on");
        assert_eq!(old["editor.guides.indentation"], false);
        assert_eq!(old["editor.tabSize"], 2);
        assert_eq!(old["[css]"]["editor.lineNumbers"], "off");
    }

    #[test]
    fn a_file_keeps_everything_else() {
        let text = "{
    // Long lines
    \"editor.wordWrap\": true, // yes
    \"[markdown]\": {
        \"editor.renderIndentGuides\": false,
        \"editor.tabSize\": 2
    },
    \"x\": [1, /* two */ 2]
}
"
        .replace('\n', "\r\n");
        let next = renewed(&text).unwrap();
        for part in [
            "// Long lines\r\n    \"editor.wordWrap\": \"on\", // yes",
            "\"editor.guides.indentation\": false",
            "[1, /* two */ 2]",
        ] {
            assert!(next.contains(part), "{next}");
        }
        assert!(!next.contains("renderIndentGuides"), "{next}");
        assert_eq!(renewed(&next), None);
        // A file with a mistake stays as it is.
        assert_eq!(renewed("{\"editor.wordWrap\": true"), None);
    }

    #[test]
    fn only_files_with_old_settings_are_written() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("settings.json");
        renew_file(&path)?;
        assert!(!path.exists());
        fs::write(&path, "{ \"zenMode.hideTabs\": true }")?;
        renew_file(&path)?;
        let text = fs::read_to_string(&path)?;
        assert_eq!(jsonc(&text)?, json!({"zenMode.showTabs": "single"}));
        Ok(())
    }
}
