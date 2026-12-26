//! Extensions in a folder that the user does not trust. The app says how the
//! extension host starts, and the host says what this means for each of them.
use crate::workspace::canonicalize;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The user can know better than the manifest of an extension.
pub const SUPPORT: &str = "extensions.supportUntrustedWorkspaces";

/// The same for folders that aren't on a disk.
pub const VIRTUAL: &str = "extensions.supportVirtualWorkspaces";

/// The user can move an extension to the other side.
pub const KINDS: &str = "remote.extensionKind";

/// Something on another computer, with its address.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Place {
    pub uri: String,
    pub name: String,
}

/// Several folders of another computer, or a workspace with a file.
#[derive(Debug, PartialEq, Serialize)]
pub struct Layout {
    pub folders: Vec<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// An extension of another computer that has a copy here.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Copied {
    /// Its address over there.
    location: String,
    /// It came with the server.
    pub builtin: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    uuid: Option<String>,
}

/// The extensions of the other computer. The roots from `first` on are theirs.
#[derive(Debug, PartialEq, Serialize)]
pub struct Far {
    pub first: usize,
    pub extensions: Vec<Copied>,
}

/// How an extension host starts in Restricted Mode.
#[derive(Debug, PartialEq, Serialize)]
pub struct Mode {
    support: Value,
    /// Which of the extensions lie in the folder itself. They never run.
    inside: Vec<usize>,
    /// The folder is on this other computer. Only those that can reach it run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// The user trusts that folder.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub granted: bool,
    /// On which side the user wants some extensions.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub kinds: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub far: Option<Far>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    /// Extensions provide these folders.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folders: Option<Vec<Place>>,
    /// Which extensions the user thinks can work there.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub wishes: Value,
}

impl Mode {
    /// `user` has the settings of the user. Nothing that the folder says counts.
    pub fn new(user: &Value, folders: &[PathBuf], extensions: &[PathBuf]) -> Self {
        let support = Some(&user[SUPPORT]).filter(|value| value.is_object());
        let real: Vec<_> = folders.iter().map(|dir| canonicalize(dir).ok()).collect();
        let within = |path: &Path| {
            let holds = |dir: &PathBuf| path.starts_with(dir);
            folders.iter().chain(real.iter().flatten()).any(holds)
        };
        // One that nobody can find may be anywhere.
        let is_inside = |path: &PathBuf| {
            std::path::absolute(path).map_or(true, |path| within(&path))
                || canonicalize(path).map_or(true, |path| within(&path))
        };
        let inside = extensions.iter().enumerate();
        Self {
            support: support.cloned().unwrap_or_else(|| json!({})),
            inside: (inside.filter(|(_, path)| is_inside(path)))
                .map(|(ix, _)| ix)
                .collect(),
            remote: None,
            granted: false,
            kinds: Value::Null,
            far: None,
            folder: None,
            layout: None,
            folders: None,
            wishes: Value::Null,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Off {
    /// It doesn't say that it can do without trust.
    Trust,
    /// It lies in the folder.
    Folder,
    /// It needs one that is off.
    Dependency,
    /// It runs where the folder is, and it isn't installed there.
    Remote,
    /// It runs on this computer, and it is only installed on the other one.
    Local,
    /// It needs a folder on a disk.
    Virtual,
}

/// What Restricted Mode takes away from an extension.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Limits {
    /// Without this it runs, but can do less.
    pub off: Option<Off>,
    by: Option<String>,
    /// What the extension says about it.
    text: Option<String>,
}

impl Limits {
    /// Whether trust would change it. Others are off because of their place.
    pub fn wait_for_trust(&self) -> bool {
        matches!(self.off, Some(Off::Trust | Off::Folder | Off::Dependency))
    }

    /// Why the extension is off, in a few words.
    pub fn reason(&self) -> Option<String> {
        Some(match (self.off?, &self.by) {
            (Off::Dependency, Some(id)) => format!("Requires {id}, which is off here"),
            (Off::Remote, _) => "Not installed where the folder is".into(),
            (Off::Local, _) => "Not installed on this computer".into(),
            (Off::Folder, _) => "Comes with a folder that you don't trust".into(),
            (Off::Virtual, _) => "Doesn't support virtual workspaces".into(),
            _ => "Off in Restricted Mode".into(),
        })
    }

    /// The whole story, in the words of the extension if it has some.
    pub fn about(&self) -> String {
        let text = self.text.as_deref().map_or("", str::trim);
        if !text.is_empty() {
            return text.to_owned();
        }
        let usual = match (self.off, &self.by) {
            (Some(Off::Dependency), Some(id)) => {
                return format!("This extension needs {id}, which is off in Restricted Mode.");
            }
            (Some(Off::Remote), _) => {
                "This extension is disabled in this workspace because it is defined to run in the remote extension host. Please install the extension there to enable."
            }
            (Some(Off::Local), _) => {
                "This extension is disabled in this workspace because it is defined to run in the local extension host. Please install the extension locally to enable."
            }
            (Some(Off::Virtual), _) => {
                "This extension has been disabled because it does not support virtual workspaces."
            }
            (Some(Off::Folder), _) => {
                "This extension comes with the folder, so it runs when you trust the folder."
            }
            (Some(_), _) => {
                "This extension has been disabled because the current workspace is not trusted."
            }
            (None, _) => {
                "This extension has limited features because the current workspace is not trusted."
            }
        };
        usual.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn inside(folders: &[PathBuf], extensions: &[PathBuf]) -> Vec<usize> {
        Mode::new(&Value::Null, folders, extensions).inside
    }

    #[test]
    fn extensions_of_the_folder_are_known_by_every_name() {
        let dir = tempfile::tempdir().unwrap();
        let home = canonicalize(dir.path()).unwrap();
        let folder = home.join("work");
        for name in ["work/own/deep", "work-tools", "other"] {
            fs::create_dir_all(home.join(name)).unwrap();
        }
        fs::write(folder.join("packed.vsix"), "").unwrap();
        let paths = [
            folder.join("own/deep"),
            home.join("work-tools"),
            folder.join("packed.vsix"),
            home.join("other/../work/own"),
            home.join("other"),
            folder.clone(),
            home.join("gone"),
        ];
        let folders = [folder];
        assert_eq!(inside(&folders, &paths), [0, 2, 3, 5, 6]);
        assert_eq!(inside(&[], &paths), [6]);
        // The folder can be known by a name that isn't its own.
        let around = [home.join("other/../work")];
        assert_eq!(inside(&around, &paths), [0, 2, 3, 5, 6]);
    }

    #[cfg(unix)]
    #[test]
    fn links_lead_neither_into_nor_out_of_the_folder() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let home = canonicalize(dir.path()).unwrap();
        fs::create_dir_all(home.join("work/own")).unwrap();
        fs::create_dir_all(home.join("other")).unwrap();
        symlink(home.join("work/own"), home.join("in")).unwrap();
        symlink(home.join("other"), home.join("work/out")).unwrap();
        let paths = [home.join("in"), home.join("work/out"), home.join("other")];
        assert_eq!(inside(&[home.join("work")], &paths), [0, 1]);
    }

    #[test]
    fn trust_does_not_help_one_in_the_wrong_place() {
        let waits = |off: Value| {
            let limits: Limits = serde_json::from_value(json!({"off": off})).unwrap();
            limits.wait_for_trust()
        };
        assert!(["trust", "folder", "dependency"].map(|off| waits(json!(off))) == [true; 3]);
        assert!([json!("remote"), json!("local"), Value::Null].map(waits) == [false; 3]);
    }

    #[test]
    fn only_a_list_of_the_user_counts() {
        let support = |value| Mode::new(&json!({SUPPORT: value}), &[], &[]).support;
        let own = json!({"a.b": {"supported": true}});
        assert_eq!(support(own.clone()), own);
        for other in [json!(true), json!("a.b"), json!([own]), Value::Null] {
            assert_eq!(support(other), json!({}));
        }
        let text = serde_json::to_string(&Mode::new(&Value::Null, &[], &[])).unwrap();
        assert_eq!(text, r#"{"support":{},"inside":[]}"#);
    }

    #[test]
    fn every_extension_says_why_it_is_off_or_what_it_lacks() {
        let limits = |value| serde_json::from_value::<Limits>(value).unwrap();
        let limited = limits(json!({"text": "No remote schemas."}));
        assert_eq!(limited.reason(), None);
        assert_eq!(limited.about(), "No remote schemas.");
        let off = limits(json!({"off": "trust", "text": " "}));
        assert_eq!(off.reason().unwrap(), "Off in Restricted Mode");
        assert!(off.about().contains("has been disabled"));
        let needs = limits(json!({"off": "dependency", "by": "a.b"}));
        assert_eq!(needs.reason().unwrap(), "Requires a.b, which is off here");
        assert!(needs.about().contains("a.b"));
        let own = limits(json!({"off": "folder"}));
        assert!(own.reason().unwrap().contains("don't trust"));
        assert!(serde_json::from_value::<Limits>(json!({"off": "maybe"})).is_err());
    }
}
