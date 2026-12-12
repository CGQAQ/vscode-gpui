use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// DAP source locations are one-based. Convert only at the native editor boundary.
#[derive(Debug, Deserialize, Serialize)]
pub struct Breakpoint {
    pub path: PathBuf,
    pub line: usize,
    pub verified: Option<bool>,
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
pub struct Frame {
    pub id: i64,
    pub name: String,
    pub path: Option<PathBuf>,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Deserialize)]
pub struct Variable {
    pub name: String,
    pub value: String,
    pub reference: i64,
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
    },
    State {
        name: String,
        status: Status,
        reason: Option<String>,
    },
    Stack {
        frames: Vec<Frame>,
        selected: i64,
    },
    Variables {
        parent: i64,
        items: Vec<Variable>,
    },
    Output {
        text: String,
    },
}
