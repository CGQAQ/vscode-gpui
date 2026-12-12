use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// DAP source locations are one-based. Convert only at the native editor boundary.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Breakpoint {
    pub path: PathBuf,
    pub line: usize,
    pub verified: Option<bool>,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_message: Option<String>,
    #[serde(skip_serializing)]
    pub message: Option<String>,
}

// Only the debugger owns binding status. Session snapshots retain the VS Code
// identity and expressions, never a previous adapter's verification result.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FunctionBreakpoint {
    pub id: String,
    pub function_name: String,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing)]
    pub verified: Option<bool>,
    #[serde(skip_serializing)]
    pub message: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Frame {
    pub id: i64,
    pub name: String,
    pub path: Option<PathBuf>,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Default, Deserialize)]
pub struct Variable {
    pub name: String,
    pub value: String,
    pub reference: i64,
    #[serde(default)]
    pub editable: bool,
    #[serde(default)]
    pub failed: bool,
}

#[derive(Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    #[default]
    Idle,
    Starting,
    Running,
    Paused,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Update {
    Points {
        points: Vec<Breakpoint>,
        #[serde(default)]
        functions: Vec<FunctionBreakpoint>,
    },
    State {
        name: String,
        status: Status,
        reason: Option<String>,
    },
    Stack {
        frames: Vec<Frame>,
        selected: i64,
        context: String,
    },
    Watch {
        context: String,
        item: Variable,
    },
    Variables {
        parent: i64,
        items: Vec<Variable>,
    },
    Output {
        text: String,
    },
}
