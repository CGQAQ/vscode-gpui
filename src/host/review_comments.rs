//! Display data stays separate from the command objects retained by Code OSS.
use super::*;

pub type Range = [usize; 4];
pub type Key = (u64, u64);

#[derive(Debug, Deserialize, Default)]
pub struct Snapshot {
    pub resource: Option<String>,
    pub path: Option<PathBuf>,
    pub controllers: Vec<Controller>,
    pub threads: Vec<Thread>,
    pub reveal: Option<Reveal>,
    pub hide: Option<Reveal>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Controller {
    pub handle: u64,
    pub label: String,
    pub ranges: Vec<Range>,
    pub file_comments: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reveal {
    pub controller: u64,
    pub handle: u64,
    pub comment: Option<u64>,
    #[serde(default)]
    pub focus_reply: bool,
    #[serde(default)]
    pub preserve_focus: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub controller: u64,
    pub handle: u64,
    pub revision: u64,
    pub owner: String,
    pub uri: String,
    pub path: Option<PathBuf>,
    pub range: Option<Range>,
    pub label: Option<String>,
    pub resolved: bool,
    /// Neither of the two if the extension gave no state.
    #[serde(default)]
    pub unresolved: bool,
    pub outdated: bool,
    pub expanded: bool,
    pub draft: bool,
    pub can_reply: bool,
    pub placeholder: Option<String>,
    pub actions: Vec<Command>,
    pub reply_actions: Vec<Command>,
    pub comments: Vec<Comment>,
}

impl Thread {
    pub fn key(&self) -> Key {
        (self.controller, self.handle)
    }
    pub fn line(&self) -> usize {
        self.range.map_or(0, |r| r[0])
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: u64,
    pub author: String,
    pub body: String,
    pub markdown: bool,
    pub label: Option<String>,
    pub timestamp: Option<String>,
    pub editing: bool,
    pub actions: Vec<Command>,
    pub edit_actions: Vec<Command>,
    pub reactions: Vec<Reaction>,
}

#[derive(Debug, Deserialize)]
pub struct Reaction {
    pub label: String,
    pub count: usize,
    pub active: bool,
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    pub id: String,
    pub label: String,
    pub when_empty: bool,
    pub when_filled: bool,
}

impl Command {
    pub fn enabled(&self, filled: bool) -> bool {
        if filled {
            self.when_filled
        } else {
            self.when_empty
        }
    }
}
