use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub label: String,
    pub root: Option<PathBuf>,
    pub count: u64,
    pub primary: Option<String>,
    pub secondary: Option<String>,
    pub diff_version: u64,
    pub status: Vec<StatusCommand>,
    pub status_version: u64,
    #[serde(default)]
    pub has_history_provider: bool,
    #[serde(default)]
    pub has_artifact_provider: bool,
    pub groups: Vec<Group>,
    pub actions: Vec<Vec<super::MenuEntry>>,
    pub input: Input,
    pub accept: Option<String>,
    pub command_version: u64,
}

#[derive(Debug, Deserialize)]
pub struct StatusCommand {
    pub text: String,
    pub icon: Option<char>,
    #[serde(rename = "iconId")]
    pub icon_id: Option<String>,
    pub tooltip: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Input {
    pub text: String,
    pub placeholder: String,
    pub revision: u64,
    pub visible: bool,
    pub cursor: Option<usize>,
    pub validation: Option<super::InputValidation>,
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
pub struct Group {
    pub menu: usize,
    /// The menu of the folders in the tree.
    #[serde(default)]
    pub folders: Option<usize>,
    pub handle: usize,
    pub label: String,
    pub resources: Vec<Resource>,
}

#[derive(Debug, Deserialize)]
pub struct Resource {
    pub menu: usize,
    pub handle: usize,
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    pub tooltip: String,
    pub strike: bool,
    pub faded: bool,
    /// For light and dark themes.
    #[serde(default)]
    pub icons: Option<[Option<super::TreeIcon>; 2]>,
}
