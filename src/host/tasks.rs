use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Review {
    #[serde(skip)]
    pub debug_terminal: bool,
    pub run: Option<String>,
    #[serde(rename = "folderToken")]
    pub folder_token: Option<u64>,
    pub name: String,
    #[serde(default, rename = "inputCommand")]
    pub input_command: bool,
    #[serde(default)]
    pub step: usize,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub more: bool,
    pub source: String,
    pub command: Vec<String>,
    pub definition: Option<String>,
    pub cwd: String,
    pub environment: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum TaskEvent {
    FolderReviewed {
        token: u64,
    },
    Detected {
        token: u64,
        items: Vec<serde_json::Value>,
    },
    Reveal {
        run: Option<String>,
    },
    /// A task took long enough to tell somebody who does something else.
    Finished {
        text: String,
    },
    Log {
        level: String,
        text: String,
    },
    InputDone {
        id: u64,
        ok: bool,
    },
    DismissReview {
        id: u64,
    },
    Started {
        run: String,
        name: String,
        #[serde(default)]
        repeatable: bool,
    },
    Output {
        run: String,
        text: String,
    },
    Ended {
        run: String,
        code: Option<i32>,
        error: Option<String>,
        cancelled: bool,
    },
}
