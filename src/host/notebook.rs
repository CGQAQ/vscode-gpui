use serde::Deserialize;
use std::path::PathBuf;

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

#[derive(Debug, Deserialize)]
pub struct Renderer {
    pub id: String,
    pub modules: Vec<RendererModule>,
    pub preloads: Vec<Module>,
    pub token: String,
    pub output: String,
    pub metadata: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub struct Preview {
    pub renderer: Option<Box<Renderer>>,
    pub text: String,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub data: String,
}

#[derive(Debug, Deserialize)]
pub struct Cell {
    pub handle: u64,
    pub markup: bool,
    pub language: String,
    pub text: String,
    pub output: String,
    #[serde(default)]
    pub previews: Vec<Preview>,
}

#[derive(Debug, Deserialize)]
pub struct Edit {
    pub id: String,
    pub revision: u64,
    pub before: Vec<u64>,
    pub dirty: bool,
    pub splices: Vec<Splice>,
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

#[derive(Debug, Deserialize)]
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

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Kernel {
    pub label: Option<String>,
    pub detecting: bool,
    pub busy: bool,
    pub started: bool,
    pub interruptible: bool,
    pub variables: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    Opened {
        #[serde(flatten)]
        placement: super::Placement,
        path: Option<PathBuf>,
        untitled_uri: Option<String>,
        title: Option<String>,
        #[serde(default)]
        dirty: bool,
        #[serde(default)]
        revision: u64,
        next_handle: Option<u64>,
        source: Option<SaveAsSource>,
        reopen: Option<Box<crate::workbench::reopen::Slot>>,
        cell: Option<usize>,
        #[serde(default)]
        selections: Vec<std::ops::Range<usize>>,
        view_type: String,
        #[serde(default)]
        kernel: Kernel,
        language: String,
        cells: Vec<Cell>,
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
        #[serde(default)]
        selections: Vec<std::ops::Range<usize>>,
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
    },
    Saved {
        revision: u64,
        clean: bool,
    },
    Failed {
        message: String,
    },
}
