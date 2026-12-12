use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Default, Deserialize)]
pub struct Snapshot {
    pub items: Vec<Item>,
    pub running: bool,
    pub output: String,
}

#[derive(Debug, Deserialize)]
pub struct Item {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub depth: usize,
    pub expandable: bool,
    pub expanded: bool,
    pub runnable: bool,
    pub error: String,
    pub path: Option<PathBuf>,
    pub line: usize,
    pub column: usize,
    pub state: String,
    pub duration: Option<f64>,
}
