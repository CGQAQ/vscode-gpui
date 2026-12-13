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
}

#[derive(Debug, Deserialize)]
pub struct Done {
    pub session: u64,
    pub id: u64,
    pub error: Option<String>,
    #[serde(default)]
    pub cancelled: bool,
}
