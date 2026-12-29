use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Debug, Deserialize)]
pub struct Module {
    pub root: PathBuf,
    pub src: String,
    #[serde(default)]
    pub provides: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct RendererModule {
    pub id: String,
    pub parent: Option<String>,
    pub messaging: bool,
    pub dependencies: Vec<String>,
    #[serde(flatten)]
    pub script: Module,
}

/// A row in the view with the variables of a notebook.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Variable {
    /// The names down to this one.
    pub key: String,
    pub depth: usize,
    pub name: String,
    pub value: String,
    pub kind: Option<String>,
    pub expands: bool,
    pub open: bool,
    pub menu: Vec<super::MenuEntry>,
}

#[derive(Debug, Deserialize)]
pub struct Renderer {
    pub id: String,
    pub modules: Vec<RendererModule>,
    pub preloads: Vec<Module>,
    pub token: String,
    pub output: String,
    pub metadata: serde_json::Value,
}

#[derive(Debug, Default, Deserialize)]
pub struct Preview {
    #[serde(default)]
    pub id: String,
    pub renderer: Option<Box<Renderer>>,
    pub text: String,
    /// Whether the host has more of the text.
    #[serde(default)]
    pub cut: bool,
    /// How many ways there are to show it.
    #[serde(default)]
    pub choices: usize,
    /// Whether nothing here can show it. The text says so.
    #[serde(default)]
    pub lacks: bool,
    /// What the output says itself about scrolling.
    pub scrolls: Option<bool>,
    /// The name and message of an error with a stack.
    pub header: Option<String>,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub data: String,
}

/// Two versions of a notebook, with the cells that belong together.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Compared {
    pub version: u64,
    /// Counts the answers, as notebooks change while they are compared.
    pub round: u64,
    pub error: Option<String>,
    #[serde(default)]
    pub view_type: String,
    /// What the notebooks have besides their cells.
    #[serde(default)]
    pub metadata: [String; 2],
    #[serde(default)]
    pub items: Vec<ComparedItem>,
}

#[derive(Debug, Deserialize)]
pub struct ComparedItem {
    pub kind: ComparedKind,
    pub original: Option<ComparedCell>,
    pub modified: Option<ComparedCell>,
    #[serde(default)]
    pub outputs: Difference,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum ComparedKind {
    Unchanged,
    Modified,
    Insert,
    Delete,
}

/// How the outputs of two cells differ.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Difference {
    #[default]
    Same,
    Metadata,
    Other,
}

#[derive(Debug, Deserialize)]
pub struct ComparedCell {
    pub index: usize,
    pub language: String,
    pub text: String,
    pub metadata: String,
    /// The outputs as text. Some cells have no place for outputs.
    pub details: Option<String>,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub previews: Vec<Preview>,
}

/// What comes before and after the number of a cell in its address.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Address {
    pub before: String,
    pub after: String,
}

/// The box below the cells of an interactive window or a REPL.
#[derive(Debug, Deserialize)]
pub struct Input {
    pub uri: String,
    /// Whether it is the last cell of a notebook.
    #[serde(default)]
    pub repl: bool,
    /// Whether the window closes without a question.
    pub scratch: bool,
    /// The file that brings it back.
    pub backup: Option<PathBuf>,
    #[serde(flatten)]
    pub cell: Cell,
}

fn first_version() -> u64 {
    1
}

#[derive(Debug, Deserialize)]
pub struct Cell {
    pub handle: u64,
    pub markup: bool,
    pub language: String,
    pub text: String,
    #[serde(default = "first_version")]
    pub version: u64,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub previews: Vec<Preview>,
    #[serde(flatten)]
    pub last: LastRun,
    /// Pictures inside a Markdown cell as data URLs.
    #[serde(default)]
    pub attachments: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
pub struct Edit {
    pub id: String,
    pub revision: u64,
    pub before: Vec<u64>,
    pub dirty: bool,
    /// The number of other metadata that comes with it. The host knows the
    /// way back.
    pub metadata: Option<usize>,
    pub splices: Vec<Splice>,
    /// The list stays where the user looks.
    #[serde(default)]
    pub still: bool,
}

/// Other texts for the cells of a notebook.
#[derive(Debug, Deserialize)]
pub struct Texts {
    pub id: String,
    pub revision: u64,
    pub cells: Vec<CellText>,
}

#[derive(Debug, Deserialize)]
pub struct CellText {
    pub handle: u64,
    pub text: String,
    #[serde(default)]
    pub spans: Vec<crate::document::Span>,
}

/// The last run of a cell, or the one that goes on.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct LastRun {
    /// Its number, if the kernel counts.
    pub order: Option<u64>,
    /// Milliseconds since 1970.
    pub started: Option<f64>,
    pub ended: Option<f64>,
    /// The time of the day when it ended.
    pub clock: Option<String>,
}

/// The symbols in a cell with code.
#[derive(Debug, Deserialize)]
pub struct CellSymbols {
    pub handle: u64,
    pub items: Vec<super::Symbol>,
}

#[derive(Debug, Deserialize)]
pub struct Splice {
    pub index: usize,
    pub count: usize,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Deserialize)]
pub struct SaveAsSource {
    pub id: String,
    pub revision: u64,
    pub unchanged: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct StatusItem {
    pub parts: Vec<super::StatusPart>,
    pub tooltip: Option<String>,
    pub action: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub struct NotebookEvent {
    pub id: String,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Kernel {
    /// Also of the only kernel, before it is selected.
    pub label: Option<String>,
    pub selected: bool,
    pub detecting: bool,
    pub busy: bool,
    pub started: bool,
    pub interruptible: bool,
    pub variables: bool,
    /// How many kernels fit, and how many commands can find another one.
    pub kernels: usize,
    pub sources: usize,
    /// Whether the extension with the kernels isn't installed.
    pub missing: bool,
    /// Whether it numbers the runs of cells.
    pub counts: bool,
    /// The languages that it runs, or nothing if it runs all.
    pub languages: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    Opened {
        #[serde(flatten)]
        placement: super::Placement,
        path: Option<PathBuf>,
        untitled_uri: Option<String>,
        /// An extension keeps it, in a file system of its own.
        #[serde(default)]
        provided: bool,
        title: Option<String>,
        #[serde(default)]
        dirty: bool,
        #[serde(default)]
        revision: u64,
        next_handle: Option<u64>,
        source: Option<Box<SaveAsSource>>,
        reopen: Option<Box<crate::workbench::reopen::Slot>>,
        /// It takes the place of a page.
        #[serde(default)]
        page: bool,
        /// The file with its unsaved changes, if they came from one.
        draft: Option<Box<PathBuf>>,
        cell: Option<usize>,
        #[serde(default)]
        selections: Vec<std::ops::Range<usize>>,
        view_type: String,
        #[serde(default)]
        kernel: Box<Kernel>,
        address: Option<Box<Address>>,
        language: String,
        cells: Vec<Cell>,
        input: Option<Box<Input>>,
    },
    Reveal {
        #[serde(flatten)]
        placement: super::Placement,
        cell: Option<usize>,
        #[serde(default)]
        selections: Vec<std::ops::Range<usize>>,
    },
    Position {
        cell: usize,
        select: bool,
        /// Where `revealRange` wants the cell.
        #[serde(default)]
        place: u8,
        #[serde(default)]
        selections: Vec<std::ops::Range<usize>>,
        /// The editor, if not the one in use.
        view: Option<String>,
    },
    Status {
        handle: u64,
        index: usize,
        revision: u64,
        left: Vec<StatusItem>,
        right: Vec<StatusItem>,
    },
    RendererMessage {
        renderer_id: Option<String>,
        token: String,
        message: serde_json::Value,
        /// The only editor that gets it.
        view: Option<String>,
    },
    Output {
        handle: u64,
        #[serde(default)]
        preserve_preview: bool,
        #[serde(default)]
        output: String,
        #[serde(default)]
        previews: Vec<Preview>,
        running: bool,
        success: Option<bool>,
        dirty: bool,
        #[serde(flatten)]
        last: LastRun,
    },
    /// One output looks different in one editor.
    Presented {
        view: String,
        handle: u64,
        part: Box<Preview>,
    },
    /// An output for the clipboard, an editor or a file.
    OutputData {
        action: String,
        text: Option<String>,
        mime: Option<String>,
        #[serde(default)]
        data: String,
        name: Option<String>,
        /// An output for a tab of its own.
        part: Option<Box<Preview>>,
    },
    Symbols {
        cells: Vec<CellSymbols>,
    },
    /// A Markdown cell has other pictures of its own now.
    Attachments {
        handle: u64,
        #[serde(default)]
        attachments: BTreeMap<String, String>,
    },
    /// Something changed that no cell shows.
    Dirty,
    /// The notebook or its cells have other metadata. The host knows the way
    /// back by a number. Without one it belongs to the last step.
    Metadata {
        step: Option<usize>,
    },
    Saved {
        revision: u64,
        clean: bool,
    },
    Failed {
        message: String,
        /// A save that failed tells whether another program was faster.
        newer: Option<bool>,
    },
    /// The host has written what is not saved.
    Drafted {
        file: PathBuf,
        count: u64,
        error: Option<String>,
    },
    /// What its file would get, to compare that with what the file has or with
    /// another text.
    Contents {
        text: String,
        other: Option<String>,
    },
    /// The notebook has what the file has.
    Reverted {
        revision: u64,
    },
    /// Another program changed the file, but the cells could not follow yet.
    Behind,
    /// Its cells have other addresses, because the file has another name.
    /// One in the file system of an extension gets its new address as well.
    Moved {
        address: Address,
        uri: Option<String>,
        title: Option<String>,
        /// The file, if the workbench knows it by a path.
        path: Option<PathBuf>,
    },
}
