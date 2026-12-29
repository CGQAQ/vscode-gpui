//! The native side of the Code - OSS bridge. Never block GPUI on an extension.
pub mod accounts;
mod code_cache;
pub mod colors;
pub mod conditions;
pub mod debug;
pub mod insets;
pub mod notebook;
pub mod power;
pub mod queue;
pub use queue::Sender;
pub mod refactor;
pub mod remote;
pub mod restricted;
pub mod review_comments;
pub mod scm;
mod search_program;
pub mod secrets;
pub mod tasks;
pub mod terminals;
pub mod testing;

use crate::document::{Pos, Span, snippets::Tabstop};
use crate::installed::unpacked;
use crate::remote::link::{self, Link};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env,
    io::{BufRead, BufReader, Write as _},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

/// A diagram in Markdown as a picture, or why there is none.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Diagram {
    Drawn {
        svg: String,
        name: String,
        width: f32,
        height: f32,
    },
    Wrong {
        problem: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentSyntax {
    pub line: Option<String>,
    pub block: Option<[String; 2]>,
    #[serde(default)]
    pub no_indent: bool,
}

/// A JavaScript pattern, with its flags unless it has none.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum PatternSource {
    Plain(String),
    Flags(String, String),
}

#[derive(Debug, Clone, Deserialize)]
pub struct IndentSource {
    pub increase: PatternSource,
    pub decrease: PatternSource,
    pub next: Option<PatternSource>,
    pub ignore: Option<PatternSource>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EnterSource {
    pub before: PatternSource,
    pub after: Option<PatternSource>,
    pub previous: Option<PatternSource>,
    pub action: String,
    pub append: Option<String>,
    #[serde(default)]
    pub remove: usize,
}

/// Closed automatically outside of the named syntax, such as "string comment".
#[derive(Debug, Clone, Deserialize)]
#[serde(from = "Vec<String>")]
pub struct ClosingPair {
    pub open: String,
    pub close: String,
    pub not_in: String,
    /// What the line up to the cursor must look like, with flags.
    pub before: Option<[String; 2]>,
}

impl From<Vec<String>> for ClosingPair {
    fn from(parts: Vec<String>) -> Self {
        let mut parts = parts.into_iter();
        let mut next = || parts.next().unwrap_or_default();
        let (open, close, not_in) = (next(), next(), next());
        let before = [next(), next()];
        Self {
            open,
            close,
            not_in,
            before: Some(before).filter(|[source, _]| !source.is_empty()),
        }
    }
}

/// Written by host/src/language-rules.mjs. A missing key was not configured.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageRules {
    pub brackets: Option<Vec<[String; 2]>>,
    /// Brackets that are colored, if not all of them are.
    pub colored: Option<Vec<[String; 2]>>,
    pub pairs: Option<Vec<ClosingPair>>,
    /// One more pair, for comments.
    pub doc: Option<ClosingPair>,
    pub before: Option<String>,
    pub surround: Option<Vec<[String; 2]>>,
    pub indent: Option<IndentSource>,
    pub enter: Option<Vec<EnterSource>>,
    pub word: Option<PatternSource>,
    pub region: Option<PatternSource>,
    pub region_end: Option<PatternSource>,
    /// Whether indentation alone says where a block ends.
    pub off_side: Option<bool>,
}

/// A port that this window forwards.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Port {
    /// The address that a program listens on.
    pub key: String,
    pub port: u16,
    pub label: String,
    /// Where others reach it.
    pub address: String,
    pub protocol: String,
    /// The extension that asked for it, or how else it came here.
    pub origin: String,
    /// The program that listens on another computer.
    #[serde(default)]
    pub process: String,
    /// What has forwarded it doesn't let anybody stop that.
    #[serde(default)]
    pub fixed: bool,
    /// The numbers of the menus with the buttons of the columns Port and Origin.
    #[serde(default)]
    pub menus: Option<[Option<usize>; 2]>,
}

/// What somebody can say to the commands `editor.fold` and `editor.unfold`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct FoldArgs {
    pub levels: Option<f64>,
    /// "up" or "down".
    pub direction: Option<String>,
    /// Lines in place of those with a selection.
    pub selection_lines: Option<Vec<usize>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FileDecoration {
    pub path: PathBuf,
    pub badge: Option<String>,
    pub tooltip: Option<String>,
    pub color: Option<String>,
    /// Something in the folder stands out.
    #[serde(default)]
    pub inside: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Lookup {
    #[serde(default)]
    pub feature: String,
    pub id: Option<u64>,
    /// The question of a command. A hover has an `id` instead.
    pub ask: Option<u64>,
    pub path: PathBuf,
    pub version: u64,
    #[serde(rename = "debugContext")]
    pub debug_context: Option<String>,
    #[serde(default)]
    pub hovers: Vec<Hover>,
    #[serde(default)]
    pub links: Vec<lsp_types::LocationLink>,
    /// Which link the first extension named first.
    #[serde(default)]
    pub best: usize,
    /// The contents of places that are not files, by address.
    #[serde(default)]
    pub texts: std::collections::HashMap<PathBuf, String>,
    /// The word at the position, for messages.
    pub word: Option<String>,
}

/// Places that an extension wants to show for a position in a file.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowLocations {
    pub path: PathBuf,
    pub position: Pos,
    pub links: Vec<lsp_types::LocationLink>,
    pub best: usize,
    #[serde(default)]
    pub texts: std::collections::HashMap<PathBuf, String>,
    pub multiple: Option<String>,
    pub no_results: Option<String>,
    pub peek: bool,
    pub related: Option<Related>,
}

/// What an extension found for a place in the code, or for a test.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Related {
    Tests,
    Code,
}

/// What one extension says about a place.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Hover {
    pub contents: Vec<HoverText>,
    pub range: Option<lsp_types::Range>,
    /// The extension can show more or less of it.
    pub key: Option<u64>,
    #[serde(default)]
    pub more: bool,
    #[serde(default)]
    pub less: bool,
    /// The value of a debugger that it is about.
    #[serde(default)]
    pub value: Option<Box<debug::Variable>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct HoverText {
    pub value: String,
    pub commands: Commands,
    /// The folder where its links and pictures start.
    #[serde(default)]
    pub base: Option<String>,
}

/// The commands that links in a text can start.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Commands {
    All(bool),
    Some(Vec<String>),
}

/// What conditions can ask about the active editor.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EditorFeatures {
    pub editor_has_hover_provider: bool,
    pub editor_has_code_actions_provider: bool,
    /// Kinds of code actions with a space between them.
    pub supported_code_action: String,
}

/// How many code actions there are at a place.
#[derive(Clone, Debug, Deserialize)]
pub struct CodeActions {
    pub purpose: String,
    pub session: u64,
    pub path: PathBuf,
    pub version: u64,
    pub count: usize,
    pub preferred: bool,
}

/// Code actions to choose from.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionList {
    pub request_id: u64,
    pub path: PathBuf,
    pub title: String,
    pub groups: Vec<ActionGroup>,
    pub items: Vec<ActionItem>,
    pub documentation: Vec<ActionHelp>,
}

#[derive(Debug, Deserialize)]
pub struct ActionGroup {
    pub title: String,
    pub icon: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ActionItem {
    pub label: String,
    pub kind: Option<String>,
    pub preferred: bool,
    /// Why it can't run.
    pub disabled: Option<String>,
    pub group: Option<usize>,
    /// Another picture than that of its group.
    pub icon: Option<String>,
    /// Whether another key shows what it would change.
    pub preview: bool,
    /// The text that it is about.
    pub marks: Vec<[Pos; 2]>,
    /// The problem that it is for.
    pub problem: Option<Pos>,
}

/// A page about the actions of an extension.
#[derive(Debug, Deserialize)]
pub struct ActionHelp {
    pub title: String,
    pub tooltip: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FoldingRange {
    pub start: usize,
    pub end: usize,
    pub kind: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CodeLens {
    pub line: usize,
    pub title: String,
    pub tooltip: Option<String>,
    /// It has no command, and only says something.
    #[serde(default)]
    pub plain: bool,
}

#[derive(Debug, Deserialize)]
pub struct PeerHighlights {
    pub path: PathBuf,
    pub version: u64,
    pub items: Vec<Highlight>,
}

#[derive(Debug, Deserialize)]
pub struct Highlight {
    pub kind: u8,
    pub start: Pos,
    pub end: Pos,
}

/// Names that change together, and how one looks if it is not a word.
#[derive(Debug, Deserialize)]
pub struct LinkedNames {
    pub session: u64,
    pub ranges: Vec<TextRange>,
    pub word: Option<PatternSource>,
}

/// Where an extension works on what was pasted or dropped.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TransferPlace {
    pub path: PathBuf,
    pub position: Pos,
    pub drop: bool,
    /// The chosen way, while it is prepared.
    pub edit: Option<String>,
}

#[derive(Debug, Copy, Clone, Deserialize)]
pub struct TextRange {
    pub start: Pos,
    pub end: Pos,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Symbol {
    pub body: Option<(Pos, Pos)>,
    pub name: String,
    pub kind: u32,
    pub detail: Option<String>,
    pub container: Option<String>,
    pub start: Pos,
    pub end: Pos,
    /// How many symbols are around it. Only the Outline view gets it.
    #[serde(default)]
    pub depth: usize,
    #[serde(default)]
    pub deprecated: bool,
}

impl Symbol {
    /// All of its text, or only its name when that is all there is.
    pub fn extent(&self) -> (Pos, Pos) {
        self.body.unwrap_or((self.start, self.end))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WorkspaceSymbol {
    pub path: PathBuf,
    #[serde(flatten)]
    pub symbol: Symbol,
}

#[derive(Debug, Deserialize)]
pub struct Hierarchy {
    pub session: u64,
    pub revision: u64,
    pub calls: bool,
    pub reverse: bool,
    pub loading: bool,
    pub back: bool,
    pub root: Option<WorkspaceSymbol>,
    pub items: Vec<WorkspaceSymbol>,
}

#[derive(Debug, Deserialize)]
pub struct EditSelection {
    pub before: (Pos, Pos),
    /// Without this, the cursors follow the text.
    pub after: Option<(Pos, Pos)>,
}

/// What a formatter does with the cursor, which keeps its row on the screen.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Keep,
    /// Scroll to the cursor if it is outside of the visible lines.
    Reveal,
}

#[derive(Debug, Deserialize)]
pub struct Change {
    #[serde(rename = "tabId")]
    pub tab_id: Option<String>,
    pub crlf: Option<bool>,
    #[serde(default)]
    pub tabstops: Vec<Tabstop>,
    pub path: PathBuf,
    pub version: Option<u64>,
    pub original: Option<String>,
    #[serde(default)]
    pub encoding: crate::document::Encoding,
    pub text: String,
    pub selection: Option<EditSelection>,
    #[serde(default)]
    pub spans: Vec<Span>,
    pub format: Option<Format>,
}

#[derive(Debug, Deserialize, Default)]
pub struct Binding {
    pub owner: Option<String>,
    pub when: Option<String>,
    pub id: String,
    pub key: String,
    /// The states of the editor in which it works.
    pub enabled: u32,
    /// What the window has to decide in other states.
    #[serde(default)]
    pub open: Vec<(u32, conditions::Condition)>,
    /// The keys no longer run the command.
    #[serde(default)]
    pub removes: bool,
    pub args: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub column: Option<i32>,
    pub preview: Option<bool>,
    #[serde(default)]
    pub preserve_focus: bool,
    #[serde(default)]
    pub background: bool,
    /// Show a view that is already open in any group.
    #[serde(skip)]
    pub reveal: bool,
    /// The tab that this one takes the place of.
    pub instead_of: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRequest {
    pub request_id: u64,
    #[serde(flatten)]
    pub action: BrowserAction,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum BrowserAction {
    Open {
        url: String,
        view_column: Option<i32>,
        preserve_focus: bool,
        inactive: bool,
        /// A tab that can show the page instead of a new one.
        reuse: Option<String>,
        /// Open it in the group that browser tabs have to themselves.
        #[serde(default)]
        side: bool,
        /// The debugger opens it, or somebody who may control a tab already.
        #[serde(default)]
        own: bool,
    },
    Close {
        id: String,
    },
    Attach {
        id: String,
        /// For the debugger, which the user has started.
        #[serde(default)]
        own: bool,
    },
    /// Connect to the developer tools of a tab.
    Tools {
        id: String,
        line: u64,
    },
    Reload {
        id: String,
    },
    Focus {
        id: String,
    },
    Inspect {
        id: String,
        origin: String,
        query: Box<crate::webview::DomQuery>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtualChange {
    pub crlf: Option<bool>,
    pub uri: String,
    pub model: u64,
    pub version: u64,
    pub text: String,
    #[serde(default)]
    pub spans: Vec<Span>,
    pub reload: Option<u64>,
    #[serde(default)]
    pub writable: bool,
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditGroup {
    Open,
    /// What comes next is a part of the edit.
    Part,
    Close,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SequenceTarget {
    File {
        path: PathBuf,
        version: Option<u64>,
        original: Option<String>,
        #[serde(default)]
        encoding: crate::document::Encoding,
    },
    Virtual {
        uri: String,
        model: u64,
        version: u64,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditStep {
    pub text: String,
    #[serde(default)]
    pub spans: Vec<Span>,
    pub crlf: bool,
    pub undo_stop_before: bool,
    pub undo_stop_after: bool,
}

#[derive(Debug, Deserialize)]
pub struct DraftHistory {
    pub text: String,
    pub crlf: bool,
    pub steps: Vec<EditStep>,
}

#[derive(Debug, Deserialize)]
pub struct Untitled {
    pub encoding: String,
    pub associated: bool,
    /// Where the first save goes.
    pub path: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtualLabel {
    #[serde(default)]
    pub model: u64,
    pub uri: String,
    pub title: String,
    pub resource_label: Option<String>,
    pub description: Option<String>,
}

/// A piece of code of the editor playground that languages know now.
#[derive(Debug, Deserialize)]
pub struct PlaygroundText {
    pub uri: String,
    pub model: u64,
    pub version: u64,
    pub text: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtualDocument {
    pub draft: Option<Untitled>,
    pub draft_history: Option<DraftHistory>,
    pub crlf: Option<bool>,
    pub debug_session: Option<String>,
    pub debug_context: Option<String>,
    #[serde(default)]
    pub writable: bool,
    pub request_id: Option<u64>,
    #[serde(flatten)]
    pub label: VirtualLabel,
    pub language_id: String,
    pub text: String,
    pub version: u64,
    pub anchor: Option<Pos>,
    pub active_position: Option<Pos>,
    #[serde(flatten)]
    pub placement: Placement,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diff {
    pub request_id: u64,
    pub title: String,
    pub original: String,
    pub modified: String,
    pub modified_encoding: Option<String>,
    pub before: String,
    pub after: String,
    /// The text on the right for an editor, if it is of an extension and
    /// people can change it.
    pub editor: Option<Box<VirtualDocument>>,
    #[serde(flatten)]
    pub placement: Placement,
}

/// A comparison of pictures. Sides that are files have no contents here.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageDiff {
    pub request_id: u64,
    pub title: String,
    pub original: String,
    pub modified: String,
    pub before: Option<String>,
    pub after: Option<String>,
    #[serde(flatten)]
    pub placement: Placement,
}

/// A comparison in the pages of a custom editor.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomDiff {
    pub request_id: u64,
    pub title: String,
    pub original: String,
    pub modified: String,
    pub view_type: String,
    #[serde(flatten)]
    pub placement: Placement,
}

/// The changes of several files in one tab.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiDiff {
    pub request_id: u64,
    pub title: String,
    /// The address of the list. The same address uses the same tab.
    pub source: Option<String>,
    pub files: Vec<ChangedFile>,
    /// The file to begin with, and a line in it.
    pub reveal: Option<(usize, Option<usize>)>,
    #[serde(flatten)]
    pub placement: Placement,
}

#[derive(Debug, Deserialize)]
pub struct ChangedFile {
    pub original: Option<String>,
    pub modified: Option<String>,
    pub open: Option<String>,
}

/// Both sides of a file that is not on the disk.
#[derive(Debug, Deserialize)]
pub struct MultiDiffText {
    pub id: u64,
    pub texts: Option<[String; 2]>,
    pub encoding: Option<String>,
    #[serde(default)]
    pub binary: bool,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum ContributedIcon {
    Command {
        id: String,
        root: usize,
        light: String,
        dark: String,
    },
    Alias {
        id: String,
        alias: String,
    },
    Font {
        id: String,
        root: usize,
        path: String,
        character: String,
    },
}

#[derive(Debug, Deserialize)]
pub struct MenuEntry {
    pub icon: Option<char>,
    #[serde(rename = "iconId")]
    pub icon_id: Option<String>,
    pub id: Option<String>,
    pub title: String,
    pub group: String,
    #[serde(default)]
    pub order: f64,
    pub visible: u32,
    #[serde(default)]
    pub enabled: u32,
    #[serde(default)]
    pub children: Vec<MenuEntry>,
    /// A button with one of the children, and an arrow for all.
    #[serde(default)]
    pub split: bool,
    /// The command while Alt is held.
    #[serde(default)]
    pub alt: Option<Box<MenuEntry>>,
}

#[derive(Debug, Deserialize)]
pub struct NotebookCellMenus {
    /// Document order, with each stable handle paired with its action table.
    pub rows: Vec<(u64, usize)>,
    pub tables: Vec<Vec<MenuEntry>>,
}

#[derive(Debug, Deserialize)]
pub struct NotebookMenu {
    pub id: String,
    pub token: u64,
    pub items: Vec<MenuEntry>,
    pub cells: Option<NotebookCellMenus>,
    /// The menus beside the buttons that run a cell.
    #[serde(default)]
    pub runs: Option<NotebookCellMenus>,
}

/// The editor title of a group without the keyboard.
#[derive(Debug, Deserialize)]
pub struct GroupTitle {
    pub tab: String,
    pub items: Vec<MenuEntry>,
}

/// The buttons in one place of an editor.
#[derive(Debug, Deserialize)]
pub struct PlaceMenu {
    pub key: String,
    pub items: Vec<MenuEntry>,
}

#[derive(Debug, Deserialize)]
pub struct Menus {
    #[serde(default)]
    pub groups: Vec<GroupTitle>,
    /// The menus with buttons in editors for which extensions have something.
    #[serde(default)]
    pub fills: Vec<String>,
    #[serde(default)]
    pub places: Vec<PlaceMenu>,
    /// Whether extensions add to the menu beside a line.
    #[serde(default)]
    pub lines: bool,
    /// Whether an extension can share something.
    #[serde(default)]
    pub shares: bool,
    #[serde(default)]
    pub bar: BarMenus,
    pub panel: Option<String>,
    pub notebook: Option<Box<NotebookMenu>>,
    #[serde(rename = "diffUri", alias = "virtualUri")]
    pub menu_uri: Option<String>,
    pub explorer: bool,
    #[serde(default)]
    pub tab: bool,
    #[serde(default, rename = "openEditors")]
    pub open_editors: bool,
    pub path: Option<PathBuf>,
    pub palette: std::collections::BTreeMap<String, u32>,
    pub editor: Vec<MenuEntry>,
    pub title: Vec<MenuEntry>,
    /// The header of the box above the editors.
    #[serde(default)]
    pub modal: Vec<MenuEntry>,
    /// What extensions add to "New File…".
    #[serde(default)]
    pub create: Vec<MenuEntry>,
    /// What extensions can do with other computers.
    #[serde(default)]
    pub remote: Vec<RemoteEntry>,
    pub bindings: Vec<Binding>,
    /// What the conditions of the user's own shortcuts mean.
    #[serde(default)]
    pub rules: std::collections::HashMap<String, Answer>,
}

/// A command in the menu of the status bar for other computers.
#[derive(Debug, Deserialize)]
pub struct RemoteEntry {
    pub id: String,
    pub title: String,
    pub category: Option<String>,
    pub visible: u32,
}

/// Menus of extensions inside those of the menu bar.
#[derive(Debug, Default, Deserialize)]
pub struct BarMenus {
    pub share: Vec<MenuEntry>,
    pub copy: Vec<MenuEntry>,
}

/// The states of the editor in which a condition holds, and what the window
/// has to decide in the others.
#[derive(Clone, Debug, Deserialize)]
pub struct Answer {
    pub enabled: u32,
    #[serde(default)]
    pub open: Vec<(u32, conditions::Condition)>,
}

/// An extension opens a folder or a window.
#[derive(Debug, Deserialize)]
pub struct WindowRequest {
    pub op: String,
    #[serde(default)]
    pub paths: Vec<PathBuf>,
    #[serde(default)]
    pub files: Vec<PathBuf>,
    pub place: Option<String>,
    /// The other computer that a new window is connected to.
    pub authority: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ExtensionRuntime {
    pub id: String,
    pub status: String,
    pub event: Option<String>,
    pub total: Option<u64>,
    pub errors: u64,
}

/// An extension that has started, for the page that lists them.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Running {
    pub id: String,
    pub name: String,
    pub version: String,
    pub builtin: bool,
    pub status: String,
    pub event: Option<String>,
    pub requester: Option<String>,
    pub startup: Option<bool>,
    pub load: Option<u64>,
    pub call: Option<u64>,
    pub resolve: Option<u64>,
    pub errors: u64,
    pub last_error: Option<String>,
    /// For how many milliseconds it kept the host busy.
    pub stuck: Option<u64>,
    /// The name of its extension host, if it does not run in the usual one.
    pub host: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct HostProfile {
    pub state: String,
    pub shares: Option<BTreeMap<String, u64>>,
    /// Where it is already.
    pub file: Option<PathBuf>,
    pub saved: Option<PathBuf>,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct HostStuck {
    pub id: String,
    pub name: String,
    pub percent: u32,
    pub took: u64,
}

/// What a new host has to know about the window.
pub struct Conditions {
    pub focused: bool,
    pub active: bool,
    /// The name of the color theme in the settings, and its kind.
    pub theme: [String; 2],
    /// Own settings don't count while somebody looks for a problem.
    pub plain: bool,
    /// The connection costs by volume.
    pub metered: bool,
    /// The window serves a screen reader.
    pub reader: bool,
    /// Settings that an administrator fixes, as JSON.
    pub policies: String,
    /// How extensions run in a folder that nobody trusts. None trusts it.
    pub restricted: Option<restricted::Mode>,
    /// What a link says that comes back to this window.
    pub window: u32,
}

/// What grammars and extensions say about the text at one place.
#[derive(Debug, Default, Deserialize)]
pub struct TokenInfo {
    pub session: u64,
    pub grammar: Option<GrammarToken>,
    /// The name of its color.
    pub color: Option<String>,
    pub semantic: Option<SemanticToken>,
}

#[derive(Debug, Deserialize)]
pub struct GrammarToken {
    /// The scope of the file first.
    pub scopes: Vec<String>,
    pub start: usize,
    pub end: usize,
    pub kind: u8,
    pub rule: Option<TokenRule>,
}

/// The rule of the theme that colors a token.
#[derive(Debug, Deserialize)]
pub struct TokenRule {
    pub scope: String,
    pub settings: Value,
}

#[derive(Debug, Deserialize)]
pub struct SemanticToken {
    pub start: usize,
    pub end: usize,
    pub kind: String,
    pub modifiers: Vec<String>,
}

/// The names and sizes of what an extension keeps in all windows or here.
#[derive(Debug, Deserialize)]
pub struct StoredKeys {
    pub id: String,
    pub shared: bool,
    pub path: PathBuf,
    pub bytes: u64,
    pub keys: Vec<(String, u64)>,
}

/// When the extension host did something, in milliseconds since 1970.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    pub name: String,
    pub start_time: f64,
}

/// What an extension took to start, in milliseconds.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Activation {
    pub id: String,
    pub startup: bool,
    pub load: Option<f64>,
    pub call: Option<f64>,
    pub resolve: Option<f64>,
    pub event: Option<String>,
    pub requester: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preference {
    pub key: String,
    pub owner: String,
    pub title: String,
    /// Names the extension if it has several categories of settings.
    pub extension: String,
    /// The place of the category among those of the extension.
    pub rank: usize,
    pub tags: Vec<String>,
    /// Only listed where someone has set it.
    pub deprecated: bool,
    pub help: String,
    pub kind: String,
    pub scope: String,
    pub default: Value,
    pub choices: Vec<Value>,
    pub labels: Vec<String>,
    pub descriptions: Vec<String>,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub min_length: Option<f64>,
    pub max_length: Option<f64>,
    /// Limits that a number must not reach.
    pub above: Option<f64>,
    pub below: Option<f64>,
    pub multiple_of: Option<f64>,
    /// An empty field stands for null.
    pub nullable: bool,
    /// What a text must match, and what to say if it does not.
    pub pattern: Option<String>,
    pub pattern_error: String,
    pub multiline: bool,
    /// The place in its category.
    pub order: Option<f64>,
    /// More words to find it.
    pub keywords: Vec<String>,
    pub collection: Option<Box<PreferenceCollection>>,
}

#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PreferenceCollection {
    pub fields: Vec<Preference>,
    pub entry: Option<Preference>,
    pub required: Vec<String>,
    pub min_count: usize,
    pub max_count: Option<usize>,
    pub unique: bool,
}

#[derive(Debug, Deserialize)]
pub struct Extension {
    #[serde(default)]
    pub root: usize,
    #[serde(rename = "blockedBy")]
    pub blocked_by: Option<String>,
    /// What Restricted Mode takes away from it.
    pub restricted: Option<restricted::Limits>,
    /// It is installed on the other computer.
    pub far: Option<Elsewhere>,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub categories: Vec<String>,
    /// Where an extension that belongs to the editor is.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Where its problems are reported and where its code is.
    #[serde(default)]
    pub links: Vec<String>,
    pub commands: Vec<Contribution>,
    /// IDs of extensions that this one needs.
    #[serde(default)]
    pub dependencies: Vec<String>,
    /// IDs of the extensions in this pack.
    #[serde(default)]
    pub pack: Vec<String>,
    /// What its manifest adds, such as "commands" or "iconThemes".
    #[serde(default)]
    pub contributes: Vec<String>,
}

/// An extension that is on another computer.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Elsewhere {
    /// It came with the server, so nobody has installed it.
    pub builtin: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SystemInfo {
    pub api: String,
    pub os: String,
    pub cpus: Option<String>,
    pub load: Option<String>,
    pub memory: String,
}

/// What an extension wants to happen with another one.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ExtensionAsk {
    pub op: String,
    pub id: String,
    pub version: String,
    /// A VSIX file instead of an ID.
    pub file: Option<PathBuf>,
    pub previews: bool,
    /// Turn it on if it is installed and disabled.
    pub enable: bool,
    pub reason: String,
    /// The part of the page to show, and one of the tables of features.
    pub tab: String,
    pub feature: String,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Contribution {
    pub id: String,
    pub title: String,
    /// The title in English, if it is in another language.
    #[serde(skip)]
    pub english: Option<String>,
    pub icon: Option<char>,
    #[serde(rename = "iconId")]
    pub icon_id: Option<String>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewContribution {
    #[serde(default)]
    pub tree: bool,
    pub view_id: String,
    pub extension_id: String,
    pub title: String,
    /// The container that an extension named for it.
    #[serde(default)]
    pub container: Option<String>,
    /// The name and picture of its place after the user moved it.
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub art: Option<ViewArt>,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub size: Option<f32>,
    #[serde(default)]
    pub actions: Vec<Contribution>,
    /// Whether it stays in the container that its extension named.
    #[serde(default)]
    pub fixed: bool,
    /// Markdown that says how to use it, with `<keybinding:command>` for keys.
    #[serde(default)]
    pub help: Option<String>,
}

/// An icon of the activity bar, or a tab, for views of extensions.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewContainer {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub art: Option<ViewArt>,
    /// `panel`, `secondarySidebar` or else the activity bar.
    #[serde(default)]
    pub location: Option<String>,
    /// What it can show, if that is one thing at a time.
    #[serde(default)]
    pub choices: Vec<ViewChoice>,
}

/// A command that changes what a container shows.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ViewChoice {
    pub id: String,
    pub title: String,
    pub chosen: bool,
}

/// An icon of a theme, or a picture in the folder of an extension.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ViewArt {
    pub icon: Option<char>,
    pub icon_id: Option<String>,
    pub root: Option<usize>,
    pub path: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ViewBadge {
    pub value: u64,
    pub tooltip: String,
}

#[derive(Debug, Deserialize)]
pub struct Progress {
    pub id: u64,
    pub title: String,
    pub message: String,
    pub cancellable: bool,
    pub percent: Option<f64>,
    pub done: bool,
    #[serde(default)]
    pub place: ProgressPlace,
    /// The view or the container that shows it.
    pub view: Option<String>,
    /// It has gone on for a while.
    #[serde(skip)]
    pub late: bool,
    /// The button goes on without the rest. The message comes up even if the
    /// user does not want to be disturbed.
    #[serde(skip)]
    pub skips: bool,
    pub source: Option<MessageSource>,
}

/// Where an extension wants to show how far it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProgressPlace {
    Notification,
    #[default]
    Window,
    View,
}

/// The extension that a message comes from.
#[derive(Clone, Debug, Deserialize)]
pub struct MessageSource {
    pub id: String,
    pub label: String,
}

/// A question that does not need its answer at once.
#[derive(Debug, Deserialize)]
pub struct CornerQuestion {
    pub level: String,
    pub source: Option<MessageSource>,
    /// Several windows have the same question. The one used last asks it.
    #[serde(default)]
    pub shared: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageButton {
    pub handle: u64,
    pub label: String,
    pub is_close_affordance: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModalMessage {
    pub request_id: u64,
    pub level: String,
    pub text: String,
    pub detail: Option<String>,
    pub buttons: Vec<MessageButton>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDialog {
    pub request_id: u64,
    pub operation: String,
    pub files: bool,
    pub directories: bool,
    pub multiple: bool,
    pub default_path: Option<PathBuf>,
    pub title: Option<String>,
    pub label: Option<String>,
    /// The kinds of files with their endings.
    #[serde(default)]
    pub filters: Vec<(String, Vec<String>)>,
    #[serde(default)]
    pub types: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct TreeActions {
    pub primary: Vec<MenuEntry>,
    pub context: Vec<MenuEntry>,
}

#[derive(Debug, Deserialize)]
pub struct TreeRow {
    pub menu: usize,
    /// The path or the address of what the row stands for.
    pub resource: Option<PathBuf>,
    pub handle: String,
    pub label: String,
    /// Parts of the label that stand out, in UTF-16 units.
    #[serde(default)]
    pub highlights: Vec<[usize; 2]>,
    pub icon: Option<TreeIcon>,
    pub description: Option<String>,
    /// An empty text means that there is none.
    pub tooltip: Option<String>,
    /// The host has a tooltip that is more than a line of text.
    #[serde(default)]
    pub asks: bool,
    pub depth: u32,
    pub branch: bool,
    pub expanded: bool,
    pub checked: Option<bool>,
    #[serde(rename = "boxTip")]
    pub box_tip: Option<String>,
    #[serde(rename = "boxSpoken")]
    pub box_spoken: Option<String>,
    /// What a screen reader says in place of the texts.
    pub spoken: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TreeIcon {
    Glyph {
        id: String,
        icon: char,
        color: Option<String>,
        #[serde(default)]
        spin: bool,
    },
    /// The file icon theme knows how these look.
    File(PathBuf),
    Folder(PathBuf),
    /// For light and dark themes.
    Picture([PathBuf; 2]),
}

/// A part of the message above the rows of a tree.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TreeSay {
    Plain(String),
    Button(crate::workbench::empty_view::Line),
    Text(HoverText),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tree {
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub actions: Vec<TreeActions>,
    pub version: u64,
    pub drag_types: Vec<String>,
    pub drop_types: Vec<String>,
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub badge: Option<ViewBadge>,
    #[serde(default)]
    pub message: Vec<TreeSay>,
    /// It has loaded and there is nothing in it.
    #[serde(default)]
    pub empty: bool,
    pub rows: Vec<TreeRow>,
    /// Rows that a search hides, with their places among all of them.
    #[serde(skip)]
    pub hidden: Vec<(usize, TreeRow)>,
    #[serde(default)]
    pub selection: std::collections::HashSet<String>,
    /// The row that the keyboard is on.
    #[serde(default)]
    pub focused: Option<String>,
    /// The last key or click that the host knows about.
    #[serde(default)]
    pub serial: u64,
    /// Whether several rows can be selected.
    #[serde(default)]
    pub many: bool,
    /// Whether the view has a button that closes all rows.
    #[serde(default)]
    pub collapse_all: bool,
}

#[derive(Debug, Deserialize)]
pub struct Custom {
    #[serde(default)]
    pub restored: bool,
    #[serde(default)]
    pub dirty: bool,
    pub reopen: Option<crate::workbench::reopen::Slot>,
    pub path: PathBuf,
    pub binary: bool,
    /// The extension can only have one page for the file.
    #[serde(default)]
    pub single: bool,
    pub auto: bool,
    /// The tab that gives its place to the page.
    pub replaces: Option<String>,
    pub compared: Option<ComparedSide>,
}

/// The place of a page in a comparison.
#[derive(Debug, Deserialize)]
pub struct ComparedSide {
    pub tab: String,
    /// 0 for the original file, and 1 for the modified one.
    pub side: usize,
    /// The page shows both files.
    #[serde(default)]
    pub whole: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomDraft {
    pub path: PathBuf,
    pub view_type: String,
    pub extension: String,
    pub backup_id: String,
    pub stamp: String,
    pub local: bool,
}

/// What can format the active file. The plurals mean more than one.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct Formatters {
    pub document: bool,
    pub documents: bool,
    pub selection: bool,
    pub selections: bool,
}

#[derive(Debug, Default, Deserialize)]
pub struct PickItem {
    pub handle: usize,
    /// The picture of a row that the app itself offers.
    #[serde(skip)]
    pub glyph: Option<&'static [u8]>,
    #[serde(default)]
    pub picked: bool,
    pub label: String,
    pub description: Option<String>,
    pub detail: Option<String>,
    pub group: Option<String>,
    #[serde(default, rename = "alwaysShow")]
    pub always_show: bool,
    #[serde(default)]
    pub buttons: Vec<PickButton>,
    /// The picture of a row of an extension.
    pub look: Option<TreeIcon>,
    /// Icons in the label, the description and the detail.
    #[serde(default)]
    pub icons: Vec<Vec<TextIcon>>,
    pub tooltip: Option<String>,
    /// The host has a tooltip that is more than a line of text.
    #[serde(default)]
    pub asks: bool,
}

/// An icon between the letters of a text.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextIcon {
    /// How many bytes of the text come before it.
    pub at: usize,
    pub icon: char,
    pub icon_id: String,
    #[serde(default)]
    pub spin: bool,
    /// A space followed it.
    #[serde(default)]
    pub gap: bool,
}

#[derive(Debug, Deserialize)]
pub struct PickButton {
    pub handle: i32,
    pub tooltip: String,
    pub look: Option<TreeIcon>,
    #[serde(default)]
    pub place: ButtonPlace,
    pub checked: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonPlace {
    #[default]
    Title,
    /// Behind the field with the text.
    Inline,
    /// In this field.
    Input,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct LiveInput {
    pub session: u64,
    pub revision: u64,
    pub opening: bool,
    /// The rows are new.
    pub fresh: bool,
}

#[derive(Debug, Deserialize)]
pub struct RenameName {
    pub name: String,
    pub ai: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PickOptions {
    pub rename_session: Option<u64>,
    /// Another key shows what the choice would change.
    pub preview: bool,
    pub prompt: Option<String>,
    pub selection: Option<[usize; 2]>,
    pub password: bool,
    pub ignore_focus_out: bool,
    pub live: Option<LiveInput>,
    /// Off for lists that find their rows themselves.
    pub match_label: Option<bool>,
    pub match_description: Option<bool>,
    pub match_detail: bool,
    pub keep_order: bool,
    pub keep_scroll: bool,
    pub disabled: bool,
    pub busy: bool,
    pub active: Option<usize>,
    /// The same for lists that stay open, where several can be active.
    pub active_rows: Option<Vec<usize>>,
    pub selected_rows: Option<Vec<usize>>,
    pub buttons: Vec<PickButton>,
    pub validation: Option<InputValidation>,
    /// The prompt or the message with its links and icons.
    pub note: Option<crate::workbench::empty_view::Line>,
}

#[derive(Debug, Deserialize)]
pub struct InputValidation {
    pub message: String,
    pub severity: u8,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionList {
    pub session: u64,
    pub path: PathBuf,
    /// No provider answered, so nothing is there to filter later.
    #[serde(default)]
    pub none: bool,
    pub items: Vec<Completion>,
}

/// Columns count UTF-16 units of the line that has the cursor.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Completion {
    pub id: u64,
    pub label: String,
    pub start: usize,
    /// Where the cursor was when somebody asked for this.
    pub asked: usize,
    /// Set if replacing takes away more than inserting.
    pub replace: Option<usize>,
    pub suffix: Option<String>,
    pub note: Option<String>,
    pub detail: Option<String>,
    pub kind: Option<u32>,
    pub filter: Option<String>,
    pub insert: Option<String>,
    /// What a snippet or a longer text looks like at the cursor.
    pub plain: Option<String>,
    pub snippet: bool,
    /// The snippet contains what is on the clipboard.
    pub clipboard: bool,
    /// What a color looks like.
    pub color: Option<u32>,
    /// Typing one of these accepts the suggestion first.
    pub commit: String,
    pub deprecated: bool,
    pub preselect: bool,
    /// Further letters bring other suggestions.
    pub incomplete: bool,
    /// Accepting this also changes other places.
    pub edits: bool,
    /// There can be more details.
    pub more: bool,
}

impl Completion {
    /// One of the values that a field of a snippet offers.
    pub fn choice(id: u64, value: &str) -> Self {
        Self {
            id,
            label: value.to_owned(),
            kind: Some(13),
            ..Self::default()
        }
    }

    pub fn insert(&self) -> &str {
        self.insert.as_deref().unwrap_or(&self.label)
    }

    /// What it looks like in the text.
    pub fn text(&self) -> &str {
        self.plain.as_deref().unwrap_or(self.insert())
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CompletionDetails {
    pub id: u64,
    pub detail: Option<String>,
    pub sort: Option<String>,
    /// Who made the suggestion.
    pub source: Option<String>,
    pub text: Option<String>,
    pub markdown: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InlineAction {
    Trigger,
    ShowNext,
    ShowPrevious,
    AcceptNextWord,
    AcceptNextLine,
    Commit,
    CommitAlternativeAction,
    Jump,
    Hide,
}

/// How a change elsewhere than at the cursor is shown.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum InlineLook {
    /// Only a place to go to.
    Jump,
    /// New letters in a line.
    Inline,
    /// New lines below a line.
    Below,
    /// Text that goes.
    Cut,
    /// New words below the old ones.
    Words,
    /// New lines below the old ones.
    #[default]
    Lines,
    /// New lines beside the old ones, if they fit there.
    Wide,
    /// New lines beside the old ones.
    Beside,
}

#[derive(Debug, Default, Deserialize)]
pub struct InlinePart {
    pub old: [Pos; 2],
    /// Its line counts from the first of the new lines.
    pub new: [Pos; 2],
}

#[derive(Debug, Default, Deserialize)]
pub struct InlineWord {
    pub range: [Pos; 2],
    pub text: String,
}

/// A change that an extension suggests, and what it looks like.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct InlineChange {
    pub look: InlineLook,
    pub target: [Pos; 2],
    /// The first line that changes, and how many do.
    pub start: usize,
    pub count: usize,
    pub lines: Vec<String>,
    pub changes: Vec<InlinePart>,
    pub words: Vec<InlineWord>,
    /// The new letters in a line.
    pub added: String,
    /// What Shift+Tab does instead.
    pub other: Option<String>,
    /// Where it is, if not in the text with the cursor.
    pub file: Option<InlineFile>,
    /// Whether its file was opened for it just now.
    pub arrives: bool,
}

/// Another file that a suggestion is for, with its text before the change.
#[derive(Debug, Deserialize)]
pub struct InlineFile {
    pub path: PathBuf,
    pub language: String,
    pub text: String,
}

impl InlineChange {
    /// Whether no new text comes, also for a mere place to go to.
    pub fn only_removes(&self) -> bool {
        self.changes.iter().all(|part| part.new[0] == part.new[1])
    }

    /// Whether it does the same, however it is drawn.
    pub fn is_same(&self, other: &Self) -> bool {
        let of = |change: &Self| (change.target, change.start, change.count);
        let file = |change: &Self| change.file.as_ref().map(|file| file.path.clone());
        file(self) == file(other)
            && of(self) == of(other)
            && self.lines == other.lines
            && self.added == other.added
    }
}

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum InlineToolbar {
    #[default]
    OnHover,
    Always,
    Never,
}

#[derive(Debug, Deserialize)]
pub struct InlineCompletion {
    pub text: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionEdit {
    pub request_id: u64,
    pub session: u64,
    #[serde(default)]
    pub tabstops: Vec<Tabstop>,
    pub path: PathBuf,
    pub version: u64,
    pub text: String,
    pub position: Pos,
    /// Where the further cursors go.
    #[serde(default)]
    pub others: Vec<Pos>,
    #[serde(default)]
    pub spans: Vec<Span>,
}
/// What a problem is called, with a page that explains it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Hash)]
pub struct ProblemCode {
    pub value: String,
    pub target: Option<String>,
}

/// A side of a comparison.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ComparedText {
    pub path: PathBuf,
    pub language_id: String,
}

/// Another place that has to do with a problem.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RelatedPlace {
    pub path: PathBuf,
    /// Whether the path is a file on this computer.
    pub local: bool,
    pub line: usize,
    pub character: usize,
    pub end_line: usize,
    pub end_character: usize,
    pub message: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub path: PathBuf,
    /// The list of diagnostics that it comes from.
    #[serde(default)]
    pub owner: String,
    pub model_version_id: Option<u64>,
    pub line: usize,
    pub character: usize,
    pub end_line: usize,
    pub end_character: usize,
    pub severity: String,
    pub message: String,
    pub source: Option<String>,
    pub code: Option<ProblemCode>,
    #[serde(default)]
    pub tags: Vec<u8>,
    #[serde(default)]
    pub related: Vec<RelatedPlace>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum OutputChannel {
    Register {
        id: String,
        label: String,
        extension: String,
        language: Option<String>,
        level: Option<usize>,
        #[serde(default)]
        hidden: bool,
    },
    Visibility {
        id: String,
        visible: bool,
    },
    Dispose {
        id: String,
    },
    Truncate {
        id: String,
        till: u64,
    },
    Show {
        id: String,
        preserve_focus: bool,
    },
    Hide {
        id: String,
    },
    Level {
        id: String,
        level: usize,
    },
    Toggle,
    Pick,
    ClearActive,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum StatusPart {
    Text {
        text: String,
    },
    Icon {
        icon: char,
        #[serde(rename = "iconId")]
        icon_id: String,
        #[serde(default)]
        spin: bool,
    },
}

#[derive(Default, Debug, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PasteSupport {
    pub path: Option<PathBuf>,
    pub language_id: Option<String>,
    #[serde(flatten)]
    pub all: PasteWays,
    /// What the extensions of the app itself can do.
    pub builtin: BuiltinPaste,
}

#[derive(Default, Debug, Deserialize)]
#[serde(default)]
pub struct BuiltinPaste {
    #[serde(flatten)]
    pub ways: PasteWays,
    pub files: bool,
}

#[derive(Clone, Copy, Default, Debug, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PasteWays {
    pub can_copy: bool,
    pub can_paste: bool,
    pub plain: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineMenus {
    pub token: String,
    pub pinned: bool,
    pub selection: Vec<Option<u64>>,
    pub rows: std::collections::BTreeMap<String, usize>,
    pub tables: Vec<Vec<MenuEntry>>,
}

/// All rows of extensions so far.
#[derive(Debug, Deserialize)]
pub struct TimelinePage {
    pub id: u64,
    pub loading: bool,
    pub more: bool,
    /// The time of the last row, if there are more.
    pub until: Option<i64>,
    pub items: Vec<TimelineItem>,
    /// Their names and titles.
    #[serde(default)]
    pub sources: Vec<(String, String)>,
    /// Whether there are sources for the whole workspace.
    #[serde(default)]
    pub workspace: bool,
    pub menus: Option<Box<TimelineMenus>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineItem {
    pub key: u64,
    pub label: String,
    pub timestamp: i64,
    pub description: String,
    pub tooltip: String,
    pub action: Option<u64>,
    pub icon: Option<char>,
    pub icon_id: Option<String>,
    /// It is a version of a file that can be opened.
    #[serde(default)]
    pub comparable: bool,
    /// The path or the address of what the row stands for.
    pub resource: Option<PathBuf>,
}

/// What a row of an extension stands for.
#[derive(Clone, Debug, Deserialize)]
pub struct TimelineText {
    pub id: u64,
    pub key: u64,
    pub uri: String,
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub text: String,
    pub encoding: Option<String>,
    /// Why there is no text.
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LanguageStatusItem {
    pub id: String,
    pub name: String,
    pub source: String,
    pub severity: u8,
    pub busy: bool,
    pub parts: Vec<StatusPart>,
    pub short: Vec<StatusPart>,
    pub detail: String,
    pub command: Option<String>,
    pub tooltip: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct StatusEntry {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub parts: Vec<StatusPart>,
    pub command: Option<String>,
    pub tooltip: Option<String>,
    /// The host has a tooltip that is more than a line of text.
    #[serde(default)]
    pub asks: bool,
    /// What a screen reader says in place of the text.
    pub spoken: Option<String>,
    pub color: Option<crate::theme::status::Color>,
    pub background: Option<String>,
    #[serde(default)]
    pub left: bool,
    #[serde(default)]
    pub priority: f64,
    #[serde(default)]
    pub secondary: i64,
    #[serde(default)]
    pub revision: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SaveTarget {
    Text {
        path: PathBuf,
        version: u64,
    },
    Virtual {
        uri: String,
        model: u64,
        version: u64,
        /// Nobody has to choose a place that is free.
        path: Option<PathBuf>,
    },
    Notebook {
        path: Option<PathBuf>,
        id: String,
        revision: u64,
    },
    Binary {
        path: PathBuf,
        id: String,
        revision: u64,
    },
    Search {
        id: u64,
    },
    Untitled,
    /// The active editor, if it has changes and no file.
    ActiveDraft,
}

#[derive(Debug, Deserialize)]
pub struct FolderAddition {
    pub path: PathBuf,
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderEdit {
    pub request_id: u64,
    pub extension_name: String,
    pub revision: u64,
    pub index: usize,
    pub delete_count: usize,
    pub additions: Vec<FolderAddition>,
}

/// An editor or a kind of notebook that an extension brings, and the files
/// it is for.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorType {
    pub id: String,
    pub label: String,
    /// The extension, unless it is a built-in one.
    #[serde(default)]
    pub from: Option<String>,
    /// It only opens when somebody chooses it.
    #[serde(default)]
    pub optional: bool,
    /// How much it wants to compare files: 3 is by default, 0 only if it is asked for.
    #[serde(default)]
    pub compares: u8,
    #[serde(default)]
    pub notebook: bool,
    /// Markdown that says how to use it, with `<keybinding:command>` for keys.
    #[serde(default)]
    pub help: Option<String>,
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    /// Where the server of another computer listens.
    Authority(remote::Resolved),
    /// What to call it.
    AuthorityName {
        name: String,
    },
    /// What extensions call the places of the folders that they provide.
    FolderNames {
        folders: Vec<crate::remote::provided::Style>,
    },
    /// Lines that a search has found on the other computer.
    FoundThere {
        id: u64,
        path: PathBuf,
        lines: Vec<crate::workspace::search::there::Line>,
    },
    /// The cells of a notebook that no editor shows.
    CellsThere {
        id: u64,
        path: PathBuf,
        cells: Vec<crate::workspace::search::cells::Closed>,
    },
    /// Files that are there.
    NamesThere {
        id: u64,
        paths: Vec<PathBuf>,
    },
    SearchedThere {
        id: u64,
        /// The open files that the search counts.
        #[serde(default)]
        paths: Vec<PathBuf>,
        #[serde(default)]
        limited: bool,
        /// Schemes that no extension can search.
        #[serde(default)]
        unable: Vec<String>,
        #[serde(default)]
        notes: Vec<String>,
        error: Option<String>,
    },
    /// An extension has moved something on the other computer.
    MovedThere {
        path: PathBuf,
        new_path: PathBuf,
    },
    /// Git of the other computer has come or gone.
    #[serde(skip)]
    GitThere(crate::remote::git::News),
    BrowserTab(BrowserRequest),
    /// Something for the developer tools of a tab, or their end.
    BrowserTools {
        line: u64,
        message: Option<Value>,
    },
    Power(power::Request),
    /// One for each folder of the workspace, or one without a folder.
    TerminalEnvironment {
        folders: Vec<terminals::Contribution>,
    },
    WorkspaceFolders(FolderEdit),
    ReviewComments(Box<review_comments::Snapshot>),
    FocusComments,
    EditorInset(Box<insets::Request>),
    ReviewSubmitted {
        token: u64,
    },
    /// A picture of an author or a reaction, with its content.
    ReviewPicture {
        id: u64,
        data: String,
    },
    CommentCommand {
        id: String,
        #[serde(default)]
        file: bool,
    },
    TimelineCommand {
        id: String,
        path: Option<PathBuf>,
    },
    Timeline(Box<TimelinePage>),
    TimelineMenus {
        id: u64,
        menus: Box<TimelineMenus>,
    },
    TimelineText(Box<TimelineText>),
    FileDecorationProviders {
        enabled: bool,
    },
    Ports {
        ports: Vec<Port>,
    },
    PortInput {
        request_id: u64,
        kind: String,
        key: Option<String>,
        #[serde(default)]
        value: String,
    },
    DismissPortInput {
        request_id: u64,
    },
    FileDecorations {
        version: u64,
        entries: Vec<FileDecoration>,
    },
    Menus(Menus),
    Diff(Box<Diff>),
    ImageDiff(Box<ImageDiff>),
    CustomDiff(Box<CustomDiff>),
    /// The page for a side of a comparison did not open. `whole` says that it
    /// would have shown both sides.
    ComparedPage {
        id: String,
        side: usize,
        #[serde(default)]
        whole: bool,
        error: String,
    },
    /// The extension shows a comparison in one page now, or in two.
    CompareAgain {
        id: String,
    },
    MultiDiff(Box<MultiDiff>),
    MultiDiffText(Box<MultiDiffText>),
    /// What a list of an extension has now.
    MultiDiffFiles {
        source: String,
        files: Vec<ChangedFile>,
    },
    /// An extension has another text for a document in lists.
    MultiDiffChanged {
        uri: String,
    },
    ReserveUntitled {
        number: usize,
    },
    VirtualDocument(Box<VirtualDocument>),
    VirtualLabels {
        labels: Vec<VirtualLabel>,
    },
    Playground {
        texts: Vec<PlaygroundText>,
    },
    /// The first save of a new text uses it.
    VirtualEncoding {
        request_id: u64,
        uri: String,
        model: u64,
        encoding: String,
    },
    /// Without `to` the file is gone.
    VirtualMove {
        request_id: u64,
        uri: String,
        model: u64,
        version: u64,
        to: Option<VirtualLabel>,
        #[serde(default)]
        language_id: String,
        #[serde(default)]
        writable: bool,
    },
    VirtualSaveRequest {
        request_id: u64,
        uri: String,
        model: u64,
        version: u64,
    },
    /// Extensions have changed the text that is about to be written.
    VirtualPrepared {
        request_id: u64,
        uri: String,
        session: u64,
        version: u64,
    },
    VirtualWritten {
        uri: String,
        model: u64,
        version: u64,
        session: u64,
        /// An extension does not want the file to be written.
        #[serde(default)]
        cancelled: bool,
        error: Option<String>,
    },
    VirtualSelection {
        uri: String,
        version: u64,
        model: u64,
        #[serde(default)]
        secondary: Vec<(Pos, Pos)>,
        anchor: Pos,
        active_position: Pos,
    },
    /// Which sides of a comparison languages can be asked about.
    Comparison {
        version: u64,
        texts: [Option<ComparedText>; 2],
    },
    DiffReveal {
        tab_id: String,
        modified: String,
        version: u64,
        start: Pos,
        end: Pos,
        kind: u8,
    },
    /// The same for an editor that is no tab.
    MoreReveal {
        id: String,
        version: u64,
        start: Pos,
        end: Pos,
        kind: u8,
    },
    MoreSelect {
        id: String,
        version: u64,
        selections: Vec<(Pos, Pos)>,
    },
    VirtualReveal {
        uri: String,
        start: Pos,
        end: Pos,
        kind: u8,
    },
    ScmGutter {
        session: u64,
        ranges: Option<Vec<[usize; 4]>>,
        label: Option<String>,
        original: Option<String>,
        /// The address of the original, and the menu above a change.
        resource: Option<String>,
        menu: Option<usize>,
    },
    NavigateScmChange {
        previous: bool,
    },
    Decorations {
        update: crate::workbench::decorations::Update,
    },
    TabMenu {
        id: u64,
        items: Vec<MenuEntry>,
    },
    LineMenu {
        id: u64,
        items: Vec<MenuEntry>,
    },
    ExplorerMenu {
        id: u64,
        items: Vec<MenuEntry>,
    },
    PageMenu {
        id: u64,
        items: Vec<MenuEntry>,
    },
    ScmValidation {
        handle: usize,
        revision: u64,
        text: String,
        cursor: Option<usize>,
        validation: Option<InputValidation>,
    },
    /// What extensions add to rows that aren't files. A row has the number of
    /// its menu.
    RowMenus {
        place: String,
        menus: Vec<Vec<MenuEntry>>,
    },
    /// The answer for one of these menus that is about to open.
    RowMenu {
        id: u64,
        items: Vec<MenuEntry>,
        /// What only the host knows about the row, for conditions.
        #[serde(default)]
        says: std::collections::HashMap<String, bool>,
    },
    /// An action beside the message of a commit starts or ends.
    MessageAction {
        handle: Option<usize>,
        running: bool,
    },
    ScmMenus {
        handle: usize,
        actions: Vec<Vec<MenuEntry>>,
    },
    Scm {
        handle: usize,
        provider: Option<Box<scm::Provider>>,
    },
    /// What extensions do with the API of Git.
    Git {
        request_id: Option<u64>,
        call: crate::workbench::GitCall,
    },
    GitRepositories {
        request_id: u64,
    },
    GitRepositoryChanged {
        root: PathBuf,
    },
    Testing {
        snapshot: testing::Snapshot,
    },
    TestMarks {
        file: PathBuf,
        /// The text in which an extension has looked for its tests.
        version: Option<u64>,
        marks: Vec<testing::Mark>,
    },
    TestResults {
        runs: Vec<testing::RunPatch>,
        removed: Vec<String>,
    },
    TestCoverage {
        files: Vec<testing::CoverageFile>,
        #[serde(default)]
        tests: Vec<testing::CoverageTest>,
    },
    TestCoverageFilter {
        in_editor: bool,
    },
    TestCoverageDetails(testing::CoverageDetails),
    /// Whether there is something to show decides the answer.
    PeekTestError {
        request_id: u64,
        test: String,
    },
    RevealTest {
        id: String,
        /// Open the Testing view for it.
        open: bool,
        focus: bool,
        /// Whether somebody has hidden it.
        #[serde(default)]
        hidden: bool,
    },
    Debug {
        update: debug::Update,
    },
    Themes {
        items: Vec<crate::theme::ColorTheme>,
        selected: Option<String>,
    },
    SelectTheme,
    PreviewTheme {
        id: String,
    },
    SearchExtensions {
        query: String,
    },
    Formatters(Formatters),
    SelectProductIconTheme,
    ExtensionRuntime(ExtensionRuntime),
    /// An extension can't start, because it needs another one.
    MissingExtension {
        id: String,
        needs: String,
    },
    RuntimeInfo {
        extensions: Vec<Running>,
    },
    HostProfile(HostProfile),
    SystemInfo(SystemInfo),
    HostInspector {
        address: Option<String>,
        error: Option<String>,
    },
    HostStuck(HostStuck),
    Pulse {
        id: u64,
    },
    TokenInfo(TokenInfo),
    ConditionNames {
        names: Vec<String>,
    },
    ContextKeys {
        values: BTreeMap<String, Value>,
    },
    TitleVariables {
        values: BTreeMap<String, String>,
    },
    StoredKeys {
        items: Vec<StoredKeys>,
    },
    StartupInfo {
        marks: Vec<Mark>,
        extensions: Vec<Activation>,
    },
    Ready {
        #[serde(default)]
        icons: Vec<ContributedIcon>,
        extensions: Vec<Extension>,
        #[serde(default)]
        builtins: Vec<Extension>,
        #[serde(default)]
        builtin_commands: Vec<Contribution>,
        #[serde(default)]
        preferences: Vec<Preference>,
        /// Settings with another default, also in blocks for languages.
        #[serde(default)]
        setting_defaults: Value,
        /// The names of the extensions that these are from.
        #[serde(default)]
        default_sources: Value,
        inactive: Vec<Extension>,
        /// The languages of extensions.
        #[serde(default)]
        modes: Vec<crate::document::languages::Language>,
        #[serde(default)]
        comments: std::collections::BTreeMap<String, CommentSyntax>,
        #[serde(default)]
        brackets: std::collections::BTreeMap<String, Vec<[String; 2]>>,
        #[serde(default)]
        rules: std::collections::BTreeMap<String, LanguageRules>,
        /// The language of the system, such as `de-de`.
        #[serde(default)]
        locale: String,
        /// The host has run before, and got more extensions.
        #[serde(default)]
        late: bool,
    },
    /// More extensions can only start together with all others.
    ExtensionsRefused {
        reason: String,
    },
    /// The kinds of editors that extensions bring for files.
    EditorTypes {
        types: Vec<EditorType>,
        /// Others may follow once the host has the values for their conditions.
        #[serde(default)]
        more: bool,
    },
    /// An extension reads a text that no tab shows, or no longer does.
    TextHeld {
        path: PathBuf,
        version: Option<u64>,
    },
    /// Editor commands that an extension registered over the built-in ones.
    TypingOverrides {
        ids: Vec<String>,
    },
    LanguageRules {
        language_id: String,
        rules: Option<Box<LanguageRules>>,
    },
    LanguageBrackets {
        language_id: String,
        brackets: Option<Vec<[String; 2]>>,
    },
    LanguageComments {
        language_id: String,
        comments: Option<CommentSyntax>,
    },
    Mode {
        path: PathBuf,
        language_id: String,
        version: u64,
    },
    Tree {
        tree: Tree,
        show: bool,
        #[serde(default)]
        preserve: bool,
        reveal: Option<String>,
    },
    TreeMenus {
        id: String,
        token: String,
        actions: Vec<TreeActions>,
    },
    DisposeTree {
        id: String,
    },
    /// The text of a tooltip that the window has asked for.
    Tip {
        request: u64,
        text: Option<HoverText>,
    },
    Consent(accounts::Consent),
    Accounts(accounts::Accounts),
    Secret {
        request_id: u64,
        extension: String,
        operation: secrets::Operation,
    },
    Message {
        /// Somebody waits until the message is closed.
        request_id: Option<u64>,
        level: String,
        text: String,
        source: Option<MessageSource>,
        /// Only in the list of notifications.
        #[serde(default)]
        silent: bool,
    },
    Output {
        text: String,
    },
    OutputChannel(OutputChannel),
    ChannelAppend {
        id: String,
        offset: u64,
        text: String,
    },
    LanguageStatus {
        /// The window with the focus, if there is no number.
        window: Option<u64>,
        revision: u64,
        items: Vec<LanguageStatusItem>,
    },
    Status(Box<StatusEntry>),
    Lookup(Lookup),
    HoverParts {
        id: u64,
        hovers: Vec<Hover>,
    },
    HoverChanged {
        key: u64,
        hover: Option<Hover>,
    },
    CodeActions(CodeActions),
    CodeActionList(ActionList),
    /// The conditions about ways to other places that hold for the active
    /// editor.
    EditorPlaces {
        names: Vec<String>,
    },
    EditorFeatures {
        contexts: EditorFeatures,
    },
    ShowLocations {
        request_id: u64,
        #[serde(flatten)]
        shown: ShowLocations,
    },
    FindReferences {
        request_id: u64,
        path: PathBuf,
        position: Pos,
    },
    FileOperationReview {
        session: u64,
    },
    FileOperationReady {
        session: u64,
        changes: Option<Vec<Change>>,
        error: Option<String>,
    },
    MoveFile {
        request_id: u64,
        path: PathBuf,
        new_path: PathBuf,
        /// Files of one edit have the same number.
        #[serde(default)]
        group: u64,
    },
    DiscardFile {
        request_id: u64,
        path: PathBuf,
        trash: bool,
        #[serde(default)]
        group: u64,
    },
    /// An edit of an extension created or copied this.
    MadeFile {
        path: PathBuf,
        copied: bool,
        group: u64,
    },
    ResourceEdit {
        request_id: u64,
        #[serde(default)]
        title: Option<String>,
        snapshots: Vec<crate::workspace::resource::Snapshot>,
        operations: Vec<crate::workspace::resource::Operation>,
        changes: Vec<Change>,
    },
    WorkspaceEditSequence {
        request_id: u64,
        target: SequenceTarget,
        steps: Vec<EditStep>,
    },
    RefactorPreview {
        request_id: u64,
        files: Vec<refactor::Source>,
        edits: Vec<refactor::Edit>,
    },
    /// The files of a refactoring are saved. These were not open before it.
    Refactored {
        paths: Vec<PathBuf>,
    },
    WorkspaceEdit {
        request_id: u64,
        #[serde(default)]
        title: Option<String>,
        changes: Vec<Change>,
        #[serde(default)]
        virtual_changes: Vec<VirtualChange>,
    },
    ChangeEncoding {
        path: PathBuf,
        version: u64,
        request_id: u64,
    },
    ChangeEol {
        path: Option<PathBuf>,
        uri: Option<String>,
        model: Option<u64>,
        version: u64,
        request_id: u64,
    },
    Edit {
        tab_id: Option<String>,
        crlf: Option<bool>,
        save_session: Option<u64>,
        request_id: u64,
        selection: Option<EditSelection>,
        #[serde(default)]
        spans: Vec<Span>,
        format: Option<Format>,
        #[serde(default)]
        tabstops: Vec<Tabstop>,
        path: PathBuf,
        version: u64,
        text: String,
    },
    Open {
        encoding: Option<String>,
        #[serde(flatten)]
        placement: Placement,
        request_id: u64,
        path: PathBuf,
        /// Files without text are welcome too.
        #[serde(default)]
        any: bool,
    },
    PreparedSave {
        path: PathBuf,
        session: u64,
        /// An extension does not want the file to be written.
        #[serde(default)]
        cancelled: bool,
        error: Option<String>,
    },
    /// What an extension does for a save right now.
    SaveProgress {
        path: PathBuf,
        text: String,
    },
    /// The extensions are ready, and the provider writes the file.
    VirtualWriting {
        uri: String,
        session: u64,
    },
    TidySave {
        request_id: u64,
        path: PathBuf,
        session: u64,
    },
    GitOriginal {
        request_id: u64,
        path: PathBuf,
    },
    SaveAsRequest {
        request_id: u64,
        target: SaveTarget,
    },
    SaveRequest {
        request_id: u64,
        path: PathBuf,
    },
    Selection {
        tab_id: Option<String>,
        path: PathBuf,
        version: Option<u64>,
        #[serde(default)]
        secondary: Vec<(Pos, Pos)>,
        anchor: Pos,
        active_position: Pos,
    },
    RevealRange {
        tab_id: Option<String>,
        path: PathBuf,
        start: Pos,
        end: Pos,
        kind: u8,
    },
    MoveTab {
        request_id: u64,
        tab_id: String,
        index: i64,
        column: i32,
        preserve_focus: bool,
    },
    CloseTabs {
        request_id: u64,
        ids: Vec<String>,
        #[serde(default)]
        close_groups: Vec<usize>,
        preserve_focus: bool,
    },
    PasteSupport(PasteSupport),
    Clipboard {
        request_id: u64,
        operation: String,
        text: Option<String>,
    },
    FileDialog(FileDialog),
    ModalMessage(ModalMessage),
    /// A proxy wants a name and a password from an extension.
    ProxySignIn {
        request_id: u64,
        #[serde(flatten)]
        place: crate::proxies::sign_in::Place,
        /// How many passwords it has refused.
        tries: u64,
    },
    /// A proxy wants to know the account of the user.
    ProxyAccount {
        request_id: u64,
        #[serde(flatten)]
        place: crate::proxies::sign_in::Place,
        /// Whether it also takes a name and a password.
        password: bool,
    },
    /// The proxy that the system has for an address.
    SystemProxy {
        request_id: u64,
        url: String,
    },
    Progress(Progress),
    /// A text for a screen reader.
    Announce {
        text: String,
    },
    /// Something to tell with a sound or a text.
    Signal {
        name: String,
        /// The user has asked for it, and nothing else.
        #[serde(default)]
        asked: bool,
    },
    Pick {
        request_id: u64,
        title: Option<String>,
        placeholder: Option<String>,
        initial_value: Option<String>,
        items: Option<Vec<PickItem>>,
        #[serde(default)]
        can_pick_many: bool,
        #[serde(default)]
        options: Box<PickOptions>,
        notice: Option<CornerQuestion>,
    },
    /// Formulas that a notebook shows: each as a tree, or why there is none.
    Formulas {
        id: u64,
        formulas: Vec<(Option<String>, String)>,
        #[serde(default)]
        diagrams: Vec<Diagram>,
    },
    /// Where words start and end in some lines.
    WordSegments {
        id: u64,
        lines: Vec<Vec<usize>>,
    },
    RenameSuggestions {
        session: u64,
        revision: u64,
        names: Vec<RenameName>,
    },
    CloseQuickInput {
        session: u64,
    },
    DismissPick {
        request_id: u64,
    },
    CloseCustom {
        id: String,
    },
    /// Asks for a page in the group where another one would open.
    CustomPlace {
        request_id: u64,
        ids: Vec<String>,
        #[serde(flatten)]
        placement: Placement,
    },
    MissingCustomBackup {
        request_id: u64,
        draft: Box<CustomDraft>,
    },
    CustomBackup {
        request_id: u64,
        id: String,
        revision: u64,
        draft: Box<CustomDraft>,
    },
    CustomSavedAs {
        request_id: u64,
        id: String,
        target_id: String,
        path: PathBuf,
        revision: u64,
    },
    /// What the encoding of a file might be, if its bytes tell one.
    GuessedEncoding {
        path: PathBuf,
        encoding: Option<String>,
    },
    /// Extensions have no editor for a file that isn't text. `text` tells
    /// that the user chose the text editor.
    NoEditor {
        path: PathBuf,
        /// The editor of Code GPUI that the user chose.
        view: Option<String>,
        #[serde(default)]
        text: bool,
        /// Why a notebook or a second page could not open.
        error: Option<String>,
        /// The tab that waits for the second page.
        replaces: Option<String>,
    },
    /// The user chose the notebook or the text of a file.
    ReopenAs {
        path: PathBuf,
        notebook: bool,
        /// The type of the notebook. Files can have several.
        #[serde(default)]
        view_type: Option<String>,
    },
    CustomState {
        id: String,
        revision: u64,
        dirty: bool,
        close: bool,
        saved_as: Option<String>,
    },
    SecondaryViews {
        views: Vec<ViewContribution>,
        /// Views in the panel.
        #[serde(default)]
        panel: Vec<ViewContribution>,
        #[serde(default)]
        primary: Vec<ViewContribution>,
        #[serde(default)]
        declared: Vec<String>,
        #[serde(default)]
        containers: Vec<ViewContainer>,
    },
    /// The walkthroughs of extensions that fit the window.
    Walkthroughs {
        items: Vec<crate::workbench::walkthroughs::Guide>,
    },
    /// Something happened in an extension that completes steps.
    WalkthroughProgress {
        event: String,
    },
    /// Everything that extensions show in empty views.
    ViewsWelcome {
        items: Vec<crate::workbench::empty_view::Item>,
    },
    /// A command opened a container.
    ShowViews {
        id: String,
    },
    ViewCommand {
        view_id: String,
        op: String,
    },
    ViewProvided {
        view_id: String,
    },
    ViewOpenFailed {
        view_id: String,
    },
    SecondaryBar {
        visible: Option<bool>,
    },
    PanelIcon {
        id: String,
        icon_id: Option<String>,
        icon: Option<char>,
        /// For light and dark themes.
        picture: Option<[PathBuf; 2]>,
    },
    /// What the host found where a page looked for a file.
    WebviewFile {
        request: u64,
        data: Option<String>,
    },
    ViewMetadata {
        id: String,
        title: String,
        description: Option<String>,
        badge: Option<ViewBadge>,
    },
    WebviewRestored {
        id: String,
        from: String,
        #[serde(default)]
        disposed: bool,
    },
    Panel {
        serializer: Option<String>,
        restored_from: Option<String>,
        #[serde(flatten)]
        placement: Placement,
        #[serde(default)]
        secondary: bool,
        custom: Option<Custom>,
        view_id: Option<String>,
        view_type: Option<String>,
        id: String,
        title: String,
        html: String,
        #[serde(flatten)]
        access: crate::webview::Access,
        #[serde(default)]
        find: bool,
        /// What the page of a view saved the last time.
        state: Option<gpui::SharedString>,
    },
    PostMessage {
        id: String,
        message: Value,
        #[serde(default)]
        buffers: Vec<String>,
    },
    OpenExternal {
        request_id: u64,
        url: String,
        /// The user clicked a link to this address.
        #[serde(default)]
        clicked: bool,
    },
    /// An extension wants another one installed, removed or shown.
    ExtensionRequest {
        request_id: u64,
        #[serde(flatten)]
        ask: ExtensionAsk,
    },
    /// A link that an extension handles, if the user allows it.
    ExtensionUri {
        request_id: u64,
        id: String,
        name: String,
        url: String,
    },
    /// A link to a file that something in this window opened.
    AppLink {
        url: String,
    },
    Window(WindowRequest),
    Dispose {
        id: String,
        /// Another editor comes in its place.
        #[serde(default)]
        replaced: bool,
    },
    Reveal {
        #[serde(flatten)]
        placement: Placement,
        id: String,
    },
    Diagnostics {
        items: Vec<Problem>,
    },
    SyntaxTokens {
        request_id: u64,
        language: String,
        source: String,
        position: Option<Pos>,
        runs: Option<Vec<(usize, String)>>,
        /// Only the kinds of the tokens at these places matter.
        places: Option<Vec<Pos>>,
    },
    HighlightProviders {
        enabled: bool,
    },
    TriggerHighlight,
    NavigateHighlight {
        previous: bool,
    },
    LinkedEditingProviders {
        enabled: bool,
    },
    LinkedEditing(LinkedNames),
    DocumentHighlights {
        session: u64,
        path: PathBuf,
        version: u64,
        items: Vec<Highlight>,
        #[serde(default)]
        others: Vec<PeerHighlights>,
    },
    FoldingCommand {
        id: String,
        #[serde(default)]
        args: FoldArgs,
    },
    RefreshFolding {
        enabled: bool,
    },
    FoldingRanges {
        session: u64,
        path: PathBuf,
        version: u64,
        items: Option<Vec<FoldingRange>>,
    },
    RefreshDocumentLinks,
    OpenDocumentLink,
    DefaultPaste {
        path: PathBuf,
        version: u64,
        /// Whether extensions know other ways.
        #[serde(default)]
        choices: bool,
    },
    /// An extension works on what was pasted or dropped at a place, or is done.
    TransferWait {
        id: u64,
        place: Option<TransferPlace>,
    },
    /// What was pasted or dropped can be inserted in another way.
    TransferChoices {
        path: PathBuf,
        drop: bool,
    },
    DocumentLinks {
        session: u64,
        path: PathBuf,
        version: u64,
        items: Vec<TextRange>,
    },
    RefreshCodeLenses {
        enabled: bool,
    },
    CodeLenses {
        session: u64,
        path: PathBuf,
        version: u64,
        items: Vec<CodeLens>,
    },
    RefreshSemanticTokens {
        enabled: bool,
    },
    SemanticTokens {
        session: u64,
        path: PathBuf,
        version: u64,
        legend: Vec<String>,
        data: Vec<u32>,
    },
    RefreshUnpairedBrackets,
    UnpairedBrackets {
        session: u64,
        path: PathBuf,
        version: u64,
        items: Option<Vec<u32>>,
    },
    RefreshDocumentColors {
        enabled: bool,
    },
    DocumentColors {
        session: u64,
        path: PathBuf,
        version: u64,
        items: Vec<colors::Found>,
    },
    ColorPresentations {
        id: u64,
        items: Vec<colors::Format>,
        /// The color in the text that the question was about.
        found: Option<colors::Found>,
    },
    RefreshInlayHints {
        enabled: bool,
    },
    /// What a click on a hint does.
    InlayHint {
        key: (u64, usize, usize),
        known: crate::workbench::decorations::HintKnown,
    },
    InlayHints {
        session: u64,
        path: PathBuf,
        version: u64,
        items: Vec<lsp_types::InlayHint>,
    },
    SmartSelect {
        shrink: bool,
    },
    EditorOptions {
        tab_id: Option<String>,
        path: PathBuf,
        version: u64,
        options: Value,
    },
    Indentation {
        path: PathBuf,
        version: u64,
        command: String,
        request_id: u64,
    },
    #[serde(alias = "multiCursor")]
    EditorCommand {
        tab_id: Option<String>,
        #[serde(default)]
        args: Value,
        #[serde(default)]
        auto_save: bool,
        #[serde(default)]
        exclude_brackets: bool,
        path: Option<PathBuf>,
        uri: Option<String>,
        model: Option<u64>,
        version: u64,
        command: String,
        request_id: u64,
    },
    SelectionRanges {
        session: u64,
        path: PathBuf,
        version: u64,
        items: Vec<TextRange>,
        /// The same for more cursors.
        #[serde(default)]
        others: Vec<Vec<TextRange>>,
    },
    TriggerSuggest {
        #[serde(default)]
        automatic: bool,
    },
    QuickOpen {
        query: String,
    },
    ReviewShortcuts {
        request_id: u64,
        rules: Vec<Value>,
    },
    /// An export or import of a profile asks which extensions are here.
    ProfileExtensions {
        request_id: u64,
    },
    /// Extensions of an imported profile, to ask the user about.
    InstallExtensions {
        ids: Vec<String>,
    },
    RevealRelated {
        setting: bool,
        key: String,
    },
    ShowAllSymbols,
    ReopenClosedEditor,
    LayoutCommand {
        request_id: u64,
        #[serde(default)]
        args: Value,
        #[serde(default)]
        layout: Value,
        id: String,
    },
    /// Asks for the results in the sidebar as text.
    SearchResults {
        request_id: u64,
    },
    RenderWhitespace {
        request_id: u64,
        id: String,
    },
    /// Asks what the editor adds to the schemas of settings and shortcuts.
    SchemaParts {
        request_id: u64,
        keys: Vec<String>,
    },
    NativeCommand {
        request_id: u64,
        id: String,
        #[serde(default)]
        arg: Value,
        /// A branch or a commit, for commands of Git.
        text: Option<String>,
    },
    /// The end of a command that is one of several.
    CommandRan {
        run: u64,
        error: Option<String>,
    },
    EditorViewCommand {
        request_id: u64,
        id: String,
    },
    Outline {
        session: u64,
        path: PathBuf,
        version: u64,
        items: Vec<Symbol>,
        #[serde(default)]
        crumbs: bool,
    },
    StickyOutline {
        session: u64,
        path: PathBuf,
        version: u64,
        ranges: Vec<(usize, usize)>,
    },
    EditorZoom {
        id: String,
    },
    EditorPicker {
        id: String,
    },
    Hierarchy(Box<Hierarchy>),
    HierarchyClosed {
        session: u64,
    },
    HierarchyCommand {
        id: String,
    },
    WorkspaceSymbols {
        session: u64,
        items: Vec<WorkspaceSymbol>,
    },
    WorkspaceSymbol {
        session: u64,
        item: Option<WorkspaceSymbol>,
    },
    CustomNavigation {
        id: String,
        enabled: bool,
        version: Option<u64>,
        selection: Option<(Pos, Pos)>,
    },
    GotoSymbol,
    DocumentSymbols {
        id: Option<String>,
        session: u64,
        path: PathBuf,
        version: u64,
        items: Vec<Symbol>,
    },
    TriggerSignature,
    SignatureTriggers {
        open: String,
        retrigger: String,
    },
    Signatures {
        session: u64,
        path: PathBuf,
        version: u64,
        #[serde(flatten)]
        help: lsp_types::SignatureHelp,
    },
    RefreshInlineCompletions {
        enabled: bool,
        /// Whether to ask now, and only for some suggestions.
        only: Option<String>,
        /// Whether another suggestion was just accepted.
        #[serde(default)]
        follows: bool,
        /// The question whose answer goes on in the file in front.
        moved: Option<u64>,
    },
    InlineColors {
        session: u64,
        index: usize,
        lines: Vec<Vec<(usize, String)>>,
    },
    InlineCompletions {
        session: u64,
        items: Vec<InlineCompletion>,
        change: Option<InlineChange>,
        #[serde(default)]
        toolbar: InlineToolbar,
    },
    DismissInlinePreview {
        session: u64,
    },
    InlineCompletionEdit {
        #[serde(flatten)]
        edit: CompletionEdit,
        remaining: Option<String>,
    },
    InlineAction {
        action: InlineAction,
    },
    CompletionEdit(CompletionEdit),
    Completions(CompletionList),
    /// A provider came or went while a list is open.
    CompletionsChanged,
    /// The accepted suggestion does not change anything.
    CompletionDropped {
        session: u64,
    },
    CompletionDetails(CompletionDetails),
    /// Typing one of these asks for suggestions.
    CompletionCharacters {
        path: PathBuf,
        characters: String,
    },
    SnippetPrefixes {
        path: PathBuf,
        language_id: String,
        prefixes: Vec<String>,
    },
    SnippetTransformed {
        session: u64,
        values: Option<Vec<String>>,
        error: Option<String>,
    },
    NotebookKernel {
        id: String,
        kernel: notebook::Kernel,
    },
    NotebookVariables {
        repl: bool,
        rows: Vec<notebook::Variable>,
    },
    /// The names of files that can be notebooks, and the type of each.
    NotebookFiles {
        patterns: serde_json::Map<String, Value>,
    },
    /// The terminals that extensions can open.
    TerminalProfiles {
        profiles: Vec<terminals::Offer>,
    },
    NotebookCompared(Box<notebook::Compared>),
    NotebookEdits {
        request_id: u64,
        edits: Vec<notebook::Edit>,
    },
    /// The parts of one edit come one after the other.
    EditGroup {
        group: u64,
        op: EditGroup,
    },
    CellTexts {
        request_id: u64,
        edits: Vec<notebook::Texts>,
    },
    /// Before a save: remove whitespace, or fix the last line.
    TidyCells {
        request_id: u64,
        id: String,
        revision: u64,
        step: crate::workbench::TidyStep,
        #[serde(default)]
        typing: bool,
    },
    Notebook {
        request_id: Option<u64>,
        event: notebook::NotebookEvent,
    },
    /// The program of a debugger, in a terminal outside of the app.
    DebugOutside {
        request_id: u64,
        #[serde(flatten)]
        run: Box<terminals::Outside>,
    },
    /// Whether the shell with this number runs a program.
    ShellBusy {
        request_id: u64,
        pid: u32,
    },
    TaskConfirm {
        request_id: u64,
        #[serde(flatten)]
        review: Box<tasks::Review>,
    },
    Task {
        event: tasks::TaskEvent,
    },
    Terminal {
        event: terminals::TerminalEvent,
    },
    /// An extension would like the user to trust the folder.
    RequestTrust,
    /// The tests of an extension that somebody works on are over.
    TestsEnded {
        code: i32,
    },
    Stopped,
}

pub struct BuiltinLanguages {
    pub git: bool,
    pub typescript: bool,
    pub json: bool,
    pub css: bool,
    pub html: bool,
    pub markdown: bool,
    pub emmet: bool,
    pub notebooks: bool,
    /// Names of the small extensions, or a star for all of them.
    pub bundled: &'static str,
}

/// The folder with the host and all that is built for it.
pub fn dist() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?;
    let bundled = exe.parent()?.join("../Resources/host/dist");
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/dist");
    [bundled, own]
        .into_iter()
        .find(|dir| dir.join("host.mjs").is_file())
}

/// The Node.js that comes with the app, or another one in a build of the
/// sources.
pub fn node() -> Result<PathBuf> {
    let exe = env::current_exe()?;
    let bundled = exe.with_file_name(format!("node{}", env::consts::EXE_SUFFIX));
    if bundled.is_file() {
        return Ok(bundled);
    }
    Ok(env::var_os("CODE_GPUI_NODE").map_or_else(|| "node".into(), PathBuf::from))
}

/// Folders of extensions. Those of packages stay for as long as this does.
#[derive(Default)]
pub struct Roots {
    folders: Vec<PathBuf>,
    packages: Vec<unpacked::Unpacked>,
}

impl Roots {
    /// Each path is a folder or a package, which gets unpacked.
    pub fn open(data: &Path, extensions: &[PathBuf]) -> Result<Self> {
        let mut roots = Self::default();
        for path in extensions {
            let extension = if path.is_file() {
                let package = unpacked::open(data, path)?;
                let root = package.path().to_owned();
                roots.packages.push(package);
                root
            } else {
                std::path::absolute(path)?
            };
            ensure!(
                extension.join("package.json").is_file(),
                "Missing package.json in {}",
                path.display()
            );
            roots.folders.push(extension);
        }
        Ok(roots)
    }

    /// Why some of them don't stay for the next start.
    pub fn problems(&self) -> impl Iterator<Item = String> {
        self.packages.iter().filter_map(|package| {
            let folder = package.path().display();
            let problem = package.problem.as_ref()?;
            Some(format!("{folder} is only for now. {problem}"))
        })
    }
}

pub struct Host {
    pub power: power::Service,
    /// Git of the other computer, if the window has one.
    pub git: Option<Arc<crate::remote::git::Runner>>,
    child: Arc<Mutex<Child>>,
    pub sender: queue::Sender,
    roots: Roots,
    /// How many of the roots it has told about. None of them before it is ready.
    known: Option<usize>,
    pub extension_roots: Vec<PathBuf>,
    /// Extensions provide files over these.
    ears: Ears,
}

/// Nothing hears any more once the extension host has ended.
type Ears = Arc<Mutex<Option<Vec<link::Ear>>>>;

/// A line of the extension host. Answers about the files of an extension go
/// to whoever has asked for them.
fn heard(line: &str, ears: &Ears) -> serde_json::Result<Option<Event>> {
    let mut value: Value = serde_json::from_str(line)?;
    if value["type"] != "provided" {
        return crate::remote::from_host(value).map(Some);
    }
    use base64::prelude::*;
    let content = value["content"].as_str().unwrap_or_default();
    let content = BASE64_STANDARD
        .decode(content)
        .map_err(serde::de::Error::custom)?;
    let line = value["line"].take();
    let ears = ears.lock().unwrap();
    for ear in ears.iter().flatten() {
        if value["scheme"] == ear.scheme() {
            ear.hear(&line, &content);
        }
    }
    Ok(None)
}

/// The script of the extension host, with other data beside it.
pub fn script() -> Option<PathBuf> {
    Some(dist()?.join("host.mjs"))
}

impl Host {
    pub fn process_id(&self) -> Option<u32> {
        self.child.lock().ok().map(|child| child.id())
    }

    /// What it has ended with. After its last word it takes a moment.
    pub fn exit_code(&self) -> Option<i32> {
        let mut child = self.child.lock().ok()?;
        for _ in 0..20 {
            if let Some(status) = child.try_wait().ok()? {
                return status.code();
            }
            thread::sleep(Duration::from_millis(10));
        }
        None
    }

    pub fn start(
        workspace: &crate::workspace::Workspace,
        extensions: &[PathBuf],
        disabled: &crate::installed::enablement::Disabled,
        builtins: BuiltinLanguages,
        user: [Option<PathBuf>; 5],
        conditions: Conditions,
        logs: Option<&Path>,
    ) -> Result<(Self, async_channel::Receiver<Event>)> {
        let exe = env::current_exe()?;
        let builtin_root = dist().context(
            "Build the extension host with npm ci --prefix host && npm run build --prefix host",
        )?;
        let host = builtin_root.join("host.mjs");
        search_program::place(&builtin_root);
        let mut command = Command::new(node()?);
        command.envs(crate::shell_env::vars());
        #[cfg(feature = "smoke")]
        if env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == "--smoke-test")
            && (env::var_os("CODE_GPUI_DEVICE_PROBE").is_some()
                || env::var_os("CODE_GPUI_ENTERPRISE_AUTH_PROBE").is_some())
        {
            let enterprise = env::var_os("CODE_GPUI_ENTERPRISE_AUTH_PROBE").is_some();
            let mock = Path::new(env!("CARGO_MANIFEST_DIR")).join(if enterprise {
                "host/test/enterprise-fixture/mock.mjs"
            } else {
                "host/test/device-fixture/mock.mjs"
            });
            let url = url::Url::from_file_path(mock).expect("absolute device test path");
            command
                .arg("--import")
                .arg(url.as_str())
                .env_remove("DEVICE_CASE")
                .env_remove("DEVICE_LOG");
            if enterprise {
                command.env("DEVICE_CASE", "root");
            }
        }
        match &conditions.restricted {
            Some(mode) => {
                command.env("CODE_GPUI_RESTRICTED", serde_json::to_string(mode)?);
                // The app itself can have started in the folder. A program that
                // an extension calls by name must not come from there.
                command.current_dir(&builtin_root);
                if let Some(data) = env::var_os("CODE_GPUI_DATA_DIR") {
                    command.env("CODE_GPUI_DATA_DIR", std::path::absolute(data)?);
                }
            }
            None => {
                command.env_remove("CODE_GPUI_RESTRICTED");
            }
        }
        command.env("CODE_GPUI_TASK_TERMINALS", "1");
        // For ${execPath} in tasks and launch configurations.
        command.env("CODE_GPUI_EXECUTABLE", &exe);
        command.env(
            "CODE_GPUI_NATIVE_POWER",
            if cfg!(any(windows, target_os = "macos")) {
                "1"
            } else {
                "0"
            },
        );
        for (name, on) in [
            ("CODE_GPUI_WINDOW_FOCUSED", conditions.focused),
            ("CODE_GPUI_WINDOW_ACTIVE", conditions.active),
            ("CODE_GPUI_PLAIN_SETTINGS", conditions.plain),
            ("CODE_GPUI_METERED", conditions.metered),
            ("CODE_GPUI_SCREEN_READER", conditions.reader),
        ] {
            command.env(name, if on { "1" } else { "0" });
        }
        command.env("CODE_GPUI_POLICIES", &conditions.policies);
        command.env("CODE_GPUI_WINDOW", conditions.window.to_string());
        command.env(
            "CODE_GPUI_COLOR_THEME",
            serde_json::to_string(&conditions.theme)?,
        );
        command.env(
            "CODE_GPUI_DISABLED_EXTENSIONS",
            serde_json::to_string(disabled)?,
        );
        command.env(
            "CODE_GPUI_BUILTIN_GIT",
            if builtins.git { "1" } else { "0" },
        );
        command.env(
            "CODE_GPUI_BUILTIN_TYPESCRIPT",
            if builtins.typescript { "1" } else { "0" },
        );
        command.env(
            "CODE_GPUI_BUILTIN_JSON",
            if builtins.json { "1" } else { "0" },
        );
        command.env(
            "CODE_GPUI_BUILTIN_CSS",
            if builtins.css { "1" } else { "0" },
        );
        command.env(
            "CODE_GPUI_BUILTIN_HTML",
            if builtins.html { "1" } else { "0" },
        );
        command.env(
            "CODE_GPUI_BUILTIN_EMMET",
            if builtins.emmet { "1" } else { "0" },
        );
        command.env(
            "CODE_GPUI_BUILTIN_MARKDOWN",
            if builtins.markdown { "1" } else { "0" },
        );
        // What another profile than the default one uses.
        let names = [
            "CODE_GPUI_USER_SETTINGS",
            "CODE_GPUI_USER_KEYBINDINGS",
            "CODE_GPUI_USER_SNIPPETS",
            "CODE_GPUI_USER_TASKS",
            "CODE_GPUI_USER_STATE",
        ];
        for (name, path) in names.into_iter().zip(user) {
            match path {
                Some(path) => command.env(name, std::path::absolute(path)?),
                None => command.env_remove(name),
            };
        }
        command.env(
            "CODE_GPUI_BUILTIN_NOTEBOOKS",
            if builtins.notebooks { "1" } else { "0" },
        );
        command.env("CODE_GPUI_BUILTIN_EXTENSIONS", builtins.bundled);
        if let Some(locale) = crate::workbench::locale::for_host() {
            command.env("CODE_GPUI_LOCALE", locale);
        }
        match crate::workbench::locale::file() {
            Some(file) => command.env("CODE_GPUI_LANGUAGE_FILE", file),
            None => command.env_remove("CODE_GPUI_LANGUAGE_FILE"),
        };
        // Extensions of this computer see no folder there. Those that
        // provide the folders learn of them in another way.
        let is_elsewhere = crate::remote::is(&workspace.root);
        let elsewhere = is_elsewhere.then(env::home_dir).flatten();
        let root = elsewhere.as_ref().unwrap_or(&workspace.root);
        if let Ok(data) = crate::installed::data_for(&workspace.root) {
            command.env("NODE_COMPILE_CACHE", code_cache::folder(&data));
        }
        command
            .env_remove("CODE_GPUI_WORKSPACE_FOLDERS")
            .env_remove("CODE_GPUI_WORKSPACE_FILE");
        if elsewhere.is_some() {
            command.env("CODE_GPUI_WORKSPACE_FOLDERS", "[]");
            let file = workspace.project.file.as_ref();
            if let Some(file) = file.filter(|file| !crate::remote::is(file)) {
                command.env("CODE_GPUI_WORKSPACE_FILE", file);
            }
        } else if workspace.project.multi() || workspace.project.is_empty() {
            // Those of an extension have an address.
            let mut folders = serde_json::to_value(&workspace.project.folders)?;
            crate::remote::to_host(&mut folders);
            command.env("CODE_GPUI_WORKSPACE_FOLDERS", folders.to_string());
            if let Some(file) = &workspace.project.file {
                command.env("CODE_GPUI_WORKSPACE_FILE", file);
            }
        }
        let session = crate::cli::session();
        if session.log == Default::default() {
            command.env_remove("CODE_GPUI_LOG_LEVELS");
        } else {
            let levels = serde_json::to_string(&session.log)?;
            command.env("CODE_GPUI_LOG_LEVELS", levels);
        }
        // Only the window with the extension that somebody works on is about it.
        let develop = Some(&session.develop).filter(|develop| develop.is_in(extensions));
        match develop {
            Some(develop) => command.env("CODE_GPUI_DEVELOPMENT", serde_json::to_string(develop)?),
            None => command.env_remove("CODE_GPUI_DEVELOPMENT"),
        };
        let mut said = None;
        if let Some(inspect) = session.inspect
            && (develop.is_some() || !session.develop.is_on())
        {
            let (option, text) = inspect.option();
            command.arg(option);
            said = text;
        }
        match logs {
            Some(folder) => command.env("CODE_GPUI_LOGS_DIR", std::path::absolute(folder)?),
            None => command.env_remove("CODE_GPUI_LOGS_DIR"),
        };
        // The UI smoke test changes the preferred theme. Keep its settings
        // inside the disposable project unless the runner supplies a test store.
        #[cfg(feature = "smoke")]
        if env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == "--smoke-test")
        {
            command.env("CODE_GPUI_NO_INTERNET", "1");
            if env::var_os("CODE_GPUI_ENTERPRISE_AUTH_PROBE").is_some() {
                command.env(
                    "CODE_GPUI_DATA_DIR",
                    root.with_file_name("enterprise-smoke-state"),
                );
            } else if env::var_os("CODE_GPUI_EXTENSION_SETTINGS_PROBE").is_some() {
                command.env("CODE_GPUI_DATA_DIR", root.with_file_name("setting-profile"));
            } else if env::var_os("CODE_GPUI_DATA_DIR").is_none() {
                command.env("CODE_GPUI_DATA_DIR", root.with_file_name("smoke-state"));
            }
        }
        command.arg("--experimental-vm-modules").arg(host).arg(root);
        let data = crate::installed::data_for(&workspace.root)?;
        let roots = Roots::open(&data, extensions)?;
        command.args(&roots.folders);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Could not start the extension host with Node.js 24")?;
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let child = Arc::new(Mutex::new(child));
        let (tx, events) = async_channel::bounded(512);
        if let Some(text) = said {
            let _ = tx.try_send(Event::Output { text });
        }
        for text in roots.problems() {
            let _ = tx.try_send(Event::Output { text });
        }
        unpacked::tidy(&data);
        let stalled = child.clone();
        let warning = tx.clone();
        let (sender, input) = queue::channel(move || {
            // The writer may be stuck in a full OS pipe. Killing the sidecar
            // releases that write and the stdout reader reports Stopped.
            let _ = warning.try_send(Event::Output {
                text: "Extension host stopped consuming document updates. Input queue full.".into(),
            });
            if let Ok(mut child) = stalled.try_lock() {
                let _ = child.kill();
            }
        });
        if develop.is_some_and(|develop| develop.debugged) {
            sender.be_patient();
        }
        thread::spawn(move || {
            let _ = input.write_to(stdin);
        });
        let log = tx.clone();
        let open = develop.map(|develop| develop.expect_output());
        thread::spawn(move || {
            for text in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(develop) = develop {
                    tell_developer(develop, &text);
                }
                // The last words of tests come while the window closes.
                let gone = log.send_blocking(Event::Output { text }).is_err();
                if gone && develop.is_none() {
                    break;
                }
            }
            drop(open);
        });
        let schemes = workspace.schemes.clone();
        let ears = Ears::new(Mutex::new(Some(vec![])));
        let hears = ears.clone();
        let authority = workspace.project.authority();
        let git =
            authority.map(|authority| crate::remote::git::Runner::new(authority, sender.clone()));
        let runner = git.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(runner) = &runner
                    && line.starts_with(r#"{"type":"gitThere""#)
                {
                    // Whoever waits for an answer must not wait for the window.
                    let line = serde_json::from_str(&line).ok();
                    if let Some(news) = line.and_then(|line| runner.hear(line))
                        && tx.send_blocking(Event::GitThere(news)).is_err()
                    {
                        break;
                    }
                    continue;
                }
                let event = if is_elsewhere || !schemes.is_empty() {
                    schemes.during(|| heard(&line, &hears))
                } else {
                    serde_json::from_str(&line).map(Some)
                };
                let event = event.unwrap_or_else(|err| {
                    Some(Event::Output {
                        text: format!("Host protocol error: {err}"),
                    })
                });
                if let Some(event) = event
                    && tx.send_blocking(event).is_err()
                {
                    break;
                }
            }
            hears.lock().unwrap().take();
            if let Some(runner) = &runner {
                runner.leave("The extension host has ended.".into());
            }
            let _ = tx.send_blocking(Event::Stopped);
        });
        Ok((
            Self {
                child,
                git,
                power: power::Service::default(),
                sender,
                roots,
                known: None,
                extension_roots: vec![],
                ears,
            },
            events,
        ))
    }
    /// The way to the files of an extension.
    pub fn provide(&self, key: &str) -> (Arc<Link>, async_channel::Receiver<link::Event>) {
        let (link, ear, events) = Link::provide(key, self.sender.clone());
        if let Some(ears) = self.ears.lock().unwrap().as_mut() {
            ears.retain(|other| other.key() != key);
            ears.push(ear);
        }
        (link, events)
    }

    // Only registered extensions can contribute native themes. The host
    // indexes icon resources by this same compacted list, not launch order.
    pub fn publish_roots(&mut self, loaded: &[Extension]) {
        self.known = Some(self.roots.folders.len());
        self.extension_roots = loaded
            .iter()
            .filter_map(|ext| self.roots.folders.get(ext.root).cloned())
            .collect();
    }

    /// Whether it has told about its extensions.
    pub fn is_ready(&self) -> bool {
        self.known.is_some()
    }

    /// More extensions, while the others run. It answers like at its start, or refuses.
    pub fn add(&mut self, mut more: Roots) {
        self.send(serde_json::json!({"type":"addExtensions", "roots":more.folders}));
        self.roots.folders.append(&mut more.folders);
        self.roots.packages.append(&mut more.packages);
    }

    /// It has refused those of the last `add`.
    pub fn drop_added(&mut self) {
        if let Some(known) = self.known {
            self.roots.folders.truncate(known);
        }
    }

    pub fn send(&self, value: Value) {
        let _ = self.sender.send(value);
    }

    /// The same as `send` with a document's `snapshot`, without a copy.
    pub fn send_document(&self, doc: &crate::document::Document, event: Value) {
        let _ = self.sender.send_text(event, doc.text.clone(), doc.crlf);
    }
}

/// What the program that has started this window wants to know of its extensions.
fn tell_developer(develop: &crate::cli::develop::Develop, line: &str) {
    let address = line.starts_with("Debugger listening on ");
    if develop.debugged && address || develop.prints() && !address {
        // Nobody may listen any more.
        let mut out = std::io::stdout();
        let _ = out
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| out.flush());
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(git) = &self.git {
            git.close();
        }
        // Drop all senders on shutdown to deliver EOF. Reap even an unresponsive host.
        let child = self.child.clone();
        let dirs = std::mem::take(&mut self.roots.packages);
        thread::spawn(move || {
            let _dirs = dirs;
            let mut child = child.lock().unwrap();
            // Extensions have 5 seconds to end, as in Code - OSS. Whoever
            // debugs them doesn't wait for a host that stands still.
            let steps = if crate::cli::session().develop.debugged {
                25
            } else {
                150
            };
            for _ in 0..steps {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                thread::sleep(Duration::from_millis(40));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}
