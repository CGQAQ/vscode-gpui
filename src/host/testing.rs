use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub items: Vec<Item>,
    pub running: bool,
    pub can_watch: bool,
    pub watching: bool,
    pub history_size: usize,
    pub historical: Option<HistoricalRun>,
    #[serde(default)]
    pub refreshing: bool,
    /// Whether tests are a list and not a tree.
    #[serde(default)]
    pub list: bool,
    /// `location`, `status` or `duration`.
    #[serde(default)]
    pub sorting: String,
    /// Whether somebody has hidden a test.
    #[serde(default)]
    pub hides: bool,
    #[serde(default)]
    pub can_run: bool,
    #[serde(default)]
    pub can_debug: bool,
    #[serde(default)]
    pub can_cover: bool,
    /// Whether an extension knows which code a test is about.
    #[serde(default)]
    pub relates_code: bool,
    /// Whether an extension knows the tests of a piece of code.
    #[serde(default)]
    pub relates_tests: bool,
    #[serde(default)]
    pub counts: Counts,
}

/// How the tests ended that run now, or else those of the last run.
#[derive(Debug, Default, Deserialize)]
pub struct Counts {
    pub passed: u64,
    pub failed: u64,
    pub skipped: u64,
}

/// The tests of an open file that start on one line.
#[derive(Clone, Debug, Deserialize)]
pub struct Mark {
    pub line: usize,
    pub column: usize,
    pub tests: Vec<Marked>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Marked {
    pub id: String,
    pub label: String,
    /// The label, or more if another test of the line has the same one.
    pub name: String,
    /// Its place in the menu of the line.
    pub rank: usize,
    /// Whether it has tests of its own.
    pub group: bool,
    pub run: bool,
    pub debug: bool,
    pub coverage: bool,
    /// Whether there is a choice of profiles.
    pub other: bool,
    /// The number of its menu in `testing/item/gutter`.
    pub menu: Option<usize>,
    pub state: State,
    pub retired: bool,
    /// Whether its last run left a message.
    pub says: bool,
}

/// What a run wrote and found since the last message about it.
#[derive(Debug, Default, Deserialize)]
pub struct RunPatch {
    /// The number of its menu in `testing/item/result`.
    pub menu: Option<usize>,
    pub id: String,
    pub order: u64,
    pub name: String,
    pub running: bool,
    pub continuous: bool,
    pub quiet: bool,
    pub tasks: Vec<Task>,
    pub tests: Vec<Test>,
    pub output: Vec<Written>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Task {
    pub menu: Option<usize>,
    pub name: String,
    pub running: bool,
    #[serde(default)]
    pub coverage: bool,
}

#[derive(Debug, Deserialize)]
pub struct Written {
    pub task: usize,
    pub text: String,
    /// The line that it is about, if no test wrote it.
    pub at: Option<Place>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Place {
    pub uri: String,
    pub path: Option<PathBuf>,
    pub start: crate::document::Pos,
    pub end: crate::document::Pos,
}

impl Place {
    /// Its file, or its URI if that is no file.
    pub fn name(&self) -> &Path {
        self.path.as_deref().unwrap_or(Path::new(&self.uri))
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct Test {
    pub menu: Option<usize>,
    pub id: String,
    pub label: String,
    /// The nearest one first.
    pub parents: Vec<String>,
    pub at: Option<Place>,
    pub run: bool,
    pub debug: bool,
    /// One for each task of the run.
    pub states: Vec<State>,
    pub messages: Vec<Message>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum State {
    #[default]
    Unset,
    Queued,
    Running,
    Passed,
    Failed,
    Skipped,
    Errored,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Message {
    /// The bytes of the task's output that the test wrote.
    Output {
        task: usize,
        from: usize,
        to: usize,
        /// The line that it is about.
        at: Option<Place>,
    },
    Error(Box<Failure>),
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Failure {
    /// What the host calls it.
    pub handle: Option<u64>,
    /// The numbers of its menus in the tree and above its text.
    pub menu: Option<usize>,
    pub content: Option<usize>,
    pub task: usize,
    pub text: String,
    #[serde(default)]
    pub markdown: bool,
    pub expected: Option<String>,
    pub actual: Option<String>,
    pub location: Option<Place>,
    #[serde(default)]
    pub stack: Vec<Frame>,
    /// Its first line without colours and Markdown, and how many follow.
    #[serde(skip)]
    pub title: (String, usize),
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Frame {
    pub label: String,
    pub at: Option<Place>,
    /// Whether nobody knows its line.
    #[serde(default)]
    pub rough: bool,
}

impl Failure {
    /// The files that it is about, with a line in each. Only the first line in
    /// a file counts.
    pub fn places(&self) -> impl Iterator<Item = (&Path, usize)> {
        let frames = self.stack.iter().filter(|frame| !frame.rough);
        let frames = frames.filter_map(|frame| frame.at.as_ref());
        let places = self.location.iter().chain(frames);
        places.map(|at| (at.name(), at.start.line))
    }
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
    /// The number of its menu in `testing/item/context`.
    pub menu: Option<usize>,
    pub watch: Option<Watch>,
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub icons: Vec<super::TextIcon>,
    pub description: Option<String>,
    pub depth: usize,
    pub expandable: bool,
    pub expanded: bool,
    pub runnable: bool,
    #[serde(default)]
    pub debugs: bool,
    #[serde(default)]
    pub covers: bool,
    /// The extension can look for its tests again.
    #[serde(default)]
    pub refreshes: bool,
    /// Whether there is a choice of profiles.
    #[serde(default)]
    pub other: bool,
    #[serde(default)]
    pub hidden: bool,
    pub error: String,
    pub path: Option<PathBuf>,
    pub line: usize,
    pub column: usize,
    pub state: String,
    pub duration: Option<f64>,
    /// The code or the test has changed since the test ran.
    #[serde(default)]
    pub outdated: bool,
    /// The extension looks for its tests.
    #[serde(default)]
    pub busy: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
pub struct CoverageCount {
    pub covered: u64,
    pub total: u64,
}

#[derive(Debug, Deserialize)]
pub struct CoverageFile {
    pub id: String,
    pub path: PathBuf,
    pub task: String,
    pub covered: u64,
    pub total: u64,
    #[serde(default)]
    pub branches: Option<CoverageCount>,
    #[serde(default)]
    pub functions: Option<CoverageCount>,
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
    /// Only declarations have one.
    #[serde(default)]
    pub name: String,
    pub missed_branches: u32,
    #[serde(default)]
    pub arms: Vec<CoverageArm>,
}

/// One branch of a statement.
#[derive(Debug, Deserialize)]
pub struct CoverageArm {
    pub start: crate::document::Pos,
    pub end: crate::document::Pos,
    pub count: u64,
    /// The report doesn't have its place, only the end of the statement.
    #[serde(default)]
    pub point: bool,
}

#[derive(Debug, Deserialize)]
pub struct CoverageDetails {
    pub id: String,
    pub request: u64,
    pub test: Option<usize>,
    /// Whether the Test Coverage view asked, and not the editor.
    #[serde(default)]
    pub view: bool,
    /// Whether it is for editors beside the active one.
    #[serde(default)]
    pub beside: bool,
    pub entries: Vec<CoverageEntry>,
    pub error: Option<String>,
}
