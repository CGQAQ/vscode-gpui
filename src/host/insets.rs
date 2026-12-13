use serde::Deserialize;
use serde_json::Value;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Request {
    Open(View),
    Post {
        request_id: u64,
        handle: u64,
        generation: u64,
        #[serde(default)]
        message: Value,
    },
    Dispose {
        handle: u64,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub handle: u64,
    pub generation: u64,
    pub tab_id: String,
    pub diff_version: Option<u64>,
    pub path: Option<PathBuf>,
    pub uri: Option<String>,
    pub line: usize,
    pub height: usize,
    pub html: String,
    pub enable_scripts: bool,
    pub roots: Vec<PathBuf>,
}
