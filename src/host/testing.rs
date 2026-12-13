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

#[derive(Debug, Deserialize)]
pub struct CoverageFile {
    pub id: String,
    pub path: PathBuf,
    pub task: String,
    pub covered: u64,
    pub total: u64,
    #[serde(default)]
    pub tests: Vec<usize>,
}

#[derive(Debug, Deserialize)]
pub struct CoverageTest {
    pub label: String,
    pub description: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverageEntry {
    pub start: crate::document::Pos,
    pub end: crate::document::Pos,
    pub count: u64,
    pub declaration: bool,
    pub missed_branches: u32,
}

#[derive(Debug, Deserialize)]
pub struct CoverageDetails {
    pub id: String,
    pub request: u64,
    pub test: Option<usize>,
    pub entries: Vec<CoverageEntry>,
    pub error: Option<String>,
}
