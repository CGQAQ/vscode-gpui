//! `extensions.allowed`: which extensions can be installed and run. The rules
//! are those of `allowedExtensionsService.ts`. What the list has but nobody
//! can understand allows nothing.
use super::{Staged, details};
use anyhow::{Result, bail};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

pub const SETTING: &str = "extensions.allowed";
/// The kind of package that every system can use.
const UNIVERSAL: &str = "universal";

#[derive(Clone, Debug, PartialEq)]
pub enum Allowed {
    All,
    /// The entries of the list, by their names in small letters.
    Only(BTreeMap<String, Value>),
    /// There is a list, but nobody can read it.
    Unknown,
}

/// What a package says on the outside.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Label {
    /// Such as `win32-x64`. Without one it is for every system.
    pub platform: Option<String>,
    pub pre_release: bool,
}

/// One version of an extension, or all of them.
#[derive(Clone, Copy, Debug)]
pub struct Candidate<'a> {
    pub id: &'a str,
    pub version: Option<&'a str>,
    pub platform: Option<&'a str>,
    pub pre_release: bool,
}

impl<'a> Candidate<'a> {
    /// Whether there can be an allowed version at all.
    pub fn any(id: &'a str) -> Self {
        Self {
            id,
            version: None,
            platform: None,
            pre_release: false,
        }
    }

    pub fn new(id: &'a str, version: &'a str, label: &'a Label) -> Self {
        // A version such as 1.0.0-beta is one, whatever the package says.
        let core = version.split('+').next().unwrap_or_default();
        Self {
            id,
            version: Some(version),
            platform: label.platform.as_deref(),
            pre_release: label.pre_release || core.contains('-'),
        }
    }
}

/// `1.2.3@win32-x64` names one version for one system.
fn names(entry: &str, version: &str, platform: Option<&str>) -> bool {
    let (own, system) = match entry.split_once('@') {
        Some((own, system)) => (own, Some(system)),
        None => (entry, None),
    };
    let platform = platform.filter(|platform| *platform != UNIVERSAL);
    own == version && system.is_none_or(|own| platform.is_none_or(|platform| platform == own))
}

impl Allowed {
    pub fn new(setting: &Value) -> Self {
        let Some(list) = setting.as_object() else {
            return Self::All;
        };
        if list.len() == 1 && list.get("*") == Some(&Value::Bool(true)) {
            return Self::All;
        }
        let list = list.iter();
        Self::Only(
            list.map(|(name, value)| (name.to_ascii_lowercase(), value.clone()))
                .collect(),
        )
    }

    /// Why not, in words that follow "because".
    pub fn refusal(&self, item: Candidate) -> Option<String> {
        let list = match self {
            Self::All => return None,
            Self::Only(list) => list,
            Self::Unknown => return Some("nobody can read the allowed list".to_owned()),
        };
        let id = item.id.to_ascii_lowercase();
        let publisher = id.split_once('.').map_or(&*id, |parts| parts.0);
        let own = list.get(&id);
        let Some(value) = own.or_else(|| list.get(publisher)) else {
            let rest = list.get("*") == Some(&Value::Bool(true));
            return (!rest).then(|| "it is not in the allowed list".to_owned());
        };
        let reason = match (value, own.is_some()) {
            (Value::Bool(true), _) => return None,
            (Value::String(word), own) if word == "stable" => {
                if !item.pre_release {
                    return None;
                }
                let whose = if own {
                    "of this extension"
                } else {
                    "from this publisher"
                };
                format!("the pre-release versions {whose} are not in the allowed list")
            }
            (Value::Array(versions), true) => {
                let version = item.version?;
                let mut versions = versions.iter().filter_map(Value::as_str);
                if versions.any(|entry| names(entry, version, item.platform)) {
                    return None;
                }
                format!("the version {version} of this extension is not in the allowed list")
            }
            (_, true) => "it is not in the allowed list".to_owned(),
            _ => "the extensions from this publisher are not in the allowed list".to_owned(),
        };
        Some(reason)
    }

    /// Refuse to install this.
    pub fn check(&self, item: Candidate) -> Result<()> {
        match self.refusal(item) {
            Some(reason) => bail!("{} cannot be installed because {reason}.", item.id),
            None => Ok(()),
        }
    }

    /// Why an installed package may not run. One that nobody can read doesn't
    /// run either way.
    pub fn refusal_of(&self, package: &Path) -> Option<(String, String)> {
        if *self == Self::All {
            return None;
        }
        let read = || anyhow::Ok((details::manifest(package)?, Label::read(package)?));
        let Ok((manifest, label)) = read() else {
            let id = package.file_stem()?.to_str()?.to_ascii_lowercase();
            return Some((id, "its package cannot be read".to_owned()));
        };
        // A package that was only just downloaded has no name of its own yet.
        let id = format!("{}.{}", manifest.publisher, manifest.name).to_ascii_lowercase();
        let reason = self.refusal(Candidate::new(&id, &manifest.version, &label))?;
        Some((id, reason))
    }
}

impl Staged {
    pub fn candidate(&self) -> Candidate<'_> {
        Candidate::new(&self.id, &self.version, &self.label)
    }
}

/// The value of an attribute in the text of a tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    loop {
        let at = rest.find(name)?;
        let own = rest[..at].ends_with(|c: char| c.is_ascii_whitespace());
        rest = &rest[at + name.len()..];
        let value = rest.trim_start().strip_prefix('=').map(str::trim_start);
        let quote = value.and_then(|value| value.chars().next());
        if let (true, Some(value), Some(quote @ ('"' | '\''))) = (own, value, quote) {
            return value[1..].split_once(quote).map(|parts| parts.0);
        }
    }
}

impl Label {
    pub fn read(package: &Path) -> Result<Self> {
        let text = details::label(package)?;
        Ok(text.map(|text| Self::parse(&text)).unwrap_or_default())
    }

    fn parse(text: &str) -> Self {
        let tags = |name: &'static str| {
            text.split('<').filter(move |tag| {
                let rest = tag.strip_prefix(name);
                rest.is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_whitespace()))
            })
        };
        let platform = tags("Identity").find_map(|tag| attribute(tag, "TargetPlatform"));
        let platform = platform.filter(|name| !name.is_empty() && *name != UNIVERSAL);
        Self {
            platform: platform.map(str::to_owned),
            pre_release: tags("Property").any(|tag| {
                attribute(tag, "Id") == Some("Microsoft.VisualStudio.Code.PreRelease")
                    && attribute(tag, "Value") == Some("true")
            }),
        }
    }

    /// What the registry says counts, too.
    pub fn listed(&mut self, platform: &str, pre_release: bool) {
        if platform != UNIVERSAL {
            self.platform = Some(platform.to_owned());
        }
        self.pre_release |= pre_release;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn label(platform: &str, pre_release: bool) -> Label {
        Label {
            platform: Some(platform.to_owned()),
            pre_release,
        }
    }

    fn refusal(list: Value, id: &str, version: &str, label: &Label) -> String {
        let allowed = Allowed::new(&list);
        let reason = allowed.refusal(Candidate::new(id, version, label));
        reason.unwrap_or_default()
    }

    fn any(list: Value, id: &str) -> String {
        let reason = Allowed::new(&list).refusal(Candidate::any(id));
        reason.unwrap_or_default()
    }

    #[test]
    fn without_a_list_everything_is_allowed() {
        for list in [Value::Null, json!("*"), json!(["a.b"]), json!({"*": true})] {
            assert_eq!(Allowed::new(&list), Allowed::All);
        }
        assert_eq!(Allowed::All.refusal(Candidate::any("a.b")), None);
        // An empty list allows nothing, and so does one that nobody can read.
        assert_eq!(any(json!({}), "a.b"), "it is not in the allowed list");
        assert!(Allowed::Unknown.refusal(Candidate::any("a.b")).is_some());
        assert!(Allowed::Unknown.check(Candidate::any("a.b")).is_err());
    }

    #[test]
    fn the_extension_counts_more_than_its_publisher_and_both_more_than_the_rest() {
        let list = json!({"*": true, "Bad": false, "bad.Good": true, "ok.worse": false});
        let any = |id| any(list.clone(), id);
        assert_eq!(any("any.one"), "");
        assert_eq!(any("BAD.good"), "");
        let publisher = "the extensions from this publisher are not in the allowed list";
        assert_eq!(any("bad.other"), publisher);
        assert_eq!(any("ok.worse"), "it is not in the allowed list");
        assert_eq!(any("ok.better"), "");
    }

    #[test]
    fn only_a_clear_yes_opens_the_rest() {
        for rest in [json!("stable"), json!(false), json!(["1.0.0"]), json!(null)] {
            let list = json!({"*": rest, "good": true});
            assert!(!any(list.clone(), "a.b").is_empty(), "{rest}");
            assert!(any(list, "good.b").is_empty());
        }
    }

    #[test]
    fn stable_leaves_out_pre_releases() {
        let list = json!({"pub": "stable", "one.tool": "stable"});
        for (id, whose) in [
            ("pub.any", "from this publisher"),
            ("one.tool", "of this extension"),
        ] {
            let refusal = |version, label: Label| refusal(list.clone(), id, version, &label);
            assert_eq!(refusal("1.0.0", Label::default()), "");
            assert_eq!(refusal("1.0.0+a-b", Label::default()), "");
            let text = format!("the pre-release versions {whose} are not in the allowed list");
            assert_eq!(refusal("1.1.0", label("universal", true)), text);
            assert_eq!(refusal("1.1.0-beta", Label::default()), text);
        }
    }

    #[test]
    fn versions_can_be_for_one_system() {
        let list = json!({"a.b": ["1.2.3", "2.0.0@win32-x64", "3.0.0-beta@linux-x64", 4]});
        let on = |version, platform| refusal(list.clone(), "a.b", version, &label(platform, false));
        assert_eq!(on("1.2.3", "darwin-arm64"), "");
        assert_eq!(on("2.0.0", "win32-x64"), "");
        assert_eq!(on("2.0.0", "universal"), "");
        assert_eq!(on("3.0.0-beta", "linux-x64"), "");
        for (version, platform) in [
            ("2.0.0", "linux-x64"),
            ("1.2.4", "win32-x64"),
            ("4", "universal"),
        ] {
            let text =
                format!("the version {version} of this extension is not in the allowed list");
            assert_eq!(on(version, platform), text);
        }
        // Whether it has any allowed version is another question.
        assert_eq!(any(list, "a.b"), "");
        // A publisher has no versions.
        assert!(!any(json!({"a": ["1.0.0"]}), "a.b").is_empty());
    }

    #[test]
    fn what_nobody_understands_allows_nothing() {
        for value in [
            json!(null),
            json!("Stable"),
            json!(1),
            json!({"supported": true}),
        ] {
            assert!(!any(json!({"a.b": value}), "a.b").is_empty(), "{value}");
            assert!(!any(json!({"a": value}), "a.b").is_empty(), "{value}");
        }
    }

    #[test]
    fn a_package_says_for_which_system_it_is_and_whether_it_is_a_pre_release() {
        let mut found = Label::parse(
            r#"<?xml version="1.0"?><PackageManifest><Metadata>
            <Identity Language="en-US" Id="b" Version="1.0.0" Publisher="a" TargetPlatform="win32-x64" />
            <Properties><Property Id="Microsoft.VisualStudio.Code.Engine" Value="true"/>
            <Property Id="Microsoft.VisualStudio.Code.PreRelease" Value='true' /></Properties>"#,
        );
        assert_eq!(found, label("win32-x64", true));
        // The registry can add to that, but not take it away.
        found.listed("universal", false);
        assert_eq!(found, label("win32-x64", true));
        let plain = r#"<Identity Id="TargetPlatform" NoTargetPlatform="x" Version="1"/>
            <Property Id="Microsoft.VisualStudio.Code.PreRelease" Value="false"/>"#;
        let mut found = Label::parse(plain);
        assert_eq!(found, Label::default());
        found.listed("linux-x64", true);
        assert_eq!(found, label("linux-x64", true));
    }
}
