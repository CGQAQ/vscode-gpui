//! What extensions say about folders that nobody trusts, and about folders
//! that are not on a disk.
use super::details;
use anyhow::Result;
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Off,
    Limited,
    Full,
}

impl Level {
    pub fn parse(value: &Value) -> Option<Self> {
        match value {
            Value::Bool(true) => Some(Self::Full),
            Value::Bool(false) => Some(Self::Off),
            Value::String(text) if text == "limited" => Some(Self::Limited),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Support {
    pub id: String,
    pub version: String,
    /// Themes and the like have no code.
    pub runs: bool,
    pub untrusted: Level,
    pub virtual_folders: Level,
    /// The extensions that it needs. It can't do more than they do.
    pub needs: Vec<String>,
}

impl Support {
    pub fn read(package: &Path) -> Result<Self> {
        let text = details::text(package, "package.json", details::MANIFEST_LIMIT)?;
        Ok(Self::parse(&serde_json::from_str(
            text.trim_start_matches('\u{feff}'),
        )?))
    }

    fn parse(manifest: &Value) -> Self {
        let says = &manifest["capabilities"];
        let level =
            |value: &Value| Level::parse(value).or_else(|| Level::parse(&value["supported"]));
        let runs = ["main", "browser"]
            .iter()
            .any(|entry| manifest[entry].is_string());
        let needs = manifest["extensionDependencies"].as_array();
        let needs = needs.into_iter().flatten().filter_map(Value::as_str);
        let name = |key: &str| manifest[key].as_str().unwrap_or_default();
        Self {
            id: format!("{}.{}", name("publisher"), name("name")).to_ascii_lowercase(),
            version: name("version").to_owned(),
            runs,
            untrusted: match runs {
                true => {
                    Level::parse(&says["untrustedWorkspaces"]["supported"]).unwrap_or(Level::Off)
                }
                false => Level::Full,
            },
            virtual_folders: level(&says["virtualWorkspaces"]).unwrap_or(Level::Full),
            needs: needs.map(str::to_ascii_lowercase).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn levels(manifest: Value) -> (Level, Level) {
        let support = Support::parse(&manifest);
        (support.untrusted, support.virtual_folders)
    }

    #[test]
    fn the_manifest_decides_and_silence_means_no_trust_but_any_folder() {
        assert_eq!(levels(json!({"main":"a.js"})), (Level::Off, Level::Full));
        assert_eq!(levels(json!({})), (Level::Full, Level::Full));
        let says = |untrusted: Value, folders: Value| {
            levels(json!({"browser":"a.js", "capabilities": {
                "untrustedWorkspaces": {"supported": untrusted}, "virtualWorkspaces": folders,
            }}))
        };
        assert_eq!(says(json!(true), json!(false)), (Level::Full, Level::Off));
        assert_eq!(
            says(
                json!("limited"),
                json!({"supported":"limited", "description":"No search"})
            ),
            (Level::Limited, Level::Limited)
        );
        assert_eq!(
            says(json!("maybe"), json!("maybe")),
            (Level::Off, Level::Full)
        );
    }

    #[test]
    fn a_folder_with_an_extension_is_read_like_a_package() -> Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(
            dir.path().join("package.json"),
            "\u{feff}{\"publisher\":\"Pub\",\"name\":\"two\",\"extensionDependencies\":[\"Pub.One\"]}",
        )?;
        let support = Support::read(dir.path())?;
        assert_eq!(
            (&*support.id, &*support.needs),
            ("pub.two", &["pub.one".to_owned()][..])
        );
        Ok(())
    }
}
