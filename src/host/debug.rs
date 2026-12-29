use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// DAP source locations are one-based. Convert only at the native editor boundary.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Spot {
    pub line: usize,
    pub column: Option<usize>,
}

/// It is kept and sent with the place that the user has chosen.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Breakpoint {
    #[serde(default)]
    pub id: String,
    pub path: PathBuf,
    /// A place on the line in UTF-16 code units. The whole line has none.
    pub column: Option<usize>,
    /// Another breakpoint that has to be hit first.
    pub triggered_by: Option<String>,
    /// The other breakpoint was not hit yet in this run.
    #[serde(default)]
    pub pending: bool,
    /// Where the debugger has set it.
    pub bound: Option<Spot>,
    /// Where the user has set it, if it is shown at another place.
    #[serde(skip)]
    pub asked: Option<Spot>,
    /// The file has changes that the debugger doesn't know.
    #[serde(skip)]
    pub is_stale: bool,
    #[serde(flatten)]
    pub binding: SourceBinding,
}

impl Serialize for Breakpoint {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Row<'a> {
            id: &'a str,
            path: &'a Path,
            #[serde(skip_serializing_if = "Option::is_none")]
            column: Option<usize>,
            #[serde(skip_serializing_if = "Option::is_none")]
            triggered_by: Option<&'a str>,
            #[serde(flatten)]
            binding: SourceBinding,
        }
        let (line, column) = match self.asked {
            Some(spot) => (spot.line, spot.column),
            None => (self.binding.line, self.column),
        };
        Row {
            id: &self.id,
            path: &self.path,
            column,
            triggered_by: self.triggered_by.as_deref(),
            binding: SourceBinding {
                line,
                ..self.binding.clone()
            },
        }
        .serialize(serializer)
    }
}

impl std::ops::Deref for Breakpoint {
    type Target = SourceBinding;
    fn deref(&self) -> &Self::Target {
        &self.binding
    }
}

impl std::ops::DerefMut for Breakpoint {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.binding
    }
}

// Generated sources have no local path and must never enter persisted
// workspace breakpoints or a filesystem rename.
#[derive(Debug, Deserialize)]
pub struct GeneratedBreakpoint {
    pub id: String,
    pub uri: String,
    pub session: String,
    pub title: String,
    pub requested: usize,
    #[serde(flatten)]
    pub binding: SourceBinding,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceBinding {
    pub line: usize,
    pub verified: Option<bool>,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_message: Option<String>,
    /// How the debugger carries it out, by the name that it has there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing)]
    pub message: Option<String>,
}

/// A way to carry out breakpoints that a debugger offers.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mode {
    pub mode: String,
    pub label: String,
    pub applies_to: Vec<String>,
}

// Only the debugger owns binding status. Session snapshots retain the VS Code
// identity and expressions, never a previous adapter's verification result.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FunctionBreakpoint {
    pub id: String,
    pub function_name: String,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing)]
    pub verified: Option<bool>,
    #[serde(skip_serializing)]
    pub message: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum AccessType {
    Read,
    Write,
    ReadWrite,
}

// Data IDs are opaque and only valid for the debugger that issued them.
// The adapter must explicitly opt a breakpoint into workspace recovery.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DataBreakpoint {
    pub id: String,
    pub debug_type: String,
    pub data_id: String,
    pub label: String,
    /// A part of the memory instead of a variable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    pub can_persist: bool,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_type: Option<AccessType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    #[serde(skip_serializing)]
    pub verified: Option<bool>,
    #[serde(skip_serializing)]
    pub message: Option<String>,
}

// Persist explicit choices, never adapter defaults, descriptions or binding IDs.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExceptionSetting {
    pub debug_type: String,
    pub filter: String,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExceptionFilter {
    pub filter: String,
    pub label: String,
    pub description: Option<String>,
    pub condition_description: Option<String>,
    pub supports_condition: bool,
    pub enabled: bool,
    pub condition: Option<String>,
    pub mode: Option<String>,
    pub verified: Option<bool>,
    pub message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExceptionInfo {
    pub exception_id: Option<String>,
    pub description: Option<String>,
    pub break_mode: Option<String>,
    pub details: Vec<ExceptionDetail>,
    pub error: Option<String>,
    pub truncated: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExceptionDetail {
    pub depth: u8,
    pub type_name: Option<String>,
    pub full_type_name: Option<String>,
    pub message: Option<String>,
    pub evaluate_name: Option<String>,
    pub stack_trace: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub menu: Option<usize>,
    #[serde(default)]
    pub can_restart: bool,
    /// The commands for the next frame pass it.
    #[serde(default)]
    pub skip: bool,
    /// The debugger says that it does not matter.
    #[serde(default)]
    pub quiet: bool,
    /// It is a line between frames.
    #[serde(default)]
    pub label: bool,
    pub uri: Option<String>,
    pub source_name: Option<String>,
    /// What the debugger calls its source, and where that comes from.
    pub place: Option<String>,
    pub origin: Option<String>,
    #[serde(default)]
    pub has_column: bool,
    pub id: i64,
    pub name: String,
    pub path: Option<PathBuf>,
    pub line: usize,
    pub column: usize,
    /// Where the program is in the memory, in the words of the debugger.
    #[serde(default)]
    pub instruction: Option<String>,
}

/// An instruction of the program. The address is what the debugger wrote.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instruction {
    /// How many instructions it is away from the one that was asked for.
    pub step: i64,
    pub address: String,
    pub bytes: Option<String>,
    pub text: String,
    pub path: Option<PathBuf>,
    pub uri: Option<String>,
    pub line: Option<usize>,
    pub end_line: Option<usize>,
}

/// A breakpoint at one instruction. It is gone with the window.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct InstructionBreakpoint {
    pub id: String,
    pub address: String,
    pub enabled: bool,
    pub mode: Option<String>,
    pub verified: Option<bool>,
    pub message: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Variable {
    /// The numbers of its menus in Variables and in Watch.
    pub menu: Option<usize>,
    #[serde(rename = "watchMenu")]
    pub watch_menu: Option<usize>,
    pub name: String,
    pub value: String,
    pub reference: i64,
    /// Picker handle for an ordinary variable with visualizer contributions.
    pub visualizer: Option<i64>,
    /// Tree node handle. These rows belong to a provider, not the adapter.
    pub visualization: Option<i64>,
    #[serde(default)]
    pub editable: bool,
    #[serde(default)]
    pub failed: bool,
    #[serde(default)]
    pub evaluated: bool,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// The expression that names it in the program.
    #[serde(rename = "evaluateName")]
    pub evaluate_name: Option<String>,
    /// The debugger finds the value only when the user asks for it.
    #[serde(default)]
    pub lazy: bool,
    /// Where its bytes are, in the words of the debugger.
    pub memory: Option<String>,
    /// It was another one when the program stopped before.
    #[serde(default)]
    pub changed: bool,
    /// The debugger or the language has made it, and not the program.
    #[serde(default)]
    pub quiet: bool,
    /// The number of its place in the program, such as the lines of a function.
    pub location: Option<i64>,
    /// Its escape sequences are colors and other styles.
    #[serde(default)]
    pub styled: bool,
    /// The value with its escape sequences. `value` has none of them.
    #[serde(skip)]
    pub raw: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    #[default]
    Idle,
    Starting,
    Running,
    Paused,
}

#[derive(Debug, Deserialize)]
pub struct Thread {
    /// The number of its menu in `debug/callstack/context`.
    pub menu: Option<usize>,
    pub id: i64,
    pub name: String,
    pub paused: bool,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Session {
    pub menu: Option<usize>,
    /// It has one thread, so its row has what a thread has.
    #[serde(default)]
    pub single: bool,
    /// This thread can step out.
    #[serde(default)]
    pub deep: bool,
    #[serde(default)]
    pub compact: bool,
    #[serde(default, rename = "noDebug")]
    pub no_debug: bool,
    #[serde(default, rename = "suppressDebugToolbar")]
    pub suppress_toolbar: bool,
    #[serde(default, rename = "suppressDebugStatusbar")]
    pub suppress_statusbar: bool,
    pub console: Option<String>,
    pub group: Option<String>,
    #[serde(rename = "groupName")]
    pub group_name: Option<String>,
    #[serde(default, rename = "stopAll")]
    pub stop_all: bool,
    pub parent: Option<String>,
    #[serde(default)]
    pub managed: bool,
    #[serde(default, rename = "loadedSources")]
    pub loaded_sources: bool,
    /// The program ran before the debugger came.
    #[serde(default)]
    pub attached: bool,
    /// The program can go on without the debugger.
    #[serde(default)]
    pub detaches: bool,
    /// The program can stay paused without the debugger.
    #[serde(default)]
    pub suspends: bool,
    /// Breakpoints can have conditions.
    #[serde(default)]
    pub conditions: bool,
    pub id: String,
    pub name: String,
    pub status: Status,
    pub reason: Option<String>,
    pub unverified: Option<Unverified>,
}

/// What a debugger always says about breakpoints that it could not set, in
/// files of its languages.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Unverified {
    pub languages: Vec<String>,
    pub text: String,
}

#[derive(Default, Debug, Deserialize)]
pub struct ConsoleItem {
    pub label: String,
    pub detail: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub insert: String,
    pub start: usize,
    pub end: usize,
    pub anchor: usize,
    pub head: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    Start,
    StartCollapsed,
    End,
}

/// Text for the console.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Output {
    pub text: String,
    /// Where the program wrote it to, or nothing for a message of the debugger.
    pub stream: Option<String>,
    pub group: Option<Group>,
    /// The user typed this.
    pub input: bool,
    /// What the user typed to get this.
    pub expression: Option<String>,
    /// This is a value of the program and not text that it wrote.
    pub value: bool,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// The number of the values inside of it.
    pub reference: i64,
    /// The debugger has no answer.
    pub failed: bool,
    /// Its escape sequences are colors and other styles.
    pub styled: bool,
    /// The line of the program that wrote it.
    pub source: Option<Place>,
    /// The number of the place that the value names.
    pub location: Option<i64>,
}

/// A line of a file, or of a text that only the debugger has.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Place {
    pub name: String,
    pub path: Option<PathBuf>,
    pub uri: Option<String>,
    pub line: usize,
    pub column: usize,
}

/// A configuration or a compound that the user can start.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Launch {
    pub name: String,
    /// The debugger. Several programs together have none.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The folder of its launch.json, or `user` for the settings of the user.
    /// Without it, it is in the file of the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// What the folder is called, if there are several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

impl Launch {
    pub fn title(&self) -> String {
        match &self.scope {
            Some(scope) => format!("{} ({scope})", self.name),
            None => self.name.clone(),
        }
    }
}

/// A source that a program has loaded.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Script {
    pub id: String,
    pub path: String,
    /// The folders that a person knows, and the name.
    pub parts: Vec<String>,
    /// Smaller ones come first.
    pub rank: u32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ScriptSession {
    pub id: String,
    pub name: String,
    pub rows: Vec<Script>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Update {
    /// What Run and Debug offers to start.
    Launch {
        launch: Option<Launch>,
    },
    Scripts {
        sessions: Vec<ScriptSession>,
    },
    ShowHover,
    ClearHover,
    FocusConsole,
    RevealConsole,
    RevealDebugView,
    HideConsole,
    ShowExplorer,
    /// The program runs again, in the same session or in a new one.
    Restarted {
        from: String,
        to: String,
    },
    ToggleConsole,
    SelectConsole,
    NextConsole,
    PrevConsole,
    ClearConsole,
    CopyConsole,
    Console {
        session: String,
        context: String,
        triggers: Option<Vec<String>>,
    },
    ConsoleItems {
        context: String,
        id: u64,
        items: Vec<ConsoleItem>,
    },
    SourceRemoved {
        session: String,
        uri: String,
    },
    Sessions {
        selected: Option<String>,
        sessions: Vec<Session>,
    },
    Threads {
        session: String,
        revision: u64,
        selected: Option<i64>,
        #[serde(rename = "singleThread")]
        single_thread: bool,
        #[serde(default, rename = "stepBack")]
        step_back: bool,
        /// The debugger can end single threads.
        #[serde(default)]
        ends: bool,
        rows: Vec<Thread>,
    },
    Points {
        points: Vec<Breakpoint>,
        #[serde(default)]
        generated: Vec<GeneratedBreakpoint>,
        #[serde(default)]
        functions: Vec<FunctionBreakpoint>,
        #[serde(default)]
        data: Vec<DataBreakpoint>,
        #[serde(default)]
        instructions: Vec<InstructionBreakpoint>,
        /// Whether any breakpoint stops the program.
        #[serde(default = "yes")]
        activated: bool,
    },
    /// The languages whose files can have breakpoints.
    Languages {
        languages: Vec<String>,
        /// The languages that a debugger can run, if one is on.
        debuggers: Option<Vec<String>>,
    },
    /// The columns of a line where the debugger can stop.
    Locations {
        session: String,
        path: PathBuf,
        line: usize,
        columns: Vec<usize>,
    },
    Exceptions {
        session: String,
        revision: u64,
        filters: Vec<ExceptionFilter>,
        settings: Vec<ExceptionSetting>,
    },
    Modes {
        modes: Vec<Mode>,
    },
    DataSupport {
        supported: bool,
        #[serde(default)]
        bytes: bool,
    },
    ExceptionInfo {
        session: String,
        stop: u64,
        /// More details follow.
        #[serde(default)]
        pending: bool,
        info: ExceptionInfo,
    },
    State {
        exception: Option<u64>,
        name: String,
        status: Status,
        reason: Option<String>,
        /// The same for the user, such as "Paused on step".
        words: Option<String>,
    },
    FrameSupport {
        context: String,
        restart: bool,
        targets: bool,
        #[serde(default)]
        jump: bool,
        #[serde(default)]
        disassembly: bool,
        /// The debugger can read memory.
        #[serde(default)]
        memory: bool,
        /// The debugger can write memory.
        #[serde(default)]
        writes: bool,
        /// The debugger can change variables, and what an expression names.
        #[serde(default)]
        sets: bool,
        #[serde(default, rename = "setsExpressions")]
        sets_expressions: bool,
    },
    Instructions {
        id: u64,
        reference: String,
        /// The address of the reference.
        base: Option<String>,
        items: Vec<Instruction>,
        message: Option<String>,
    },
    Memory {
        id: u64,
        offset: i64,
        address: Option<String>,
        /// Bytes as Base64.
        #[serde(default)]
        data: String,
        #[serde(default)]
        unreadable: i64,
        message: Option<String>,
    },
    MemoryChanged {
        reference: String,
        offset: i64,
        count: i64,
    },
    Stack {
        frames: Vec<Frame>,
        #[serde(default)]
        more: bool,
        #[serde(default)]
        reveal: bool,
        /// The program just stopped. The user did not choose this frame.
        #[serde(default)]
        stopped: bool,
        /// Only the values are new.
        #[serde(default)]
        quiet: bool,
        /// The user looks at instructions, not at lines.
        #[serde(default, rename = "byInstruction")]
        by_instruction: bool,
        selected: i64,
        context: String,
    },
    Watch {
        context: String,
        item: Variable,
    },
    Variables {
        parent: i64,
        items: Vec<Variable>,
    },
    AddWatch {
        expression: String,
    },
    /// The user wants to see this place.
    Place {
        place: Place,
    },
    Copy {
        text: String,
    },
    Output {
        session: String,
        console: String,
        #[serde(flatten)]
        output: Output,
    },
    /// The values inside of a line of the console.
    ConsoleValues {
        console: String,
        line: u64,
        parent: i64,
        items: Vec<Variable>,
    },
}
