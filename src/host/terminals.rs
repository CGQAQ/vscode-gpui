use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Debug, Deserialize)]
pub struct TerminalEvent {
    pub id: u64,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Debug, Deserialize)]
pub struct Launch {
    pub name: String,
    pub cwd: PathBuf,
    pub custom: bool,
    pub shell: Option<PathBuf>,
    pub args: Vec<String>,
    pub env: BTreeMap<String, Option<String>>,
    pub strict: bool,
    pub message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    Open {
        #[serde(flatten)]
        config: Box<Launch>,
    },
    Data {
        text: String,
    },
    Input {
        text: String,
    },
    Show {
        preserve_focus: bool,
    },
    Hide,
    ShowTasks {
        preserve_focus: bool,
    },
    HideTasks,
    Title {
        name: String,
    },
    Close,
}
