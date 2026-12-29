pub(super) mod beside;
mod cells;
mod change;
mod commands;
mod cursor;
mod data;
pub(crate) mod disassembly;
pub(crate) mod edit;
pub(crate) mod exception_box;
mod exceptions;
mod find;
mod follow;
mod frames;
mod functions;
mod inline;
mod launcher;
pub(crate) mod links;
pub(crate) mod list;
pub(crate) mod memory;
pub(crate) mod memory_range;
mod modes;
mod points;
mod presentation;
pub(super) use presentation::Toolbar;
pub(crate) mod scripts;
mod selection;
mod session;
mod spoken;
pub(crate) mod stack;
pub(super) mod there;
pub(crate) mod tree;
mod value_commands;
pub(crate) mod values;
mod watch;
pub(super) mod welcome;
use super::*;
use change::Change;
pub(super) use commands::{handles, hidden};
pub(crate) use commands::{in_editor, keys};
pub(super) use data::{DataEdit, DataField};
pub(super) use edit::BreakpointEdit;
use edit::generated_menu;
pub(super) use frames::Part as FramePart;
pub(super) use functions::{FunctionEdit, FunctionField, function_menu};
use gpui::{App, AssetSource, MouseButton, MouseDownEvent, rgb};
use gpui_kit::component::input::{LineDecoration, LineDecorationProvider, RopeExt};
use host::debug::{
    Breakpoint, DataBreakpoint, Frame, FunctionBreakpoint, GeneratedBreakpoint, SourceBinding,
    Status, Update, Variable,
};
pub(super) use launcher::INSTALL as INSTALL_DEBUGGERS;
pub(super) use list::step;
pub(super) use points::{Tone, glyph};
pub(super) use session::StackCommand;
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
};
pub(super) use value_commands::{HOVER, VARIABLES, WATCH};
use view_locations::Inner;
pub(super) use watch::DebugInput;

// GPUI's editor draws gutter icons by asset path.
pub(crate) struct EditorAssets;
impl AssetSource for EditorAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let icon = match path {
            "debug/breakpoint.svg" => icons::CIRCLE_FILLED,
            "debug/conditional.svg" => points::CONDITIONAL,
            "debug/logpoint.svg" => points::LOG,
            "debug/outline.svg" => points::OUTLINE,
            _ => return gpui_kit::assets::Assets.load(path),
        };
        Ok(Some(Cow::Borrowed(icon)))
    }
    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

#[derive(Default)]
pub(super) struct Debugger {
    /// The line with the faint icon for a new breakpoint.
    #[cfg(feature = "smoke")]
    pub hint: Option<(gpui::EntityId, usize)>,
    pub status: Status,
    pub sessions: Vec<host::debug::Session>,
    pub last_launch: Option<String>,
    /// What the user started or chose last.
    pub launch: Option<host::debug::Launch>,
    /// The choice, or another one, is in the files now.
    pub can_launch: bool,
    pub scripts: scripts::Scripts,
    /// The host sends the loaded scripts.
    watches_scripts: bool,
    pub toolbar_position: Option<(f32, f32)>,
    pub session_id: Option<String>,
    pub threads: Vec<host::debug::Thread>,
    pub thread_id: Option<i64>,
    /// The thread whose frames the user has hidden.
    pub closed_thread: Option<i64>,
    pub thread_revision: u64,
    pub single_thread: bool,
    pub supports_step_back: bool,
    pub collapsed: [bool; 7],
    exception_stop: Option<u64>,
    pub exception_info: Option<host::debug::ExceptionInfo>,
    /// The debugger still looks for the details.
    exception_pending: bool,
    pub exception_box: Option<exception_box::ExceptionBox>,
    pub widget: Option<edit::Widget>,
    pub watches: Vec<Variable>,
    pub context: Option<String>,
    pub name: String,
    pub reason: Option<String>,
    /// Why the program stopped, for the user.
    pub words: Option<String>,
    pub points: Vec<Breakpoint>,
    /// The cells of notebooks with breakpoints or frames.
    cells: HashMap<PathBuf, cells::Spot>,
    /// All breakpoints are off, without a change to each of them.
    pub is_inactive: bool,
    /// Languages with a debugger, once the extensions are there.
    pub languages: Option<Vec<String>>,
    /// The languages that debuggers can run. None is on without any.
    pub debuggers: Option<Vec<String>>,
    pub places: inline::Places,
    pub list: list::List<list::Row>,
    /// Breakpoints have a row for their file above them.
    pub is_tree: bool,
    closed_files: HashSet<PathBuf>,
    texts: tree::Texts,
    pub known: std::cell::RefCell<there::Known>,
    pub values: values::Tree,
    pub watch: values::Tree,
    pub hover: values::Tree,
    pub hover_scroll: gpui::ScrollHandle,
    /// The number of the value that the hover is about.
    hovered: Option<i64>,
    /// The links in the texts of values, since the last step.
    value_links: std::cell::RefCell<HashMap<String, Rc<links::Links>>>,
    /// When the values got new, and how often.
    pub renewed: (Option<std::time::Instant>, u64),
    /// The list of values that a command without a target means.
    pub last_pane: values::Pane,
    pub stack: list::List<stack::StackRow>,
    /// Values that the debugger was asked for since the last step.
    asked: HashSet<i64>,
    pub generated: Vec<GeneratedBreakpoint>,
    pub functions: Vec<FunctionBreakpoint>,
    pub data: Vec<DataBreakpoint>,
    pub supports_data: bool,
    /// Breakpoints can be for any part of the memory.
    pub supports_bytes: bool,
    pub instructions: Vec<host::debug::InstructionBreakpoint>,
    pub disassembly: disassembly::Disassembly,
    pub supports_disassembly: bool,
    pub memory: memory::Memory,
    pub supports_memory: bool,
    pub supports_writes: bool,
    /// Whether variables can change, and what an expression names.
    pub supports_setting: [bool; 2],
    /// The program stopped, and the bytes on the screen are from before that.
    has_old_memory: bool,
    pub exceptions: Vec<host::debug::ExceptionFilter>,
    pub exception_settings: Vec<host::debug::ExceptionSetting>,
    /// The program that has these filters. It can be over.
    exception_owner: String,
    exception_revision: u64,
    pub modes: Vec<host::debug::Mode>,
    pub frames: Vec<Frame>,
    pub more_frames: bool,
    /// Frames that do not matter, but the user wants to see them.
    shown_frames: HashSet<i64>,
    pub scroll: gpui::ScrollHandle,
    /// Those of lists that someone moved to another place.
    pub scrolls: [gpui::ScrollHandle; 4],
    pub supports_restart: bool,
    pub supports_targets: bool,
    pub ends_threads: bool,
    pub supports_jump: bool,
    pub selected: Option<i64>,
    pub variables: BTreeMap<i64, Vec<Variable>>,
}

// An open native menu can outlive the selected thread or pause.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct RestartFrame {
    id: i64,
    context: String,
}

/// Marks for lines, and whether there is a column for icons.
struct Markers(Vec<LineDecoration>, bool);
impl LineDecorationProvider for Markers {
    fn has_gutter_icons(&self) -> bool {
        self.1
    }
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        self.0
            .iter()
            .filter(|mark| rows.contains(&mark.row()))
            .cloned()
            .collect()
    }
}

impl Debugger {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            list: list::List::new(cx),
            values: values::Tree::new(cx),
            watch: values::Tree::new(cx),
            hover: values::Tree::new(cx),
            stack: list::List::new(cx),
            scripts: scripts::Scripts::new(cx),
            collapsed: std::array::from_fn(|section| section == scripts::SECTION),
            ..Self::default()
        }
    }

    // Visualizations use negative references. Replacing one row or closing
    // its parent must also release any expanded descendants of that tree.
    pub(super) fn replace_variables(&mut self, parent: i64, items: Option<Vec<Variable>>) -> bool {
        let previous = self.variables.remove(&parent);
        if let Some(previous) = &previous {
            for item in previous {
                if item.reference < 0
                    && !items.as_ref().is_some_and(|items| {
                        items.iter().any(|other| other.reference == item.reference)
                    })
                {
                    self.replace_variables(item.reference, None);
                }
            }
        }
        if let Some(items) = items {
            self.variables.insert(parent, items);
        }
        previous.is_some()
    }

    // The F5 binding continues a paused frame.
    fn route<'a>(&self, action: &'a str) -> Option<&'a str> {
        match (action, &self.status) {
            ("start", Status::Idle) => Some("start"),
            ("start" | "continue", Status::Paused) => Some("continue"),
            ("start" | "continue", _) => None,
            _ => Some(action),
        }
    }

    pub(super) fn show_stop_group(&self) -> bool {
        let Some(group) = self
            .sessions
            .iter()
            .find(|s| Some(&s.id) == self.session_id.as_ref() && !s.managed)
            .and_then(|s| s.group.as_ref())
        else {
            return false;
        };
        let members = self
            .sessions
            .iter()
            .filter(|s| s.group.as_ref() == Some(group))
            .count();
        members > 1 && members < self.sessions.len()
    }

    pub(super) fn can_reverse(&self) -> bool {
        self.supports_step_back
            && self.status == Status::Paused
            && self.session_id.is_some()
            && self
                .threads
                .iter()
                .any(|t| t.paused && Some(t.id) == self.thread_id)
    }

    pub(super) fn restart_target(&self, frame: &Frame) -> Option<RestartFrame> {
        if self.status != Status::Paused || !self.supports_restart || !frame.can_restart {
            return None;
        }
        Some(RestartFrame {
            id: frame.id,
            context: self.context.clone()?,
        })
    }

    fn active_frame(&self) -> Option<&Frame> {
        self.frames
            .iter()
            .find(|frame| Some(frame.id) == self.selected)
    }

    pub(super) fn local_frame_context(&self, path: &Path) -> Option<&str> {
        let frame = self.active_frame()?;
        if self.status != Status::Paused
            || frame.uri.is_some()
            || frame.path.as_deref() != Some(path)
        {
            return None;
        }
        self.context.as_deref()
    }

    pub(super) fn accepts_source(&self, session: &str, context: Option<&str>, uri: &str) -> bool {
        self.sessions.iter().any(|s| s.id == session)
            && context.is_none_or(|token| {
                self.session_id.as_deref() == Some(session)
                    && self.context.as_deref() == Some(token)
                    && self
                        .active_frame()
                        .is_some_and(|frame| frame.uri.as_deref() == Some(uri))
            })
    }

    /// The line where the program waits, or where a call of it comes from.
    fn instruction(&self, frame: &Frame, cx: &App) -> LineDecoration {
        let top = (self.frames.first()).is_some_and(|first| first.id == frame.id);
        let (back, icon) = match top {
            true => (
                theme::ink(
                    cx,
                    "editor.stackFrameHighlightBackground",
                    0xffff0033,
                    0xffff6673,
                ),
                theme::tint(
                    cx,
                    "debugIcon.breakpointCurrentStackframeForeground",
                    0xffcc00,
                    0xbe8700,
                ),
            ),
            false => (
                theme::ink(
                    cx,
                    "editor.focusedStackFrameHighlightBackground",
                    0x7abd7a4d,
                    0xcee7ce73,
                ),
                theme::tint(
                    cx,
                    "debugIcon.breakpointStackframeForeground",
                    0x89d185,
                    0x89d185,
                ),
            ),
        };
        LineDecoration::new(frame.line.saturating_sub(1))
            .with_background(gpui::rgba(back).into())
            .with_gutter_icon("icons/arrow-right.svg", rgb(icon).into())
    }

    pub(super) fn source_markers(
        &self,
        uri: &str,
        icons: bool,
        cx: &App,
    ) -> Rc<dyn LineDecorationProvider> {
        let mut marks = self
            .generated
            .iter()
            .filter(|point| point.uri == uri && self.session_id.as_ref() == Some(&point.session))
            .map(|point| {
                let tone = point.binding.tone(self.is_inactive);
                point.binding.decoration(rgb(tone.color(cx)).into())
            })
            .collect::<Vec<_>>();
        if let Some(frame) = self
            .active_frame()
            .filter(|frame| frame.uri.as_deref() == Some(uri))
        {
            marks.push(self.instruction(frame, cx));
        }
        Rc::new(Markers(marks, icons))
    }

    /// The lines of a file with an icon beside them, counted from 0.
    pub(super) fn marked_rows(&self, path: &Path) -> Vec<usize> {
        let points = self.points.iter().filter(|point| point.path == path);
        let stop = self
            .active_frame()
            .filter(|frame| frame.path.as_deref() == Some(path));
        let lines = points
            .map(|point| point.line)
            .chain(stop.map(|frame| frame.line));
        lines.map(|line| line.saturating_sub(1)).collect()
    }

    pub(super) fn markers(
        &self,
        path: Option<&Path>,
        icons: bool,
        cx: &App,
    ) -> Rc<dyn LineDecorationProvider> {
        let mut marks = vec![];
        if let Some(path) = path {
            let mut last = 0;
            for point in &self.points {
                // One line has one icon, also with several breakpoints.
                if point.path == path && last != point.line {
                    last = point.line;
                    marks.push(point.decoration(self.is_inactive, cx));
                }
            }
            if let Some(frame) = self.active_frame()
                && frame.path.as_deref() == Some(path)
            {
                marks.push(self.instruction(frame, cx));
            }
        }
        Rc::new(Markers(marks, icons))
    }

    fn clear_stack(&mut self) {
        self.exception_stop = None;
        self.exception_info = None;
        self.exception_box = None;
        self.frames.clear();
        self.shown_frames.clear();
        self.more_frames = false;
        self.supports_restart = false;
        self.supports_targets = false;
        self.supports_jump = false;
        self.supports_disassembly = false;
        self.supports_memory = false;
        self.supports_writes = false;
        self.supports_setting = [false; 2];
        self.clear_values();
        self.selected = None;
    }

    fn clear_threads(&mut self) {
        self.threads.clear();
        self.thread_id = None;
        self.closed_thread = None;
        self.thread_revision = 0;
        self.single_thread = false;
        self.supports_step_back = false;
        self.ends_threads = false;
    }

    pub(super) fn reset(&mut self) {
        self.clear_threads();
        self.status = Status::Idle;
        self.sessions.clear();
        self.generated.clear();
        self.session_id = None;
        self.supports_data = false;
        self.supports_bytes = false;
        self.exceptions.clear();
        self.disassembly.forget();
        self.memory.forget();
        for point in &mut self.instructions {
            point.verified = None;
            point.message = None;
        }
        self.data.retain(|bp| bp.can_persist);
        for point in &mut self.data {
            point.verified = None;
            point.message = None;
        }
        self.clear_stack();
        self.forget_open_values();
        for point in &mut self.functions {
            point.verified = None;
            point.message = None;
        }
        for point in &mut self.points {
            point.unbind();
        }
        self.sort_points();
        self.places.forget();
    }
}

impl Workbench {
    pub(super) fn variable_action(&self, action: &str, id: i64) {
        self.send(json!({
            "type": "debug", "action": action, "id": id,
            "sessionId": self.debug.session_id, "context": self.debug.context,
        }));
    }

    pub(super) fn handle_debug(
        &mut self,
        event: Update,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            Update::RevealDebugView => return self.show_side(Sidebar::Debug, window, cx),
            Update::ShowHover => return self.debug_action("showHover", window, cx),
            Update::ClearHover => return self.clear_debug_hover(cx),
            Update::HideConsole => {
                if self.tab_open(Bottom::Debug) {
                    // A different launch may already have an approval open.
                    self.lower_tab(Bottom::Debug);
                    if self.picker.is_none() && window.focused(cx).is_none() {
                        self.focus_editor(window, cx);
                    }
                    cx.notify();
                }
                return;
            }
            Update::ShowExplorer => return self.explore_after_debugging(window, cx),
            Update::Restarted { from, to } => {
                self.repl.restart(&from, &to);
                cx.notify();
                return;
            }
            Update::RevealConsole => {
                self.raise_tab(Bottom::Debug);
                cx.notify();
                return;
            }
            Update::FocusConsole => return self.debug_action("console", window, cx),
            Update::ToggleConsole => return self.debug_action("toggleConsole", window, cx),
            Update::ClearConsole => return self.debug_action("clearConsole", window, cx),
            Update::CopyConsole => return self.debug_action("copyConsole", window, cx),
            Update::SelectConsole => return self.debug_action("selectConsole", window, cx),
            Update::NextConsole => return self.debug_action("nextConsole", window, cx),
            Update::PrevConsole => return self.debug_action("prevConsole", window, cx),
            Update::Console {
                session,
                context,
                triggers,
            } => {
                if self.debug.session_id.as_ref() == Some(&session) {
                    self.repl.configure(Some(context), triggers);
                    self.restore_console_focus(window, cx);
                }
                return;
            }
            Update::ConsoleItems { context, id, items } => {
                let recalls = self.settings.get("debug.console.historySuggestions", "") != false;
                self.repl.receive(id, context, items, recalls, cx);
                return;
            }
            Update::Sessions { selected, sessions } => {
                if let Some(current) = sessions.iter().find(|s| selected.as_ref() == Some(&s.id)) {
                    self.debug.name.clone_from(&current.name);
                }
                let changed = self.debug.session_id != selected;
                self.repl
                    .sync(&sessions, selected.as_deref(), changed, window, cx);
                self.say_sessions(&sessions, cx);
                self.debug.sessions = sessions;
                if changed {
                    self.clear_debug_hover(cx);
                    self.debug.clear_threads();
                    self.debug.clear_stack();
                    self.debug.supports_data = false;
                    self.debug.supports_bytes = false;
                    self.debug.exceptions.clear();
                    // The end of a program leaves them there to read.
                    if selected.is_some() {
                        self.debug.disassembly.clear();
                        self.debug.memory.close();
                    }
                }
                self.debug.session_id = selected;
                if changed {
                    self.debug
                        .generated
                        .retain(|p| Some(&p.session) == self.debug.session_id.as_ref());
                    self.sync_debug_markers(cx);
                }
                let expired = self.ended_sources();
                if !expired.is_empty() {
                    self.close_tabs(&expired, true, window, cx);
                }
                return;
            }
            Update::Threads {
                session,
                revision,
                selected,
                single_thread,
                step_back,
                ends,
                rows,
            } => {
                if self.debug.session_id.as_ref() == Some(&session)
                    && self.debug.thread_revision < revision
                {
                    self.debug.threads = rows;
                    self.debug.thread_id = selected;
                    self.debug.thread_revision = revision;
                    self.debug.single_thread = single_thread;
                    self.debug.supports_step_back = step_back;
                    self.debug.ends_threads = ends;
                }
                return;
            }
            Update::SourceRemoved { session, uri } => {
                if let Some(tab) = self.tabs.iter().find(|tab| {
                    matches!(tab, Tab::Virtual(doc)
                    if doc.uri == uri && doc.debug_session.as_ref() == Some(&session))
                }) {
                    self.close_tabs(&[tab.tab_id()], true, window, cx);
                }
                return;
            }
            Update::Exceptions {
                session,
                revision,
                filters,
                settings,
            } => {
                if (self.debug.session_id.as_ref()).is_none_or(|id| *id == session) {
                    self.debug.exceptions = filters;
                    self.debug.exception_owner = session;
                    self.debug.exception_revision = revision;
                    self.debug.exception_settings = settings;
                }
                return;
            }
            Update::Modes { modes } => {
                self.debug.modes = modes;
                return;
            }
            Update::Launch { launch } => {
                self.debug.receive_launch(launch);
                return;
            }
            Update::Scripts { sessions } => {
                self.debug.scripts.receive(sessions);
                return;
            }
            Update::Languages {
                languages,
                debuggers,
            } => {
                self.debug.languages = Some(languages);
                self.debug.debuggers = debuggers;
            }
            Update::Locations {
                session,
                path,
                line,
                columns,
            } => self.debug.receive_places(&session, &path, line, columns),
            Update::DataSupport { supported, bytes } => {
                self.debug.supports_data = supported;
                self.debug.supports_bytes = bytes;
                return;
            }
            Update::Points {
                points,
                generated,
                functions,
                data,
                instructions,
                activated,
            } => {
                self.debug.data = data;
                self.debug.instructions = instructions;
                self.debug.is_inactive = !activated;
                self.debug.receive_points(points);
                self.debug.generated = generated;
                self.debug.functions = functions;
            }
            Update::ExceptionInfo {
                session,
                stop,
                pending,
                info,
            } => {
                if self.debug.session_id.as_ref() == Some(&session)
                    && self.debug.status == Status::Paused
                    && self.debug.exception_stop == Some(stop)
                {
                    self.debug.exception_info = Some(info);
                    self.debug.exception_pending = pending;
                    self.show_exception(cx);
                }
                return;
            }
            Update::State {
                exception,
                name,
                status,
                reason,
                words,
            } => {
                self.clear_debug_hover(cx);
                self.repl.configure(None, None);
                if status == Status::Idle {
                    self.debug.reset();
                } else {
                    self.debug.clear_stack();
                }
                if status != Status::Idle && !name.is_empty() {
                    self.debug.last_launch = Some(name.clone());
                }
                let breaks = status == Status::Paused && reason.as_deref() == Some("breakpoint");
                self.debug.exception_stop = exception;
                self.debug.status = status;
                self.debug.reason = reason;
                self.debug.words = words;
                if breaks {
                    self.signal(signals::Signal::DebugBreak, cx);
                }
                self.debug.name = name;
            }
            Update::FrameSupport {
                context,
                restart,
                targets,
                jump,
                disassembly,
                memory,
                writes,
                sets,
                sets_expressions,
            } => {
                if self.debug.context.as_ref() == Some(&context) {
                    self.debug.supports_disassembly = disassembly;
                    self.debug.supports_memory = memory;
                    self.debug.supports_writes = memory && writes;
                    self.debug.supports_setting = [sets, sets_expressions];
                    self.follow_frame(false, window, cx);
                    if std::mem::take(&mut self.debug.has_old_memory) {
                        self.refresh_memory();
                    }
                    self.debug.supports_restart = restart;
                    self.debug.supports_targets = targets;
                    self.debug.supports_jump = jump;
                }
                return;
            }
            Update::Instructions {
                id,
                reference,
                base,
                items,
                message,
            } => {
                let place = (id, reference.as_str(), base.as_deref());
                return self.receive_instructions(place, items, message, window, cx);
            }
            Update::Memory {
                id,
                offset,
                address,
                data,
                unreadable,
                message,
            } => {
                let place = (id, offset, address.as_deref());
                return self.receive_memory(place, &data, unreadable, message, cx);
            }
            Update::MemoryChanged {
                reference,
                offset,
                count,
            } => return self.memory_changed(&reference, offset, count),
            Update::Stack {
                frames,
                more,
                reveal,
                stopped,
                quiet,
                by_instruction,
                selected,
                context,
            } => {
                self.clear_debug_hover(cx);
                // The place is the same, and the console goes on with it.
                if !quiet {
                    self.preserve_console_focus(window, cx);
                    self.repl.configure(None, None);
                }
                if stopped {
                    self.raise_at_stop(window, cx);
                }
                self.debug.has_old_memory |= stopped;
                let frame = frames.iter().find(|frame| frame.id == selected);
                let has_instruction = frame.is_some_and(|frame| frame.instruction.is_some());
                let stays = has_instruction && self.in_disassembly();
                if has_instruction && by_instruction && !stays && self.stop_takes_focus() {
                    self.show_tool(developer::tool::Kind::Disassembly, window, cx);
                } else if let Some(frame) = frame
                    && !quiet
                    && !stays
                    && frame.uri.is_none()
                    && let Some(path) = &frame.path
                    && (path.is_absolute() || crate::remote::is(path) || texts::is_cell(path))
                {
                    let pos = Pos {
                        line: frame.line.saturating_sub(1),
                        character: frame.column.saturating_sub(1),
                    };
                    // Stepping stays in the group that shows the file.
                    let placement = host::Placement {
                        preview: Some(false),
                        preserve_focus: stopped && !self.stop_takes_focus(),
                        reveal: true,
                        ..Default::default()
                    };
                    self.open_file_as(path, Some(pos), false, placement, window, cx);
                }
                self.debug.stack.chosen = Some(stack::StackRow::Frame(selected));
                self.debug.closed_thread = None;
                if reveal {
                    self.unfold(Inner::CallStack);
                    self.debug.stack.reveal.set(true);
                }
                self.debug.frames = frames;
                self.debug.more_frames = more;
                self.debug.selected = Some(selected);
                self.debug.clear_values();
                self.debug.context = Some(context);
                self.learn_cells();
                self.pause_cells();
                if stopped {
                    self.say_stop(cx);
                }
                self.show_exception(cx);
                self.refresh_watches();
            }
            Update::Watch { context, item } => {
                let item = item.settle();
                if self.debug.context.as_ref() == Some(&context) {
                    self.watched(&item, cx);
                }
                self.debug.accept_watch(context, item);
                return self.reopen_values();
            }
            Update::Variables { parent, items } => {
                self.debug.receive_variables(parent, items);
                return self.reopen_values();
            }
            Update::AddWatch { expression } => return self.watch_text(&expression, window, cx),
            Update::Place { place } => return self.open_console_place(&place, window, cx),
            Update::Copy { text } => return self.copy_text(text, cx),
            Update::Output {
                session,
                console,
                output,
            } => {
                if output.expression.is_some() {
                    self.announce(output.text.trim_end(), cx);
                }
                let limits = self.settings.console_limits();
                self.repl.append(&session, &console, &output, limits);
                return;
            }
            Update::ConsoleValues {
                console,
                line,
                parent,
                items,
            } => return self.repl.receive_values(&console, line, parent, items),
        }
        self.sync_debug_markers(cx);
    }

    pub(super) fn gutter_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self.tabs.get(self.active).and_then(Tab::source_editor)
            && let Some(line) = beside::pressed(editor.read(cx), event)
        {
            self.press_line(line, event, window, cx);
        }
    }

    /// A press beside a line of the active editor.
    fn press_line(
        &mut self,
        (row, is_number): (usize, bool),
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self.tabs.get(self.active).and_then(Tab::source_editor) {
            let tests = match event.button {
                MouseButton::Right => None,
                _ => self.tests_take(editor, row, cx),
            };
            if is_number {
                self.select_for_menu(row, cx);
            }
            // They take the click themselves if they are here.
            let done = match tests {
                Some(here) => !here || event.button == MouseButton::Middle,
                None => self.gutter_point(row + 1, event, window, cx),
            };
            if !done {
                return;
            }
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    pub(super) fn restart_debug_frame(
        &mut self,
        target: &RestartFrame,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.require_trust_in_folder(cx)
            && self.debug.supports_restart
            && self.debug.context.as_ref() == Some(&target.context)
            && self
                .debug
                .frames
                .iter()
                .any(|f| f.id == target.id && f.can_restart)
        {
            self.send(
                json!({"type":"debug","action":"restartFrame","id":target.id,
                "context":target.context,"sessionId":self.debug.session_id}),
            );
        }
    }

    pub(super) fn select_debug_frame(&self, id: i64) {
        self.send(
            json!({"type":"debug","action":"frame","id":id,"sessionId":self.debug.session_id,"context":self.debug.context}),
        );
    }

    pub(super) fn debug_thread_action(&self, action: &str, id: i64, revision: u64) {
        if self.debug.thread_revision == revision {
            self.send(json!({"type":"debug","action":action,"id":id,"revision":revision,"sessionId":self.debug.session_id}));
        }
    }

    pub(super) fn focus_debug_session(&self, id: &str) {
        self.send(json!({"type":"debug","action":"focus","id":id}));
    }

    pub(super) fn debug_action(
        &mut self,
        action: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            "view" => self.show_side(Sidebar::Debug, window, cx),
            "showHover" => {
                if self.debug.context.is_some() {
                    self.show_hover(&Value::Null, false, cx);
                } else {
                    self.message(
                        "info",
                        "Pause the debugger and select a stack frame first.",
                        cx,
                    );
                }
            }
            "functionAdd" => self.edit_function(&FunctionEdit::add(), window, cx),
            "watchAdd" => self.edit_watch(None, window, cx),
            "watchRefresh" => self.refresh_watches(),
            "watchClear" => {
                self.debug.watches.clear();
                self.debug.watch.list.chosen = None;
                cx.notify();
            }
            "installAdditionalDebuggers" => self.find_debuggers(None, window, cx),
            "toggleConsole" if self.tab_open(Bottom::Debug) => {
                self.lower_tab(Bottom::Debug);
                self.focus_editor(window, cx);
                cx.notify();
            }
            "console" | "toggleConsole" => self.show_bottom(Bottom::Debug, window, cx),
            "evaluate" | "clearConsole" | "copyConsole" | "selectConsole" | "nextConsole"
            | "prevConsole" => self.debug_console_command(action, window, cx),
            "toggle" if self.toggle_selected_instruction(cx) => {}
            "toggle" | "condition" | "hitCondition" | "logMessage" => {
                if !self.editor_point(action, window, cx) {
                    self.message(
                        "info",
                        "Select a saved file or a source from the active debug session.",
                        cx,
                    );
                }
            }
            "start" | "run" | "restart" | "selectAndStart" if !self.can_start_there(cx) => {}
            _ if !self.require_trust_in_folder(cx) => {}
            _ if self.host.is_none() => {
                self.show_side(Sidebar::Debug, window, cx);
                self.message(
                    "info",
                    "Load a trusted debugger extension to start debugging.",
                    cx,
                );
            }
            "selectAndStart" => self.browse_launches(None, window, cx),
            // The toolbar can have fewer sessions than the view.
            "selectToolbarSession" => self.send(
                json!({"type":"debug","action":"selectSession","isToolbar":true,"file":self.editor_file()}),
            ),
            "runToCursor" | "jumpToCursor" => {
                self.debug_cursor(action == "jumpToCursor", window, cx)
            }
            "restartFrame" => {
                if let Some(target) = self
                    .debug
                    .active_frame()
                    .and_then(|f| self.debug.restart_target(f))
                {
                    self.restart_debug_frame(&target, window, cx);
                } else {
                    self.message(
                        "info",
                        "Select a paused frame that supports restarting.",
                        cx,
                    );
                }
            }
            "callStackUp" | "callStackDown" | "callStackTop" | "callStackBottom"
            | "callStackMore" => {
                if let Some(context) = &self.debug.context {
                    self.send(
                        json!({"type":"debug","action":action,"sessionId":self.debug.session_id,
                        "context":context}),
                    );
                }
            }
            "stepBack" | "reverseContinue" => {
                if self.debug.can_reverse() {
                    self.send(
                        json!({"type":"debug","action":action,"sessionId":self.debug.session_id,
                        "threadId":self.debug.thread_id,"revision":self.debug.thread_revision,
                        "granularity":self.granularity(action)}),
                    );
                } else {
                    self.message(
                        "info",
                        "Select a paused thread in a debugger that supports stepping back.",
                        cx,
                    );
                }
            }
            "stepIntoTarget" => {
                if self.debug.supports_targets && self.debug.context.is_some() {
                    self.send(
                        json!({"type":"debug","action":action,"sessionId":self.debug.session_id,
                        "context":self.debug.context}),
                    );
                } else {
                    self.message(
                        "info",
                        "Select a paused frame in a debugger that supports step targets.",
                        cx,
                    );
                }
            }
            "terminateThread" => self.end_thread(cx),
            "disconnect" | "disconnectAndSuspend" if self.debug.session_id.is_none() => {
                self.message("info", "Start debugging to disconnect from a program.", cx);
            }
            "nextThread" => {
                let threads = &self.debug.threads;
                let start = threads
                    .iter()
                    .position(|thread| Some(thread.id) == self.debug.thread_id)
                    .map_or(0, |i| i + 1);
                if let Some(next) = threads[start..]
                    .iter()
                    .chain(&threads[..start])
                    .find(|t| t.paused)
                {
                    self.debug_thread_action("thread", next.id, self.debug.thread_revision);
                }
            }
            "nextSession" => {
                if let Some(id) = self.debug.next_session() {
                    self.focus_debug_session(id);
                }
            }
            _ => {
                let Some(action) = self.debug.route(action) else {
                    return;
                };
                let session_id = if matches!(
                    action,
                    "stopAll"
                        | "start"
                        | "run"
                        | "selectSession"
                        | "configure"
                        | "chooseLaunch"
                        | "addConfiguration"
                ) {
                    None
                } else {
                    self.debug.session_id.as_ref()
                };
                self.send(json!({"type":"debug","action":action,"sessionId":session_id,"threadId":self.debug.thread_id,"file":self.editor_file(),"name":self.debug.last_launch,"granularity":self.granularity(action)}));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_and_inline_values_are_scoped_to_the_paused_local_frame() {
        let path = Path::new("main.rs");
        let mut debug = Debugger {
            status: Status::Paused,
            context: Some("session:1".into()),
            frames: vec![
                serde_json::from_value(json!({
                    "id":0,"name":"main","path":path,"line":1,"column":1
                }))
                .unwrap(),
            ],
            selected: Some(0),
            ..Debugger::default()
        };
        assert_eq!(debug.local_frame_context(path), Some("session:1"));
        assert_eq!(debug.local_frame_context(Path::new("another.rs")), None);
        debug.frames[0].uri = Some("debug:main.rs".into());
        assert_eq!(debug.local_frame_context(path), None);
        debug.frames[0].uri = None;
        debug.status = Status::Running;
        assert_eq!(debug.local_frame_context(path), None);
    }

    #[test]
    fn f5_starts_or_continues_a_program() {
        let mut debug = Debugger::default();
        assert_eq!(debug.route("start"), Some("start"));
        assert_eq!(debug.route("continue"), None);
        for status in [Status::Starting, Status::Running] {
            debug.status = status;
            assert_eq!(debug.route("start"), None);
        }
        debug.status = Status::Paused;
        assert_eq!(debug.route("start"), Some("continue"));
        assert_eq!(debug.route("selectSession"), Some("selectSession"));
    }

    #[test]
    fn show_a_distinct_stop_group_control_only_for_a_subset_of_the_sessions() {
        let mut debug = Debugger {
            session_id: Some("a".into()),
            sessions: serde_json::from_value(json!([
                {"id":"a","name":"Front","group":"a","status":"running"},
                {"id":"b","name":"Back","group":"a","status":"paused"},
                {"id":"c","name":"Server","group":"c","status":"starting"}
            ]))
            .unwrap(),
            ..Debugger::default()
        };
        assert!(debug.show_stop_group());
        debug.session_id = Some("c".into());
        assert!(!debug.show_stop_group());
        debug.session_id = Some("b".into());
        debug.sessions.pop();
        assert!(!debug.show_stop_group());
    }

    #[test]
    fn reverse_requires_a_selected_stop_but_not_a_stack_frame() {
        let mut debug = Debugger {
            status: Status::Paused,
            session_id: Some("debug".into()),
            threads: vec![host::debug::Thread {
                id: 0,
                name: "Main".into(),
                paused: true,
                reason: None,
                menu: None,
            }],
            thread_id: Some(0),
            ..Debugger::default()
        };
        assert!(!debug.can_reverse());
        debug.supports_step_back = true;
        assert!(debug.can_reverse());
        debug.threads[0].paused = false;
        assert!(!debug.can_reverse());
        debug.threads[0].paused = true;
        debug.thread_id = Some(7);
        assert!(!debug.can_reverse());
        debug.clear_threads();
        assert!(!debug.supports_step_back);
        assert!(!debug.can_reverse());
    }
}
