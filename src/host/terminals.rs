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
    #[serde(rename = "parentId")]
    pub parent_id: Option<u64>,
    pub cwd: PathBuf,
    pub custom: bool,
    #[serde(default)]
    pub task: bool,
    pub shell: Option<PathBuf>,
    pub integration: Option<ShellIntegration>,
    pub args: Vec<String>,
    pub env: BTreeMap<String, Option<String>>,
    pub strict: bool,
    pub message: Option<String>,
    #[serde(default, rename = "linkProvider")]
    pub link_provider: bool,
    #[serde(default, rename = "quickFixes")]
    pub quick_fixes: bool,
    #[serde(default, rename = "dataEvents")]
    pub data_events: bool,
}

#[derive(Debug, Deserialize)]
pub struct ShellIntegration {
    pub shell: PathBuf,
    pub args: Vec<String>,
    pub env: BTreeMap<String, Option<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub id: u64,
    pub start_index: usize,
    pub length: usize,
    pub label: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    Open {
        #[serde(flatten)]
        config: Box<Launch>,
    },
    Find {
        command: String,
    },
    QuickFixes {
        session: Option<u64>,
    },
    QuickFixInput {
        session: u64,
        text: String,
        run: bool,
    },
    LinkProvider {
        enabled: bool,
    },
    DataEvents {
        enabled: bool,
    },
    Links {
        session: u64,
        links: Vec<Link>,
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
    StopTask,
    Close,
}
