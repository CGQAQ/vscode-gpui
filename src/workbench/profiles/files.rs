//! The user settings of a window. The default profile decides about settings of
//! the whole application, and about those that it applies to all profiles.
use anyhow::Result;
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub(in crate::workbench) const EVERYWHERE: &str = "workbench.settings.applyToAllProfiles";

static APPLICATION: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    let list = include_str!("../../../host/src/application-settings.json");
    let mut keys: BTreeSet<_> = serde_json::from_str(list).expect("a list of settings");
    keys.insert(EVERYWHERE.into());
    keys
});

pub(in crate::workbench) fn is_application(key: &str) -> bool {
    APPLICATION.contains(key)
}

/// Where the user settings of a window are.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Files {
    pub own: PathBuf,
    /// The settings of the default profile, if the window has another one.
    pub shared: Option<PathBuf>,
    /// Settings of extensions that belong to the application.
    pub application: BTreeSet<String>,
    /// The settings of the user on the computer that has the folder.
    pub there: Option<PathBuf>,
}

impl Files {
    pub fn all(&self) -> impl Iterator<Item = &Path> {
        std::iter::once(self.own.as_path()).chain(self.shared.as_deref())
    }

    /// The file that decides about a setting. `chosen` has the settings that
    /// the default profile applies to all.
    pub fn of(&self, key: &str, chosen: &Value) -> &Path {
        match &self.shared {
            Some(shared) if self.everywhere(chosen).contains(key) => shared,
            _ => &self.own,
        }
    }

    pub fn load(&self) -> Result<Value> {
        let own = crate::jsonc::read(&self.own, json!({}))?;
        let Some(shared) = &self.shared else {
            return Ok(own);
        };
        let shared = crate::jsonc::read(shared, json!({}))?;
        anyhow::ensure!(
            own.is_object() && shared.is_object(),
            "Settings must be JSON objects"
        );
        Ok(merged(&own, &shared, &self.everywhere(&shared[EVERYWHERE])))
    }

    /// All settings that can be read, the mistakes, and whether a file says
    /// nothing at all.
    pub fn load_sound(&self) -> (Value, Vec<anyhow::Error>, bool) {
        let mut faults = vec![];
        let mut lost = false;
        let mut sound = |path: &Path| match super::super::settings::object(path) {
            Ok((value, fault)) => {
                faults.extend(fault);
                value
            }
            Err(error) => {
                faults.push(error);
                lost = true;
                json!({})
            }
        };
        let own = sound(&self.own);
        let Some(shared) = &self.shared else {
            return (own, faults, lost);
        };
        let shared = sound(shared);
        let everywhere = self.everywhere(&shared[EVERYWHERE]);
        (merged(&own, &shared, &everywhere), faults, lost)
    }

    fn everywhere(&self, chosen: &Value) -> BTreeSet<String> {
        let chosen = chosen.as_array().into_iter().flatten();
        let chosen = chosen.filter_map(|key| key.as_str().map(str::to_owned));
        let mut keys: BTreeSet<_> = chosen.chain(self.application.iter().cloned()).collect();
        keys.extend(APPLICATION.iter().cloned());
        keys
    }
}

fn merged(own: &Value, shared: &Value, everywhere: &BTreeSet<String>) -> Value {
    let mut result = Map::new();
    for (taken, wanted) in [(own, false), (shared, true)] {
        for (key, value) in taken.as_object().into_iter().flatten() {
            let Some(group) = value.as_object().filter(|_| key.starts_with('[')) else {
                if everywhere.contains(key) == wanted {
                    result.insert(key.clone(), value.clone());
                }
                continue;
            };
            let group: Vec<_> = group
                .iter()
                .filter(|(name, _)| everywhere.contains(*name) == wanted)
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect();
            if group.is_empty() {
                continue;
            }
            let language = result.entry(key.clone()).or_insert_with(|| json!({}));
            if let Some(language) = language.as_object_mut() {
                language.extend(group);
            }
        }
    }
    Value::Object(result)
}

/// A copy of settings for a new profile, without those that it can't have.
pub(super) fn copied(text: &str, application: &BTreeSet<String>) -> Result<String> {
    let mut text = text.to_owned();
    let settings = crate::jsonc::jsonc(if text.trim().is_empty() { "{}" } else { &text })?;
    for key in settings.as_object().into_iter().flat_map(Map::keys) {
        if APPLICATION.contains(key) || application.contains(key) {
            text = super::settings::without(&text, key)?;
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_default_profile_decides_about_the_application() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = |name: &str| temp.path().join(name);
        let files = Files {
            own: path("own.json"),
            shared: Some(path("shared.json")),
            application: BTreeSet::from(["demo.everywhere".to_owned()]),
            there: None,
        };
        assert_eq!(files.load()?, json!({}));
        fs::write(
            &files.own,
            r#"{
                "editor.fontSize": 20, "editor.tabSize": 8, "window.restoreWindows": "none",
                "demo.everywhere": 1, "[rust]": {"editor.tabSize": 2, "editor.fontSize": 9}
            }"#,
        )?;
        fs::write(
            path("shared.json"),
            r#"{
                // Comments are fine.
                "workbench.settings.applyToAllProfiles": ["editor.tabSize"],
                "editor.fontSize": 12, "editor.tabSize": 3, "window.restoreWindows": "all",
                "[rust]": {"editor.tabSize": 5}, "[go]": {"editor.tabSize": 6, "files.eol": "\n"}
            }"#,
        )?;
        let user = files.load()?;
        assert_eq!(
            user,
            json!({
                "editor.fontSize": 20, "editor.tabSize": 3, "window.restoreWindows": "all",
                "workbench.settings.applyToAllProfiles": ["editor.tabSize"],
                "[rust]": {"editor.tabSize": 5, "editor.fontSize": 9},
                "[go]": {"editor.tabSize": 6}
            })
        );
        let of = |key| files.of(key, &user[EVERYWHERE]);
        for key in ["editor.tabSize", "window.zoom", "demo.everywhere"] {
            assert_eq!(of(key) == files.own, key == "window.zoom", "{key}");
        }
        assert_eq!(of(EVERYWHERE), path("shared.json"));
        let alone = Files {
            shared: None,
            ..files.clone()
        };
        assert_eq!(alone.load()?["window.restoreWindows"], "none");
        assert_eq!(alone.of("window.restoreWindows", &Value::Null), files.own);
        fs::write(&files.own, "[]")?;
        assert!(files.load().is_err());
        Ok(())
    }

    #[test]
    fn a_copy_leaves_out_settings_of_the_application() -> Result<()> {
        let own = BTreeSet::from(["demo.everywhere".to_owned()]);
        let text = "{\n  // Mine\n  \"editor.tabSize\": 2,\n  \"window.restoreWindows\": \"all\",\n  \"demo.everywhere\": 1\n}\n";
        let copy = copied(text, &own)?;
        assert!(copy.contains("// Mine"));
        assert_eq!(crate::jsonc::jsonc(&copy)?, json!({"editor.tabSize": 2}));
        assert_eq!(copied("", &own)?, "");
        Ok(())
    }
}
