//! The files of exported profiles, as VS Code writes them: a JSON object that
//! has a text of JSON for each part.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const ENDING: &str = "code-profile";
const INVALID: &str = "This profile is not valid.";
/// More than this can't be a profile.
const MAX_BYTES: u64 = 32 * 1024 * 1024;

/// Settings of VS Code and its extensions that name something on one computer.
const MACHINE: &[&str] = &[
    "emmet.extensionsPath",
    "git.defaultCloneDirectory",
    "git.path",
    "js/ts.tsserver.diagnosticDir",
    "js/ts.tsserver.heapProfile",
    "js/ts.tsserver.npm.path",
    "js/ts.tsserver.pluginPaths",
    "php.validate.executablePath",
    "typescript.npm",
    "typescript.tsserver.pluginPaths",
];

/// Values that VS Code keeps for a profile, by its names for them.
pub(in crate::workbench) type Look = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench) struct Id {
    pub id: String,
}

/// An extension of the profile. The file has only its name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::workbench) struct Named {
    pub identifier: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    /// Only this version, not a newer one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pre_release: bool,
    pub application_scoped: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workbench) struct Template {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    settings: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    keybindings: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tasks: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    snippets: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extensions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    global_state: Option<String>,
    /// This app has no use for it.
    #[serde(default, skip_serializing)]
    mcp: Option<String>,
}

/// VS Code writes the system beside the shortcuts, and ignores it in an import.
const PLATFORM: u8 = match () {
    _ if cfg!(target_os = "macos") => 1,
    _ if cfg!(windows) => 3,
    _ => 2,
};

fn inner<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    serde_json::from_str(text).context(INVALID)
}

/// A name for a file right in the folder of the snippets.
fn fits(name: &str) -> bool {
    let odd = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    let end = name.ends_with(['.', ' ']);
    !name.is_empty() && name.len() <= 255 && !end && !name.starts_with('.') && !name.contains(odd)
}

impl Template {
    pub fn new(name: String, icon: Option<String>) -> Self {
        Self {
            name,
            icon,
            ..Default::default()
        }
    }

    pub fn read(path: &Path) -> Result<Self> {
        let size = fs::metadata(path)?.len();
        ensure!(size <= MAX_BYTES, "The file is too large for a profile.");
        let text = String::from_utf8(fs::read(path)?).context(INVALID)?;
        Self::parse(text.trim_start_matches('\u{feff}'))
    }

    fn parse(text: &str) -> Result<Self> {
        let this: Self = inner(text)?;
        ensure!(!this.name.trim().is_empty(), INVALID);
        // Say it before the user chooses anything.
        for part in Part::ALL {
            match part {
                Part::Snippets => drop(this.snippets()?),
                Part::Extensions => drop(this.extensions()?),
                _ => drop(this.file(part)?),
            }
        }
        this.look()?;
        Ok(this)
    }

    pub fn text(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }

    fn slot(&self, part: Part) -> &Option<String> {
        match part {
            Part::Settings => &self.settings,
            Part::Keys => &self.keybindings,
            Part::Snippets => &self.snippets,
            Part::Tasks => &self.tasks,
            Part::Extensions => &self.extensions,
        }
    }

    pub fn has(&self, part: Part) -> bool {
        self.slot(part).is_some()
    }

    pub(super) fn remove(&mut self, piece: share::Piece) {
        let slot = match piece {
            share::Piece::Part(Part::Settings) => &mut self.settings,
            share::Piece::Part(Part::Keys) => &mut self.keybindings,
            share::Piece::Part(Part::Snippets) => &mut self.snippets,
            share::Piece::Part(Part::Tasks) => &mut self.tasks,
            share::Piece::Part(Part::Extensions) => &mut self.extensions,
            share::Piece::Look => &mut self.global_state,
        };
        *slot = None;
    }

    pub fn has_look(&self) -> bool {
        self.global_state.is_some()
    }

    /// Whether the file has servers for the Model Context Protocol.
    pub fn has_servers(&self) -> bool {
        let value = self.mcp.as_deref().map(serde_json::from_str::<Value>);
        value.is_some_and(|value| value.is_ok_and(|value| value["mcp"].is_string()))
    }

    /// The text of a file, unless the profile had none.
    pub fn file(&self, part: Part) -> Result<Option<String>> {
        let Some(text) = self.slot(part) else {
            return Ok(None);
        };
        let key = match part {
            Part::Settings => "settings",
            Part::Keys => "keybindings",
            _ => "tasks",
        };
        match inner::<Value>(text)?.get_mut(key).map(Value::take) {
            Some(Value::String(text)) => Ok(Some(text)),
            Some(Value::Null) | None => Ok(None),
            _ => anyhow::bail!(INVALID),
        }
    }

    pub fn set_file(&mut self, part: Part, text: String) {
        let value = match part {
            Part::Settings => &mut self.settings,
            Part::Keys => {
                let value = json!({"keybindings": text, "platform": PLATFORM});
                self.keybindings = Some(value.to_string());
                return;
            }
            _ => &mut self.tasks,
        };
        let key = if part == Part::Settings {
            "settings"
        } else {
            "tasks"
        };
        *value = Some(json!({key: text}).to_string());
    }

    /// The snippet files by name, without those that would lie elsewhere.
    pub fn snippets(&self) -> Result<BTreeMap<String, String>> {
        #[derive(Default, Deserialize)]
        struct Files {
            #[serde(default)]
            snippets: BTreeMap<String, String>,
        }
        let Some(text) = &self.snippets else {
            return Ok(Default::default());
        };
        let mut files = inner::<Files>(text)?.snippets;
        files.retain(|name, _| fits(name));
        Ok(files)
    }

    pub fn set_snippets(&mut self, files: BTreeMap<String, String>) {
        self.snippets = Some(json!({"snippets": files}).to_string());
    }

    pub fn extensions(&self) -> Result<Vec<Named>> {
        let Some(text) = &self.extensions else {
            return Ok(vec![]);
        };
        let mut all = inner::<Vec<Named>>(text)?;
        all.retain(|ext| crate::registry::split(&ext.identifier.id).is_some());
        Ok(all)
    }

    pub fn set_extensions(&mut self, all: &[Named]) {
        self.extensions = Some(json!(all).to_string());
    }

    pub fn look(&self) -> Result<Look> {
        let Some(text) = &self.global_state else {
            return Ok(Look::new());
        };
        let value: Value = inner(text)?;
        let stored = value["storage"].as_object().context(INVALID)?;
        let texts = stored.iter().filter_map(|(key, value)| {
            let text = value.as_str()?;
            Some((key.clone(), text.to_owned()))
        });
        Ok(texts.collect())
    }

    pub fn set_look(&mut self, look: &Look) {
        self.global_state = Some(json!({"storage": look}).to_string());
    }
}

/// Settings without those for one computer. `others` are the ones of
/// extensions. `own` is what this computer has there now.
pub(super) fn portable(text: &str, own: &str, others: &BTreeSet<String>) -> Result<String> {
    let blank = |text: &str| crate::jsonc::jsonc(text).is_ok_and(|value| value.is_null());
    let text = if text.trim().is_empty() || blank(text) {
        "{}"
    } else {
        text
    };
    let parsed = crate::jsonc::jsonc(text).context("The settings are not valid JSON.")?;
    let own = match own.trim().is_empty() {
        true => json!({}),
        false => crate::jsonc::jsonc(own).unwrap_or_default(),
    };
    let mut text = text.to_owned();
    let all = MACHINE.iter().copied();
    for key in all.chain(others.iter().map(String::as_str)) {
        match own.get(key) {
            Some(value) if parsed.get(key) != Some(value) => {
                text = super::settings::updated(&text, key, value)?;
            }
            None if parsed.get(key).is_some() => {
                text = super::settings::without(&text, key)?;
            }
            _ => {}
        }
    }
    Ok(text)
}

/// A name for the file, which can't have every character of a profile's name.
pub(super) fn file_name(name: &str) -> String {
    let odd = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    let name = name.trim().replace(odd, "-");
    format!("{}.{ENDING}", name.trim_end_matches(['.', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written by hand after the sources of VS Code 1.150.
    const THEIRS: &str = r#"{"name":"Work","icon":"rocket",
        "settings":"{\"settings\":\"{\\n    // Mine\\n    \\\"editor.tabSize\\\": 2,\\n    \\\"git.path\\\": \\\"C:/git\\\"\\n}\"}",
        "keybindings":"{\"keybindings\":\"[]\",\"platform\":3}",
        "tasks":"{\"tasks\":null}",
        "snippets":"{\"snippets\":{\"rust.json\":\"{}\",\"../up.json\":\"{}\",\"a/b.json\":\"{}\"}}",
        "extensions":"[{\"identifier\":{\"id\":\"a.one\",\"uuid\":\"1\"},\"displayName\":\"One\",\"applicationScoped\":false},{\"identifier\":{\"id\":\"vscode.git\"},\"displayName\":\"Git\",\"disabled\":true},{\"identifier\":{\"id\":\"no name\"}}]",
        "globalState":"{\"storage\":{\"workbench.panel.alignment\":\"left\"}}",
        "mcp":"{\"mcp\":null}"}"#;

    #[test]
    fn a_file_of_vs_code_can_be_read() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Work.code-profile");
        fs::write(&path, format!("\u{feff}{THEIRS}"))?;
        let theirs = Template::read(&path)?;
        assert_eq!(theirs.name, "Work");
        assert_eq!(theirs.icon.as_deref(), Some("rocket"));
        assert!(Part::ALL.into_iter().all(|part| theirs.has(part)));
        assert!(theirs.has_look() && !theirs.has_servers());
        let settings = theirs.file(Part::Settings)?.unwrap();
        assert!(settings.contains("// Mine"));
        assert_eq!(theirs.file(Part::Keys)?.as_deref(), Some("[]"));
        assert_eq!(theirs.file(Part::Tasks)?, None);
        // Nothing gets out of the folder of the snippets.
        let snippets = theirs.snippets()?;
        assert_eq!(snippets.keys().collect::<Vec<_>>(), ["rust.json"]);
        let all = theirs.extensions()?;
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].display_name.as_deref(), Some("One"));
        assert!(!all[0].disabled && all[1].disabled);
        assert_eq!(theirs.look()?["workbench.panel.alignment"], "left");
        Ok(())
    }

    #[test]
    fn a_file_has_the_parts_as_vs_code_writes_them() -> Result<()> {
        let mut ours = Template {
            name: "Mine".into(),
            ..Default::default()
        };
        assert_eq!(ours.text()?, r#"{"name":"Mine"}"#);
        ours.set_file(Part::Settings, "{}".into());
        ours.set_file(Part::Keys, "[]".into());
        ours.set_file(Part::Tasks, "{ }".into());
        ours.set_snippets(BTreeMap::from([("a.json".into(), "{}".into())]));
        let named = |id: &str| Named {
            identifier: Id { id: id.into() },
            display_name: Some("One".into()),
            ..Default::default()
        };
        let off = Named {
            disabled: true,
            version: Some("1.2.3".into()),
            ..named("a.two")
        };
        ours.set_extensions(&[named("a.one"), off]);
        ours.set_look(&Look::from([("one".into(), "two".into())]));
        let value: Value = serde_json::from_str(&ours.text()?)?;
        assert_eq!(value["settings"], r#"{"settings":"{}"}"#);
        assert_eq!(value["tasks"], r#"{"tasks":"{ }"}"#);
        let keys: Value = serde_json::from_str(value["keybindings"].as_str().unwrap())?;
        assert_eq!(keys, json!({"keybindings":"[]", "platform":PLATFORM}));
        assert_eq!(value["snippets"], r#"{"snippets":{"a.json":"{}"}}"#);
        assert_eq!(value["globalState"], r#"{"storage":{"one":"two"}}"#);
        assert_eq!(
            serde_json::from_str::<Value>(value["extensions"].as_str().unwrap())?,
            json!([
                {"identifier":{"id":"a.one"}, "displayName":"One", "applicationScoped":false},
                {"identifier":{"id":"a.two"}, "displayName":"One", "disabled":true,
                 "version":"1.2.3", "applicationScoped":false},
            ])
        );
        assert_eq!(Template::parse(&ours.text()?)?, ours);
        Ok(())
    }

    #[test]
    fn something_else_is_not_a_profile() {
        for text in [
            "",
            "[]",
            "{}",
            r#"{"name":" "}"#,
            r#"{"name":1}"#,
            r#"{"name":"a","settings":{}}"#,
            r#"{"name":"a","settings":"{"}"#,
            r#"{"name":"a","settings":"{\"settings\":1}"}"#,
            r#"{"name":"a","snippets":"{\"snippets\":{\"a.json\":1}}"}"#,
            r#"{"name":"a","extensions":"{}"}"#,
            r#"{"name":"a","globalState":"{}"}"#,
        ] {
            let error = Template::parse(text).unwrap_err();
            assert_eq!(error.to_string(), INVALID, "{text}");
        }
        // VS Code leaves out what a profile doesn't have.
        let bare = Template::parse(r#"{"name":"a","settings":"{\"settings\":null}"}"#).unwrap();
        assert!(bare.has(Part::Settings) && !bare.has(Part::Keys));
    }

    #[test]
    fn settings_of_a_computer_stay_there() -> Result<()> {
        let others = BTreeSet::from(["demo.path".to_owned()]);
        let text = "{\n    // Mine\n    \"editor.tabSize\": 2,\n    \"git.path\": \"C:/git\",\n    \"demo.path\": \"C:/demo\"\n}";
        let read = |text: &str| crate::jsonc::jsonc(text).unwrap();
        let sent = portable(text, "", &others)?;
        assert!(sent.contains("// Mine"));
        assert_eq!(read(&sent), json!({"editor.tabSize": 2}));
        // An import doesn't change what this computer has.
        let taken = portable(
            text,
            r#"{"git.path": "D:/git", "editor.tabSize": 8}"#,
            &others,
        )?;
        assert_eq!(
            read(&taken),
            json!({"editor.tabSize": 2, "git.path": "D:/git"})
        );
        assert_eq!(portable("", "", &others)?, "{}");
        assert!(portable("{", "", &others).is_err());
        Ok(())
    }

    #[test]
    fn a_file_gets_a_name_that_every_system_takes() {
        assert_eq!(file_name("Work"), "Work.code-profile");
        assert_eq!(file_name(" a/b: c. "), "a-b- c.code-profile");
        assert!(fits("rust.json") && fits("my snippets.code-snippets"));
        for name in ["", "..", ".hidden", "a/b", r"a\b", "a:b", "a."] {
            assert!(!fits(name), "{name}");
        }
    }
}
