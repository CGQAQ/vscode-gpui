use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub items: Vec<Item>,
    pub running: bool,
    pub can_watch: bool,
    pub watching: bool,
    pub history_size: usize,
    pub historical: Option<HistoricalRun>,
    pub output: String,
}

#[derive(Debug, Deserialize)]
pub struct HistoricalRun {
    pub id: String,
    pub title: String,
    pub time: String,
    pub summary: String,
}

#[derive(Copy, Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Watch {
    Available,
    Active,
    Inherited,
}

#[derive(Debug, Deserialize)]
pub struct Item {
    pub watch: Option<Watch>,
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
