//! Data entering the native chat view from the extension host.
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub extension_id: String,
    pub version: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Progress {
    pub session: u64,
    pub id: u64,
    pub text: Option<String>,
    pub status: Option<String>,
    pub button: Option<Button>,
}

#[derive(Debug, Deserialize)]
pub struct Done {
    pub session: u64,
    pub id: u64,
    pub error: Option<String>,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub followups: Vec<Followup>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub id: String,
    pub extension_id: String,
    #[serde(skip_serializing)]
    pub name: String,
    #[serde(skip_serializing)]
    pub display_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub id: String,
    pub name: String,
    pub full_name: String,
    pub description: String,
    pub extension_id: String,
    pub commands: Vec<Command>,
}

#[derive(Debug, Deserialize)]
pub struct Command {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Deserialize)]
pub struct Button {
    pub handle: u64,
    pub title: String,
}

#[derive(Debug, Deserialize)]
pub struct Followup {
    pub participant: String,
    pub command: Option<String>,
    pub prompt: String,
    pub title: String,
}
