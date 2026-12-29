use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Debug, Deserialize)]
pub struct TerminalEvent {
    pub id: u64,
    /// For a shell of the workbench, not for a terminal of an extension.
    #[serde(default)]
    pub own: bool,
    #[serde(flatten)]
    pub action: Action,
}

/// A terminal profile of an extension.
#[derive(Clone, Debug, Deserialize)]
pub struct Offer {
    pub id: String,
    pub label: String,
    /// The extension.
    pub owner: String,
    pub icon: Option<String>,
    pub color: Option<String>,
}

/// How a task is doing.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TaskState {
    Running,
    Succeeded,
    Errors,
    Warnings,
    Infos,
}

/// What a debugger runs in a terminal outside of the app. Passwords can be in
/// its words and variables, so no log gets them.
#[derive(Deserialize)]
pub struct Outside {
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, Option<String>>,
}

impl std::fmt::Debug for Outside {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Outside { .. }")
    }
}

/// What an extension does to a variable of the shells.
#[derive(Clone, Deserialize, PartialEq)]
pub struct Change {
    pub extension: String,
    pub variable: String,
    pub value: String,
    /// The number of the API: replace, append or prepend.
    pub kind: u8,
    /// Before the shell starts.
    pub create: bool,
    /// By the shell integration.
    pub scripts: bool,
}

/// What all extensions add to the shells of a folder.
#[derive(Clone, Default, Deserialize)]
pub struct Contribution {
    pub changes: Vec<Change>,
    /// The names of the extensions by their ID, and what they say about it.
    pub about: BTreeMap<String, String>,
    /// All of it to read, as Markdown.
    pub report: String,
    /// The same for the server of another computer, as VS Code writes it.
    #[serde(default)]
    pub raw: serde_json::Value,
}

impl std::fmt::Debug for Contribution {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Contribution { .. }")
    }
}

#[derive(Debug, Deserialize)]
pub struct Launch {
    pub name: String,
    /// The name is a stand-in, so the terminal is named like a shell.
    #[serde(default)]
    pub unnamed: bool,
    pub icon: Option<String>,
    /// The icon in light and dark themes, if it has no name.
    pub picture: Option<[PathBuf; 2]>,
    pub color: Option<String>,
    #[serde(rename = "parentId")]
    pub parent_id: Option<u64>,
    /// The parent is a shell of the workbench.
    #[serde(default, rename = "parentOwn")]
    pub parent_own: bool,
    /// Nobody sees it before the extension shows it.
    #[serde(default)]
    pub hidden: bool,
    pub editor: Option<super::Placement>,
    pub cwd: PathBuf,
    pub custom: bool,
    #[serde(default)]
    pub task: bool,
    pub shell: Option<PathBuf>,
    /// What the scripts of the shell sign their reports with.
    pub secret: Option<String>,
    pub args: Vec<String>,
    /// The arguments are one text for a program of Windows.
    #[serde(default)]
    pub line: bool,
    pub env: BTreeMap<String, Option<String>>,
    pub strict: bool,
    /// Without what the files of the login shell set.
    #[serde(skip)]
    pub bare: bool,
    pub message: Option<String>,
    /// The terminal of a task that is done. This one takes its place, below
    /// its text or without it.
    pub replaces: Option<u64>,
    #[serde(default)]
    pub clear: bool,
    #[serde(default, rename = "linkProvider")]
    pub link_provider: bool,
    pub completions: Option<CompletionOptions>,
    #[serde(default, rename = "dataEvents")]
    pub data_events: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct CompletionOptions {
    pub triggers: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Completion {
    pub label: String,
    /// Right behind the name.
    pub suffix: Option<String>,
    /// At the right edge of the row.
    pub note: Option<String>,
    pub detail: String,
    pub documentation: String,
    pub markdown: bool,
    pub kind: Option<u8>,
    /// Also a file, whatever its kind is.
    pub file: bool,
    /// Where the text begins that it replaces, in UTF-16.
    pub start: usize,
    /// What made it.
    pub provider: String,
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
    CompletionProviders {
        options: Option<CompletionOptions>,
    },
    /// What every shell of the workbench has. Nothing if no extension has
    /// suggestions.
    Triggers {
        characters: Option<Vec<String>>,
    },
    Completions {
        session: u64,
        items: Vec<Completion>,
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
        /// Tell about every input, though not what it was.
        #[serde(default)]
        inputs: bool,
    },
    /// A terminal wants to be smaller than the room there is.
    Size {
        rows: Option<u16>,
        columns: Option<u16>,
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
        /// It is a command for the prompt.
        #[serde(default)]
        run: bool,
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
    /// How a task is doing. Nothing if there is nothing to say.
    Status {
        state: Option<TaskState>,
        #[serde(default)]
        waits: bool,
    },
    StopTask,
    Close,
}
