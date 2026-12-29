//! Commands for the terminals of the panel and those in editors.
use super::{history, variables::Values, *};
use crate::terminal::{Command, Listed, sequence};
use gpui::{App, ClipboardItem};
use gpui_kit::component::RopeExt as _;
use std::rc::Rc;

pub(super) const PREFIX: &str = "workbench.action.terminal.";

/// The colors for icons, named as in `terminal.ansiRed`.
pub(super) const COLORS: [&str; 8] = [
    "Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White",
];

/// How far a key moves the border of a pane or of the panel, in letters.
const STEP: f32 = 4.;

pub(super) fn name(id: &str) -> Option<&str> {
    id.strip_prefix(PREFIX)
        .or((id == suggest::EXPLAIN).then_some(id))
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    name(id).is_some()
}

/// Commands that take an argument, or that only a key binding needs.
fn bound_only(name: &str) -> bool {
    let own = ["renameWithArg", "pastePwsh"];
    name.starts_with("focusAtIndex") || own.contains(&name) || suggest::only_open(name)
}

/// What the terminal gets from an editor.
enum Run {
    Text(String),
    File(PathBuf),
}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Name,
    Sequence,
    Command,
    Folder,
    Join,
    Icon,
    Color,
    Link,
    Columns,
    Rows,
    Signal,
    SignalName,
    Data,
    Session,
}

pub(super) struct Row {
    pub title: String,
    pub detail: String,
    /// The first row of a group has its name.
    pub group: Option<String>,
    pub text: String,
    pub other: Option<Id>,
}

/// A list or a question about one terminal.
pub(in crate::workbench) struct Menu {
    pub(super) id: Id,
    /// They get the same icon or color.
    pub(super) others: Vec<Id>,
    pub(super) kind: Kind,
    pub(super) rows: Vec<Row>,
    /// One for each row, if they are links.
    pub(super) links: Vec<Listed>,
    /// The line that was the first one in view before the list opened.
    pub(super) view: Option<u64>,
}

impl Menu {
    pub fn prompt(&self) -> &'static str {
        let mac = cfg!(target_os = "macos");
        match self.kind {
            Kind::Name => "Enter terminal name",
            Kind::Sequence => "Enter sequence to send (supports \\n, \\r, \\xAB)",
            Kind::Command if mac => "Select a command to run (hold Option-key to edit the command)",
            Kind::Command => "Select a command to run (hold Alt-key to edit the command)",
            Kind::Folder if mac => {
                "Select a directory to go to (hold Option-key to edit the command)"
            }
            Kind::Folder => "Select a directory to go to (hold Alt-key to edit the command)",
            Kind::Join => "",
            Kind::Icon => "Select an icon for the terminal",
            Kind::Color => "Select a color for the terminal",
            Kind::Link => "Select the link to open, type to filter all links",
            Kind::Columns => {
                "Set Fixed Dimensions: Enter a number of columns or leave empty for automatic width"
            }
            Kind::Rows => {
                "Set Fixed Dimensions: Enter a number of rows or leave empty for automatic height"
            }
            Kind::Signal => "Select signal to send to terminal process",
            Kind::SignalName => "Enter signal name (e.g., SIGTERM, SIGKILL)",
            Kind::Data => "Enter data (supports \\n, \\r, \\xAB)",
            Kind::Session => "Select a terminal to attach to",
        }
    }

    /// A text is asked for, and there is no list.
    pub fn is_input(&self) -> bool {
        self.note().is_some() || matches!(self.kind, Kind::Columns | Kind::Rows)
    }

    /// The text below the field.
    pub fn note(&self) -> Option<&'static str> {
        match self.kind {
            Kind::Sequence => Some("Enter sequence to send to the terminal"),
            Kind::Data => Some("Enter data to write directly to the terminal, bypassing the pty"),
            Kind::Name | Kind::SignalName => Some(self.prompt()),
            _ => None,
        }
    }

    /// The newest commands and links stay first while someone types.
    pub fn keeps_order(&self) -> bool {
        matches!(self.kind, Kind::Command | Kind::Folder | Kind::Link)
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (ix, row) in self.rows.iter().enumerate() {
            add(ix, &row.title, &row.detail);
        }
    }

    pub fn group(&self, ix: usize) -> Option<String> {
        self.rows.get(ix)?.group.clone()
    }

    /// The picture of a row and its color.
    pub fn picture(&self, ix: usize, cx: &App) -> (Option<&'static [u8]>, Option<u32>) {
        let Some(row) = self.rows.get(ix).filter(|row| !row.text.is_empty()) else {
            return (None, None);
        };
        match self.kind {
            Kind::Icon => (symbols::named(&row.text), None),
            Kind::Color => {
                let back = crate::theme::palette(cx).picker;
                let color = crate::theme::named_color(cx, &row.text, back);
                (Some(icons::CIRCLE_FILLED), color)
            }
            _ => (None, None),
        }
    }

    /// `edit` leaves the command in the prompt instead of running it.
    pub fn submit(
        mut self,
        item: Option<usize>,
        typed: &str,
        edit: bool,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        app.focus_again(w, cx);
        app.end_link_list(&self, cx);
        if matches!(self.kind, Kind::Session) {
            if let Some(id) = item.and_then(|ix| self.rows.get(ix)?.other) {
                app.attach_shell(id, w, cx);
            }
            return;
        }
        let Some(pane) = app.terminals.panes.get(&self.id) else {
            return;
        };
        let term = pane.terminal.clone();
        if matches!(self.kind, Kind::Link) {
            if let Some(ix) = item {
                let link = self.links.swap_remove(ix);
                app.open_link_target(self.id, link.target, w, cx);
            }
            return;
        }
        let row = item.map(|ix| self.rows.swap_remove(ix));
        match (self.kind, row) {
            (Kind::Name, _) => app.rename_terminal(self.id, typed, w, cx),
            (Kind::Sequence, _) if !typed.is_empty() => {
                app.send_sequence(&term, &sequence(typed), cx);
            }
            (
                Kind::Join,
                Some(Row {
                    other: Some(id), ..
                }),
            ) => {
                app.terminals.layout.join(id, self.id);
                app.show_bottom(Bottom::Terminal, w, cx);
            }
            (Kind::Icon | Kind::Color, Some(row)) => {
                let choice = Some(row.text).filter(|text| !text.is_empty());
                for id in [self.id].iter().chain(&self.others) {
                    let Some(pane) = app.terminals.panes.get_mut(id) else {
                        continue;
                    };
                    match self.kind {
                        Kind::Icon => pane.face.icon = choice.clone(),
                        _ => pane.face.color = choice.clone(),
                    }
                }
                cx.notify();
            }
            (Kind::Command | Kind::Folder, Some(row)) => {
                let folder = matches!(self.kind, Kind::Folder);
                term.update(cx, |term, cx| match folder {
                    true => term.enter_folder(&row.text, !edit, cx),
                    false => term.run_command(row.text, !edit, cx),
                });
                if edit {
                    w.focus(&term.focus_handle(cx), cx);
                }
            }
            (kind, row) => {
                app.answer_tool(self.id, kind, row.map(|row| row.text), typed, w, cx);
            }
        }
    }
}

/// One line that shows the breaks of a command, but no wide gaps.
fn one_line(text: &str) -> String {
    let mut out = String::new();
    let mut gap = String::new();
    for ch in text.replace("\r\n", "\n").replace('\n', "\u{23ce}").chars() {
        if ch.is_whitespace() {
            gap.push(ch);
            continue;
        }
        out.push_str(if gap.chars().count() > 2 {
            "\u{22ef}"
        } else {
            &gap
        });
        gap.clear();
        out.push(ch);
    }
    out
}

/// A folder below the one of the user begins with `~`.
fn near_home(folder: &str, home: Option<&Path>) -> String {
    let rest = home.and_then(|home| Path::new(folder).strip_prefix(home).ok());
    let separator = if folder.contains('\\') { '\\' } else { '/' };
    rest.map_or_else(
        || folder.to_owned(),
        |rest| format!("~{separator}{}", rest.display()),
    )
}

/// Shells of Windows do not always write a folder in the same way.
fn same_folder(one: &str, other: &str, windows: bool) -> bool {
    let plain = |text: &str| text.replace('\\', "/").to_lowercase();
    one == other || windows && plain(one) == plain(other)
}

/// The rows for commands: this session, earlier ones, then what the shell
/// keeps. Every command is in the list once.
fn command_rows(
    running: Option<String>,
    commands: &[Command],
    earlier: Vec<String>,
    file: Option<(String, Vec<String>)>,
    home: Option<&Path>,
) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    let mut seen = std::collections::HashSet::new();
    let mut add = |text: &str, detail: String, group: Option<&str>| -> bool {
        let text = text.trim();
        let new = !text.is_empty() && seen.insert(text.to_owned());
        if new {
            rows.push(Row {
                title: one_line(text),
                detail,
                group: group.map(str::to_owned),
                text: text.to_owned(),
                other: None,
            });
        }
        new
    };
    let mut group = Some("current session");
    if let Some(running) = running
        && add(&running, String::new(), group)
    {
        group = None;
    }
    for command in commands.iter().rev() {
        let folder = command.folder.as_deref();
        let mut detail = folder.map_or(String::new(), |folder| near_home(folder, home));
        match command.code {
            Some(-1) => detail.push_str(" failed"),
            Some(code) if code != 0 => detail += &format!(" exitCode: {code}"),
            _ => {}
        }
        if add(command.text(), detail.trim().to_owned(), group) {
            group = None;
        }
    }
    let mut group = Some("previous session");
    for text in earlier {
        if add(&text, String::new(), group) {
            group = None;
        }
    }
    let (label, texts) = file.unwrap_or_default();
    let mut group = Some(label.as_str());
    for text in texts {
        if add(&text, String::new(), group) {
            group = None;
        }
    }
    rows
}

fn folder_rows(current: Vec<String>, earlier: Vec<String>, windows: bool) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    for (texts, name) in [(current, "current session"), (earlier, "previous session")] {
        let mut group = Some(name.to_owned());
        for text in texts {
            let known = |row: &Row| same_folder(&row.text, &text, windows);
            if rows.iter().any(known) {
                continue;
            }
            rows.push(Row {
                title: text.clone(),
                detail: String::new(),
                group: group.take(),
                text,
                other: None,
            });
        }
    }
    rows
}

impl Workbench {
    /// Whether the command palette offers a command.
    pub(in crate::workbench) fn terminal_command_hidden(&self, id: &str, cx: &App) -> bool {
        let Some(name) = name(id) else {
            return id == suggest::EXPLAIN;
        };
        match name {
            "copySelection" | "copyAndClearSelection" => !self
                .current_terminal()
                .is_some_and(|term| term.read(cx).has_selection()),
            "pasteSelection" => !cfg!(any(target_os = "linux", target_os = "freebsd")),
            "moveIntoNewWindow" => self.current_terminal_id().is_none(),
            name => bound_only(name) || self.terminal_tool_hidden(name, cx),
        }
    }

    /// The terminal that commands mean, also while something else has the
    /// keyboard or the panel is hidden.
    pub(in crate::workbench) fn current_terminal_id(&self) -> Option<Id> {
        let editor = || {
            self.tabs.iter().find_map(|tab| match tab {
                Tab::Terminal(page) => Some(page.terminal_id()),
                _ => None,
            })
        };
        self.selected_terminal_id()
            .or(self.terminals.layout.selected)
            .or_else(editor)
    }

    pub(super) fn current_terminal(&self) -> Option<&Entity<Terminal>> {
        let id = self.current_terminal_id()?;
        Some(&self.terminals.panes.get(&id)?.terminal)
    }

    pub(super) fn is_terminal_editor(&self, term: &Entity<Terminal>) -> bool {
        let mut ids = self.terminals.layout.ids();
        !ids.any(|id| &self.terminals.panes[&id].terminal == term)
    }

    /// Give the keyboard back to what had it before a list opened.
    pub(in crate::workbench) fn focus_again(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = self.parts.previous.take().and_then(|focus| focus.upgrade()) {
            w.focus(&focus, cx);
        }
    }

    /// Run one of the commands here. False for all others.
    pub(in crate::workbench) fn run_terminal_command(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(name) = name(id) else {
            return false;
        };
        match name {
            "newWithProfile" if arg["profileName"].is_string() => {
                self.create_shell_with(arg, w, cx);
                return true;
            }
            "new" if arg["cwd"].is_string() => {
                self.shell_with_folder(arg, w, cx);
                return true;
            }
            _ => {}
        }
        if let Some(number) = name.strip_prefix("focusAtIndex") {
            let index = number.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
            let id = index.and_then(|index| self.terminals.layout.ids().nth(index));
            if id.is_some() {
                self.terminals.layout.selected = id;
                self.show_bottom(Bottom::Terminal, w, cx);
            }
            return index.is_some();
        }
        match name {
            "focus" => self.show_bottom(Bottom::Terminal, w, cx),
            "focusAccessibleBuffer" => self.accessible_command(id, w, cx),
            "focusNext" | "focusPrevious" => {
                self.terminals.layout.turn(name == "focusPrevious");
                self.show_bottom(Bottom::Terminal, w, cx);
            }
            "resizePaneLeft" | "resizePaneRight" | "resizePaneUp" | "resizePaneDown" => {
                self.resize_terminal(name, w, cx);
            }
            "killAll" => {
                let ids = self.terminals.panes.keys().copied().collect();
                self.kill_terminals(ids, w, cx);
            }
            "relaunch" => self.relaunch_terminal(cx),
            "showEnvironmentContributions" => self.show_terminal_environment(w, cx),
            "newWithCwd" => self.shell_with_folder(arg, w, cx),
            "newLocal" => self.new_local_shell(self.usual_place(), None, w, cx),
            "newInActiveWorkspace" => {
                let folder = self.active_shell_folder();
                self.create_shell(folder, self.usual_place(), w, cx);
            }
            "splitInActiveWorkspace" => {
                let folder = self.active_shell_folder();
                let destination = match self.selected_terminal_id() {
                    Some(id) if self.editor_index_for_terminal(id).is_some() => {
                        Destination::Editor(Some(-2))
                    }
                    _ => Destination::Panel(self.terminals.layout.selected),
                };
                self.create_shell(folder, destination, w, cx);
            }
            "join" => self.join_terminals(w, cx),
            "openSettings" => self.show_settings(Some("terminal.integrated"), w, cx),
            "rename" | "changeIcon" | "changeColor" => {
                if let Some(id) = self.current_terminal_id() {
                    self.ask_about_terminal(id, name, w, cx);
                }
            }
            "focusTabs" => self.focus_terminal_list(w, cx),
            "focusHover" => self.hover_terminal(w, cx),
            "toggleStickyScroll" => self.toggle_terminal_sticky(cx),
            "openDetectedLink" | "openUrlLink" | "openFileLink" => {
                if let Some(id) = self.current_terminal_id() {
                    self.find_terminal_link(id, name, w, cx);
                }
            }
            "showQuickFixes" => {
                let id = self.current_terminal_id();
                return id.is_some_and(|id| self.show_shell_fixes(id, w, cx));
            }
            "renameWithArg" => match (arg["name"].as_str(), self.current_terminal_id()) {
                (Some(name), Some(id)) if !name.is_empty() => {
                    self.rename_terminal(id, name, w, cx);
                }
                (Some(name), None) if !name.is_empty() => {}
                _ => self.message("warn", "No name argument provided", cx),
            },
            "sendSequence" => {
                let Some(id) = self.current_terminal_id() else {
                    return true;
                };
                match arg["text"].as_str().filter(|text| !text.is_empty()) {
                    Some(text) => {
                        let term = self.terminals.panes[&id].terminal.clone();
                        self.send_sequence(&term, text, cx);
                    }
                    None => self.ask_terminal(id, Kind::Sequence, vec![], "", w, cx),
                }
            }
            "runSelectedText" => {
                if let Some(text) = self.text_to_run(cx) {
                    self.run_in_terminal(Run::Text(text), w, cx);
                }
            }
            "runActiveFile" => match self.editor_file() {
                Some(path) if crate::disk::metadata(&path).is_ok_and(|found| found.file) => {
                    self.run_in_terminal(Run::File(path), w, cx);
                }
                _ if self.tabs.get(self.active).is_none() => {}
                _ => self.message("warn", "Only files on disk can be run in the terminal", cx),
            },
            "newInNewWindow" => self.new_shell_at(Destination::Window, w, cx),
            "moveIntoNewWindow" => {
                if let Some(id) = self.current_terminal_id() {
                    self.terminal_to_new_window(id, false, w, cx);
                }
            }
            "runRecentCommand" => self.pick_recent_command(w, cx),
            "goToRecentDirectory" => self.pick_recent_folder(w, cx),
            "clearPreviousSessionHistory" => {
                let cleared = settings::profile()
                    .and_then(|dir| history::change(&dir, |state| *state = Default::default()));
                if let Err(error) = cleared {
                    self.message("error", format!("{error:#}"), cx);
                }
            }
            _ => {
                return self.terminal_tool(name, arg, w, cx) || self.run_in_current(name, w, cx);
            }
        }
        true
    }

    /// Commands that only need the current terminal.
    fn run_in_current(&mut self, name: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(term) = self.current_terminal().cloned() else {
            return false;
        };
        match name {
            "copySelection" | "copyAndClearSelection" => {
                let copied = term.update(cx, |term, cx| {
                    let copied = term.copy_selection(cx);
                    if copied && name != "copySelection" {
                        term.clear_selection(cx);
                    }
                    copied
                });
                if !copied {
                    self.message("warn", "The terminal has no selection to copy", cx);
                }
            }
            "paste" => term.update(cx, |term, cx| term.paste_clipboard(w, cx)),
            "pastePwsh" => term.update(cx, |term, cx| term.paste_in_powershell(w, cx)),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            "pasteSelection" => term.update(cx, |term, cx| term.paste_primary(w, cx)),
            "searchWorkspace" => match term.read(cx).selected_text() {
                Some(text) => self.find_in_files(&json!({ "query": text }), w, cx),
                None => self.command(&Cmd("search"), w, cx),
            },
            "copyLastCommand" | "copyLastCommandOutput" | "copyLastCommandAndLastCommandOutput" => {
                let term = term.read(cx);
                let command = term.commands().pop();
                let text = command.and_then(|command| {
                    let output = || term.output(&command);
                    match name {
                        "copyLastCommand" => Some(command.text().to_owned()),
                        "copyLastCommandOutput" => output(),
                        _ if command.text().is_empty() => None,
                        _ => Some(format!("{}\n{}", command.text(), output()?)),
                    }
                });
                match text.filter(|text| !text.is_empty()) {
                    Some(text) => clipboard::put(ClipboardItem::new_string(text), cx),
                    None => self.message(
                        "info",
                        "The shell did not tell about a command to copy.",
                        cx,
                    ),
                }
            }
            _ => return term.update(cx, |term, cx| term.action(name, cx)),
        }
        true
    }

    /// Ask for a new name, icon or color.
    pub(super) fn ask_about_terminal(
        &mut self,
        id: Id,
        about: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = |title: &str, detail: &str, text: &str| Row {
            title: title.to_owned(),
            detail: detail.to_owned(),
            group: None,
            text: text.to_owned(),
            other: None,
        };
        let name = self.terminals.panes[&id].face.label.title.clone();
        let (kind, rows, text) = match about {
            "rename" => (Kind::Name, vec![], name.as_str()),
            "changeIcon" => {
                let rows = symbols::names().map(|name| row(name, "", name));
                (Kind::Icon, rows.collect(), "")
            }
            "changeColor" => {
                let colors = COLORS.map(|color| {
                    let key = format!("terminal.ansi{color}");
                    row(color, &key, &key)
                });
                let reset = row("Reset to default", "", "");
                (Kind::Color, colors.into_iter().chain([reset]).collect(), "")
            }
            _ => return,
        };
        self.ask_terminal(id, kind, rows, text, w, cx);
    }

    pub(super) fn ask_terminal(
        &mut self,
        id: Id,
        kind: Kind,
        rows: Vec<Row>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = Box::new(Menu {
            id,
            others: vec![],
            kind,
            rows,
            links: vec![],
            view: None,
        });
        self.pick_with_query(Picker::Terminal(menu), text, w, cx);
        self.query.update(cx, |query, cx| query.select_all(w, cx));
    }

    fn rename_terminal(&mut self, id: Id, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        let name = name.trim();
        if !name.is_empty() {
            self.name_terminal(id, Some(name.to_owned()), w, cx);
        }
    }

    /// Without a name, the terminal has its usual one again.
    pub(super) fn name_terminal(
        &mut self,
        id: Id,
        name: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.terminals.panes.get_mut(&id) else {
            return;
        };
        pane.face.name = name;
        self.name_terminals(cx);
        self.title(w);
        cx.notify();
    }

    /// The folder of the active file, for terminals that start in it.
    pub(super) fn active_shell_folder(&self) -> usize {
        let folders = shell_folders(&self.workspace.project, self.editor_file().as_deref());
        folders.first().copied().unwrap_or(0)
    }

    pub(super) fn variables(&self, cx: &App) -> Values {
        let project = &self.workspace.project;
        let state = self.tabs.get(self.active).and_then(Tab::editor);
        let state = state.map(|editor| editor.read(cx));
        let file = self.editor_file();
        Values {
            folders: shell_folders(project, file.as_deref())
                .into_iter()
                .map(|ix| &project.folders[ix])
                .map(|folder| (folder.name.clone(), folder.path.clone()))
                .collect(),
            file_folder: file
                .as_deref()
                .and_then(|file| project.folder(file))
                .map(|folder| folder.path.clone()),
            cursor: state.map(|state| {
                let place = state.text().offset_to_position(state.cursor());
                (place.line as usize + 1, place.character as usize + 1)
            }),
            selected: state.map_or(String::new(), |state| {
                let text = state.value();
                text.get(state.selected_range())
                    .unwrap_or_default()
                    .to_owned()
            }),
            file,
        }
    }

    fn fill_variables(&mut self, text: &str, cx: &mut Context<Self>) -> Option<String> {
        let config = |key: &str| self.settings.get(key, "").clone();
        match self.variables(cx).fill(text, config) {
            Ok(text) => Some(text),
            Err(error) => {
                self.message("error", error.to_string(), cx);
                None
            }
        }
    }

    fn send_sequence(&mut self, term: &Entity<Terminal>, text: &str, cx: &mut Context<Self>) {
        if let Some(text) = self.fill_variables(text, cx) {
            term.update(cx, |term, cx| term.run_text(&text, false, false, cx));
        }
    }

    /// The selection, or the line of the cursor.
    fn text_to_run(&self, cx: &App) -> Option<String> {
        let state = self.tabs.get(self.active)?.editor()?.read(cx);
        let (text, range) = (state.value(), state.selected_range());
        if !range.is_empty() {
            return text.get(range).map(str::to_owned);
        }
        let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
        let line = text[start..].split('\n').next()?;
        Some(line.trim().to_owned())
    }

    /// The editor keeps the keyboard, unless a setting says something else.
    /// Tasks do not read what is typed.
    fn run_in_terminal(&mut self, run: Run, w: &mut Window, cx: &mut Context<Self>) {
        self.run_there(Rc::new(run), w, cx);
    }

    fn run_there(&mut self, run: Rc<Run>, w: &mut Window, cx: &mut Context<Self>) {
        let then = self.settings.get("terminal.integrated.focusAfterRun", "");
        let (follows, reads) = (then == "terminal", then == "accessible-buffer");
        let focus = w.focused(cx);
        let ready = |app: &Self| {
            let id = app.current_terminal_id()?;
            (!app.terminals.panes[&id].panel_only).then_some(id)
        };
        let again = run.clone();
        if ready(self).is_none()
            && self.shells_first(w, cx, move |app, w, cx| app.run_there(again, w, cx))
        {
            return;
        }
        if ready(self).is_none() {
            let folder = self.active_shell_folder();
            self.create_shell(folder, self.usual_place(), w, cx);
        }
        let Some(id) = ready(self) else {
            return;
        };
        let term = self.terminals.panes[&id].terminal.clone();
        term.update(cx, |term, cx| match &*run {
            Run::Text(text) => term.run_text(text, true, true, cx),
            Run::File(path) => {
                let path = term.quote(path);
                term.run_text(&path, true, false, cx);
            }
        });
        if self.editor_index_for_terminal(id).is_some() {
            self.reveal_terminal_editor(id, true, w, cx);
        } else {
            self.raise_tab(Bottom::Terminal);
        }
        if follows {
            w.focus(&term.focus_handle(cx), cx);
        } else if let Some(focus) = focus {
            w.focus(&focus, cx);
        }
        if reads {
            self.read_terminal(term, w, cx);
        }
        cx.notify();
    }

    fn resize_terminal(&mut self, name: &str, w: &Window, cx: &mut Context<Self>) {
        use panel_position::Position;
        let Some(term) = self.active_terminal() else {
            return;
        };
        if !self.tab_open(Bottom::Terminal) {
            return;
        }
        let cell = term.read(cx).cell();
        let sideways = matches!(name, "resizePaneLeft" | "resizePaneRight");
        let back = matches!(name, "resizePaneLeft" | "resizePaneUp");
        let step = STEP * f32::from(if sideways { cell.width } else { cell.height });
        if sideways != self.stacks_terminals() {
            let extent = self.terminals.width.max(1.);
            self.terminals
                .layout
                .nudge(back, step / extent, 80. / extent);
        } else {
            // The edge of the panel moves instead.
            let first = matches!(self.panel_position(), Position::Top | Position::Left);
            self.resize_panel_by(if back == first { -step } else { step }, w);
        }
        cx.notify();
    }

    fn relaunch_terminal(&mut self, cx: &mut Context<Self>) {
        let Some(term) = self.current_terminal().cloned() else {
            return;
        };
        if term.read(cx).can_relaunch() {
            term.update(cx, |term, cx| term.relaunch(cx));
        } else {
            let text = "Only shells can be relaunched, not the terminals of extensions and tasks.";
            self.message("info", text, cx);
        }
    }

    fn shell_with_folder(&mut self, arg: &Value, w: &mut Window, cx: &mut Context<Self>) {
        let folder = self.active_shell_folder();
        let Some(cwd) = arg["cwd"].as_str().filter(|cwd| !cwd.is_empty()) else {
            return self.create_shell(folder, self.usual_place(), w, cx);
        };
        let Some(cwd) = self.fill_variables(cwd, cx) else {
            return;
        };
        let root = match self.workspace.project.shell_folder(folder) {
            Some(folder) => folder.path,
            None => self.workspace.root.clone(),
        };
        match distant::shells::folder_from(&root, &cwd) {
            Some(folder) => self.shell_at(&folder, w, cx),
            None => self.message("error", format!("There is no folder {cwd}."), cx),
        }
    }

    fn join_terminals(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.terminals.layout.selected else {
            return;
        };
        if self.terminals.layout.ids().count() < 2 {
            let text = "Insufficient terminals for the join action";
            return self.message("warn", text, cx);
        }
        let others = self.terminals.layout.alone().filter(|other| *other != id);
        let rows: Vec<_> = others
            .map(|other| Row {
                title: self.terminals.panes[&other].face.label.title.clone(),
                detail: self.terminals.panes[&other].face.label.detail.clone(),
                group: None,
                text: String::new(),
                other: Some(other),
            })
            .collect();
        if rows.is_empty() {
            return self.message("warn", "All terminals are joined already", cx);
        }
        self.ask_terminal(id, Kind::Join, rows, "", w, cx);
    }

    /// Keep what the shell told about for later sessions.
    pub(super) fn keep_history(&mut self, term: &Entity<Terminal>, cx: &mut Context<Self>) {
        let news = term.read(cx).news();
        self.terminal_wrote(term, !news.commands.is_empty(), cx);
        let term = term.read(cx);
        if news == Default::default() {
            return;
        }
        let shell = term.shell().name();
        let place = term.authority().map(str::to_owned);
        self.signal_ended(&news.codes, cx);
        let commands = news.commands.into_iter().map(|text| history::Entry {
            text,
            shell: shell.to_owned(),
        });
        let commands = commands.collect();
        let most = history::limit(&self.settings);
        if let Ok(dir) = settings::profile() {
            cx.background_spawn(async move {
                let _ = history::change(&dir, |state| {
                    state.add(commands, news.folders, place.as_deref(), most);
                });
            })
            .detach();
        }
    }

    fn earlier(&self) -> history::Stored {
        let stored = settings::profile().and_then(|dir| history::stored(&dir));
        let mut stored = stored.unwrap_or_default();
        stored.keep(history::limit(&self.settings));
        stored
    }

    pub(in crate::workbench) fn picks_recent_command(&self) -> bool {
        matches!(&self.picker, Some(Picker::Terminal(menu)) if matches!(menu.kind, Kind::Command))
    }

    fn pick_recent_command(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.current_terminal_id() else {
            return;
        };
        let term = self.terminals.panes[&id].terminal.read(cx);
        let (shell, place) = (term.shell(), history::Place::of(term));
        if !term.is_far() {
            let file = place.and_then(|place| history::of_shell(shell, &place));
            return self.offer_recent_commands(id, file, w, cx);
        }
        // The file of the shell is on the other computer.
        let file = async move { history::of_shell(shell, &place?) };
        let file = cx.background_spawn(file);
        cx.spawn_in(w, async move |app, cx| {
            let file = file.await;
            app.update_here(cx, |app, w, cx| {
                if app.current_terminal_id() == Some(id) {
                    app.offer_recent_commands(id, file, w, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// `file` is what the shell itself has kept.
    fn offer_recent_commands(
        &mut self,
        id: Id,
        file: Option<(String, Vec<String>)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let term = self.terminals.panes[&id].terminal.read(cx);
        let shell = term.shell();
        let home = match term.is_far() {
            true => (term.home_there()).map(|home| crate::remote::label(&home).into()),
            false => std::env::home_dir(),
        };
        let earlier = self.earlier().commands.into_iter();
        let earlier = earlier.filter(|entry| entry.shell == shell.name());
        let rows = command_rows(
            term.running(),
            &term.commands(),
            earlier.map(|entry| entry.text).collect(),
            file,
            home.as_deref(),
        );
        if rows.is_empty() {
            let text = "No commands to show. Shells with shell integration tell which ones ran.";
            return self.message("info", text, cx);
        }
        self.ask_terminal(id, Kind::Command, rows, "", w, cx);
    }

    fn pick_recent_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.current_terminal_id() else {
            return;
        };
        let term = self.terminals.panes[&id].terminal.read(cx);
        let mut current = term.folders();
        current.reverse();
        // Each computer has folders of its own.
        let mut earlier = self.earlier();
        let earlier = std::mem::take(earlier.folders_of(term.authority()));
        let rows = folder_rows(current, earlier, term.on_windows());
        if rows.is_empty() {
            let text = "No directories to show. Shells with shell integration tell where they are.";
            return self.message("info", text, cx);
        }
        self.ask_terminal(id, Kind::Folder, rows, "", w, cx);
    }
}

/// What conditions of key bindings can ask about terminals.
#[derive(Default)]
pub(in crate::workbench) struct Keys(Vec<(&'static str, String)>);

impl Keys {
    pub fn all(&self) -> &[(&'static str, String)] {
        &self.0
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        let found = self.0.iter().find(|(name, _)| *name == key);
        found.map(|(_, value)| value.as_str())
    }
}

impl Workbench {
    pub(in crate::workbench) fn terminal_keys(&self, w: &Window, cx: &App) -> Keys {
        let layout = &self.terminals.layout;
        let term = self.current_terminal().map(|term| term.read(cx));
        let focused = self.focused_terminal(w, cx).map(|term| term.read(cx));
        let surface = focused.is_some_and(|term| term.focus_handle(cx).is_focused(w));
        let count = self.terminals.panes.len();
        let selected = term.is_some_and(Terminal::has_selection);
        let shown = self.tab_open(Bottom::Terminal);
        let list = term.map(Terminal::suggest_state).unwrap_or_default();
        let flags = [
            ("terminalProcessSupported", true),
            ("terminalIsOpen", count > 0),
            ("terminalHasBeenCreated", count > 0),
            ("terminalFocusInAny", surface),
            ("terminalTextSelected", selected),
            ("terminalTextSelectedInFocused", selected && surface),
            (
                "terminalAltBufferActive",
                term.is_some_and(Terminal::full_screen),
            ),
            ("terminalFindVisible", term.is_some_and(Terminal::finds)),
            ("terminalFindFocused", focused.is_some() && !surface),
            ("terminalFindInputFocused", focused.is_some() && !surface),
            ("terminalSplitPaneActive", layout.visible().len() > 1),
            ("terminalViewShowing", shown),
            ("terminalTabsFocus", self.terminals.has_list_keys(w)),
            ("terminalTabsSingularSelection", !self.chose_terminals()),
            (
                "terminalHasFixedWidth",
                term.is_some_and(|term| term.fixed_size().0.is_some()),
            ),
            ("isTerminalTabsNarrow", self.narrow_terminal_list()),
            (
                "terminalSuggestWidgetVisible",
                term.is_some_and(Terminal::suggests),
            ),
            (
                "simpleSuggestWidgetHasFocusedSuggestion",
                list.row.is_some(),
            ),
            (
                "simpleSuggestWidgetFirstSuggestionFocused",
                list.row == Some(0),
            ),
            ("simpleSuggestWidgetHasNavigated", list.navigated),
            ("simpleSuggestWidgetExplicitlyInvoked", list.explicit),
        ];
        let flags = flags.map(|(name, on)| (name, on.to_string()));
        let mut keys = Vec::from(flags);
        keys.push(("terminalCount", count.to_string()));
        keys.push(("terminalGroupCount", layout.groups.len().to_string()));
        let shell = term.map_or("", |term| term.shell().name());
        keys.push(("terminalShellType", shell.to_owned()));
        Keys(keys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_commands_in_one_line() {
        assert_eq!(
            one_line("a  b\nc    d\r\n e "),
            "a  b\u{23ce}c\u{22ef}d\u{23ce} e"
        );
    }

    #[test]
    fn lists_every_command_once_with_the_newest_first() {
        let texts = |texts: &[&str]| texts.iter().map(|text| (*text).to_owned()).collect();
        let command = |text: &str, code| Command::ran(text, code, "/a");
        let commands = [
            command("ls", Some(0)),
            command("make", Some(2)),
            command("", None),
            command("ls ", Some(-1)),
        ];
        let file = ("~/.bash_history".to_owned(), texts(&["old", "make"]));
        let rows = command_rows(
            Some("top".into()),
            &commands,
            texts(&["ls", "git log"]),
            Some(file),
            None,
        );
        let shown: Vec<_> = rows
            .iter()
            .map(|row| {
                let group = row.group.as_deref().unwrap_or("");
                (row.title.as_str(), row.detail.as_str(), group)
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("top", "", "current session"),
                ("ls", "/a failed", ""),
                ("make", "/a exitCode: 2", ""),
                ("git log", "", "previous session"),
                ("old", "", "~/.bash_history"),
            ]
        );
        assert!(command_rows(None, &[], vec![], None, None).is_empty());
        let folders = folder_rows(texts(&["/b", "/a"]), texts(&["/a", "/c"]), false);
        let shown: Vec<_> = folders.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(shown, ["/b", "/a", "/c"]);
        assert_eq!(folders[2].group.as_deref(), Some("previous session"));
    }

    #[test]
    fn folders_look_as_their_computer_writes_them() {
        let home = Some(Path::new("/home/me"));
        assert_eq!(near_home("/home/me/work", home), "~/work");
        assert_eq!(near_home("/home/you", home), "/home/you");
        assert_eq!(near_home("/home/me/work", None), "/home/me/work");
        assert!(same_folder("C:\\a", "c:/A", true));
        assert!(same_folder("/a", "/a", false) && !same_folder("/a", "/A", false));
    }
}
