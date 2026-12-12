use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
pub struct Preview {
    pub text: String,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub data: String,
}

#[derive(Debug, Deserialize)]
pub struct Cell {
    pub handle: u64,
    pub markup: bool,
    pub language: String,
    pub text: String,
    pub output: String,
    #[serde(default)]
    pub previews: Vec<Preview>,
}

#[derive(Debug, Deserialize)]
pub struct NotebookEvent {
    pub id: String,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    Opened {
        path: PathBuf,
        view_type: String,
        language: String,
        cells: Vec<Cell>,
    },
    Reveal,
    Output {
        handle: u64,
        output: String,
        #[serde(default)]
        previews: Vec<Preview>,
        running: bool,
        success: Option<bool>,
        dirty: bool,
    },
    Saved {
        revision: u64,
        clean: bool,
    },
    Failed {
        message: String,
    },
}
