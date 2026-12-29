//! What a user can do with logs: open, save, export and import them, show
//! several as one, and choose how much they tell.
use super::*;
use crate::host::{PickItem, Placement};
use crate::workbench::file_dialogs::{Ask, Kind};
use crate::workbench::locale::say;
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeSet, HashSet},
    fs,
};

pub(in crate::workbench) const EDITOR: &str = "workbench.action.openActiveLogOutputFile";
pub(in crate::workbench) const WINDOW: &str = "workbench.action.openActiveLogOutputFileInNewWindow";
pub(in crate::workbench) const SAVE: &str = "workbench.action.saveActiveLogOutputAs";
pub(in crate::workbench) const ADD: &str = "workbench.action.output.addCompoundLog";
pub(in crate::workbench) const REMOVE: &str = "workbench.action.output.remove";
pub(in crate::workbench) const SHOW: &str = "workbench.action.showLogs";
pub(in crate::workbench) const OPEN: &str = "workbench.action.openLogFile";
pub(in crate::workbench) const EXPORT: &str = "workbench.action.exportLogs";
pub(in crate::workbench) const IMPORT: &str = "workbench.action.importLog";
pub(in crate::workbench) const FOLDER: &str = "workbench.action.openLogsFolder";
pub(in crate::workbench) const EXTENSIONS: &str = "workbench.action.openExtensionLogsFolder";
pub(in crate::workbench) const SESSION: &str = "workbench.action.openSessionLogFile";
pub(in crate::workbench) const LEVEL: &str = "workbench.action.setLogLevel";
/// The level of the channel that shows.
const THIS_LEVEL: &str = "output.level";
pub(in crate::workbench) const THIS_DEFAULT: &str =
    "workbench.action.output.activeOutputLogLevelDefault";
pub(in crate::workbench) const DEFAULT: &str = "workbench.action.setDefaultLogLevel";
/// Shows the channel that its argument names.
pub(in crate::workbench) const SWITCH: &str = "workbench.output.action.switchBetweenOutputs";
/// The same with the ID of the channel at the end.
const CHANNEL: &str = "workbench.action.output.show.";
pub(in crate::workbench) const CLEAR: &str =
    "workbench.actions.workbench.panel.output.clearFilterText";
pub(in crate::workbench) const FOCUS: &str = "workbench.panel.output.focus";
pub(in crate::workbench) const TOGGLES: [&str; 5] = [
    "workbench.actions.workbench.panel.output.toggle.trace",
    "workbench.actions.workbench.panel.output.toggle.debug",
    "workbench.actions.workbench.panel.output.toggle.info",
    "workbench.actions.workbench.panel.output.toggle.warning",
    "workbench.actions.workbench.panel.output.toggle.error",
];

const ALL: [&str; 19] = [
    FOCUS,
    EDITOR,
    WINDOW,
    SAVE,
    ADD,
    REMOVE,
    SHOW,
    OPEN,
    EXPORT,
    IMPORT,
    FOLDER,
    EXTENSIONS,
    SESSION,
    LEVEL,
    THIS_LEVEL,
    THIS_DEFAULT,
    DEFAULT,
    CLEAR,
    SWITCH,
];

/// Lists with checkboxes look like the ones of extensions, whose numbers
/// start at the other end.
const PICKS: [(u64, &str); 3] = [
    (u64::MAX, ADD),
    (u64::MAX - 1, REMOVE),
    (u64::MAX - 2, EXPORT),
];

pub(in crate::workbench) fn is_pick(request: u64) -> bool {
    PICKS.iter().any(|(id, _)| *id == request)
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    ALL.contains(&id) || TOGGLES.contains(&id)
}

/// Commands for keys and extensions, which the palette leaves out.
pub(in crate::workbench) fn hidden(id: &str) -> bool {
    [DEFAULT, CLEAR, THIS_DEFAULT, SWITCH].contains(&id) || TOGGLES.contains(&id)
}

/// The app has the log of its window without an ID.
fn named(channel: &str) -> Option<String> {
    (channel != "window").then(|| channel.to_owned())
}

/// A list to choose one entry from.
#[derive(Clone)]
pub(in crate::workbench) enum Menu {
    Show(Vec<Option<String>>),
    Open(Vec<Option<String>>),
    /// First the levels of all logs, then the logs.
    Levels(Vec<Option<String>>),
    /// The levels of one log.
    Level(Option<String>),
    Sessions(Vec<PathBuf>),
    Files(PathBuf, Vec<PathBuf>),
}

impl Menu {
    pub fn title(&self) -> &'static str {
        match self {
            Self::Show(_) => "Select Log",
            Self::Open(_) => "Select Log File",
            Self::Levels(_) | Self::Level(_) => "Set Log Level",
            Self::Sessions(_) => "Select Session",
            Self::Files(..) => "Select Log File",
        }
    }
}

/// From the most to say to nothing.
const ORDER: [usize; 6] = [1, 2, 3, 4, 5, 0];

impl Channels {
    /// The logs, first the one of the app, then the others by name.
    fn logs(&self) -> Vec<Option<String>> {
        let items = self.items.iter();
        let mut logs: Vec<_> = items
            .filter(|(_, channel)| channel.is_log() && !channel.hidden)
            .collect();
        logs.sort_by_key(|(_, channel)| (channel.user, channel.label.to_lowercase()));
        let logs = logs.into_iter().map(|(id, _)| Some(id.clone()));
        [None].into_iter().chain(logs).collect()
    }

    fn origin(&self, id: Option<&str>) -> &str {
        match self.find(id) {
            Some(channel) if channel.user => "Added by you",
            Some(channel) if !channel.extension.is_empty() => &channel.extension,
            _ => say("Workbench"),
        }
    }

    /// The rows of a menu: what they are called and what is special.
    pub(in crate::workbench) fn menu_rows(&self, menu: &Menu) -> Vec<(usize, String, String)> {
        let levels = |current: Option<usize>, default: usize| {
            ORDER.map(|level| {
                let mut notes = vec![];
                if current == Some(level) {
                    notes.push("✓");
                }
                if default == level {
                    notes.push("Default");
                }
                (level, LEVELS[level].to_owned(), notes.join(" "))
            })
        };
        let log = |(ix, id): (usize, &Option<String>)| {
            let channel = self.find(id.as_deref())?;
            let origin = self.origin(id.as_deref()).to_owned();
            (!channel.hidden).then(|| (ix, channel.label.clone(), origin))
        };
        let path = |ix: usize, path: &Path, note: &str| (ix, name(path), note.to_owned());
        match menu {
            Menu::Show(ids) | Menu::Open(ids) => ids.iter().enumerate().filter_map(log).collect(),
            Menu::Levels(ids) => {
                let mut rows = levels(Some(self.base), self.defaults.level(None)).to_vec();
                rows.extend(ids.iter().enumerate().filter_map(|(ix, id)| {
                    let (_, label, origin) = log((ix, id))?;
                    let level = self.level_of(self.find(id.as_deref())?)?;
                    let own = (level != self.base).then(|| format!(" · {}", LEVELS[level]));
                    Some((
                        ORDER.len() + ix,
                        label,
                        origin + own.as_deref().unwrap_or_default(),
                    ))
                }));
                rows
            }
            Menu::Level(id) => {
                let Some(channel) = self.find(id.as_deref()) else {
                    return vec![];
                };
                let current = self.level_of(channel);
                let default = self.default_for(channel);
                let mut rows = levels(current, default).to_vec();
                if channel.sources.is_empty() && current != Some(default) {
                    rows.push((
                        ORDER.len(),
                        "Set As Default".to_owned(),
                        self.origin(id.as_deref()).to_owned(),
                    ));
                }
                rows
            }
            Menu::Sessions(sessions) => (sessions.iter().enumerate())
                .map(|(ix, session)| path(ix, session, if ix == 0 { say("Current") } else { "" }))
                .collect(),
            Menu::Files(session, files) => (files.iter().enumerate())
                .map(|(ix, file)| {
                    let folder = file.parent().unwrap_or(file);
                    let folder = folder.strip_prefix(session).unwrap_or(folder);
                    path(ix, file, &folder.to_string_lossy())
                })
                .collect(),
        }
    }

    fn default_for(&self, channel: &Channel) -> usize {
        let extension = Some(channel.extension.as_str());
        self.defaults.level(extension.filter(|id| !id.is_empty()))
    }

    /// Make one channel out of several.
    fn join(&mut self, ids: Vec<Option<String>>) -> Option<String> {
        let mut sources: Vec<Option<String>> = vec![];
        for id in ids {
            let Some(channel) = self.find(id.as_deref()) else {
                continue;
            };
            let inside = match channel.sources.is_empty() {
                true => vec![id],
                false => channel.sources.clone(),
            };
            for id in inside {
                if !sources.contains(&id) {
                    sources.push(id);
                }
            }
        }
        let old = (self.items.iter())
            .find(|(_, channel)| !channel.sources.is_empty() && channel.sources == sources);
        if let Some((id, _)) = old {
            return Some(id.clone());
        }
        let labels = sources.iter().filter_map(|id| self.find(id.as_deref()));
        let labels: Vec<_> = labels.map(|channel| channel.label.as_str()).collect();
        let label = labels.join(", ");
        (!sources.is_empty()).then(|| {
            self.add(Channel {
                label,
                sources,
                ..Default::default()
            })
        })
    }

    fn add(&mut self, channel: Channel) -> String {
        self.made += 1;
        let id = format!("user:{}", self.made);
        let channel = Channel {
            user: true,
            language: Some("log".to_owned()),
            ..channel
        };
        self.items.insert(id.clone(), channel);
        id
    }

    /// Add a channel with the text of files. Several show as one.
    fn import(&mut self, paths: &[PathBuf]) -> Result<String> {
        let mut logs = vec![];
        for path in paths {
            let size = fs::metadata(path)?.len();
            ensure!(size <= MAX_IMPORT, "{} is too large", name(path));
            let text = String::from_utf8_lossy(&fs::read(path)?).into_owned();
            let label = name(path);
            let stem = label.split('.').next().unwrap_or_default().to_owned();
            logs.push((stem, text));
        }
        let label = paths.first().map(|path| name(path)).unwrap_or_default();
        let text = match logs.as_mut_slice() {
            [(_, text)] => std::mem::take(text),
            logs => {
                let logs = logs
                    .iter()
                    .map(|(name, text)| (name.as_str(), text.as_str()));
                entries::merge(logs, None)
            }
        };
        let mut channel = Channel {
            label,
            ..Default::default()
        };
        channel.push(0, text);
        Ok(self.add(channel))
    }
}

impl Workbench {
    pub(super) fn log_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(level) = TOGGLES.iter().position(|other| *other == id) {
            self.channels.filter.hidden[level] ^= true;
            self.channels.dirty = true;
            return cx.notify();
        }
        let logs = self.channels.logs();
        match id {
            FOCUS => self.choose_output(self.channels.selected.clone(), false, w, cx),
            EDITOR | WINDOW => {
                let shown = self.channels.selected.clone();
                self.open_log(shown.as_deref(), id == WINDOW, w, cx);
            }
            SAVE => self.save_logs(vec![self.channels.selected.clone()], w, cx),
            SHOW => self.pick(Picker::Logs(Menu::Show(logs)), w, cx),
            OPEN => self.pick(Picker::Logs(Menu::Open(logs)), w, cx),
            LEVEL => self.pick(Picker::Logs(Menu::Levels(logs)), w, cx),
            THIS_LEVEL if self.channels.level().is_some() => {
                let menu = Menu::Level(self.channels.selected.clone());
                self.pick(Picker::Logs(menu), w, cx)
            }
            THIS_DEFAULT if self.channels.shown().sources.is_empty() => {
                if let Some(level) = self.channels.level() {
                    self.set_default_level(self.channels.selected.clone(), level, cx);
                }
            }
            ADD => {
                let logs = logs.into_iter();
                let logs = logs.filter(|id| !self.is_added(id.as_deref())).collect();
                self.pick_logs(ADD, logs, w, cx);
            }
            REMOVE => {
                let added: Vec<_> = (logs.into_iter())
                    .filter(|id| self.is_added(id.as_deref()))
                    .collect();
                if added.is_empty() {
                    return self.message("info", "No custom outputs to remove.", cx);
                }
                self.pick_logs(REMOVE, added, w, cx);
            }
            EXPORT => self.pick_logs(EXPORT, logs, w, cx),
            IMPORT => self.ask_for_logs(w, cx),
            FOLDER | EXTENSIONS => {
                let Some(files) = &self.channels.files else {
                    return;
                };
                let folder = match id {
                    FOLDER => files.folder.clone(),
                    _ => files.extensions(),
                };
                let _ = fs::create_dir_all(&folder);
                self.reveal_in_system(folder, cx);
            }
            SESSION => {
                let Some(files) = &self.channels.files else {
                    return;
                };
                files.wait();
                let session = files.folder.parent().unwrap_or(&files.folder).to_owned();
                let all = session.parent().unwrap_or(&session);
                let mut sessions = files::sessions(all);
                sessions.retain(|other| *other != session);
                sessions.insert(0, session);
                self.pick(Picker::Logs(Menu::Sessions(sessions)), w, cx);
            }
            CLEAR => {
                let query = self.channels.query.clone();
                query.update(cx, |field, cx| field.set_value("", w, cx));
                self.channels.filter.text.clear();
                self.channels.dirty = true;
            }
            _ => {}
        }
        cx.notify();
    }

    fn is_added(&self, id: Option<&str>) -> bool {
        id.and_then(|id| self.channels.items.get(id))
            .is_some_and(|channel| channel.user)
    }

    /// The same commands from an extension or a shortcut, with a value.
    pub(in crate::workbench) fn log_command_with(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match id {
            OPEN if arg.is_string() => {
                let wanted = arg.as_str();
                if !self.channels.items.contains_key(wanted.unwrap_or_default()) {
                    return false;
                }
                self.open_log(wanted, false, w, cx);
            }
            SWITCH => {
                if let Some(channel) = arg.as_str() {
                    self.choose_output(named(channel), true, w, cx);
                }
            }
            id if id.starts_with(CHANNEL) => {
                let channel = named(&id[CHANNEL.len()..]);
                if channel
                    .as_ref()
                    .is_some_and(|id| self.channels.listed(id).is_none())
                {
                    return false;
                }
                self.choose_output(channel, true, w, cx);
            }
            EXPORT if arg.is_object() => {
                let mut logs = self.channels.logs();
                if let Some(ids) = arg["outputChannelIds"].as_array() {
                    let ids = ids.iter().filter_map(Value::as_str);
                    let ids: Vec<_> = ids.map(|id| id.trim().to_lowercase()).collect();
                    let named = |id: &Option<String>| {
                        let id = id.as_deref().unwrap_or("window").to_lowercase();
                        ids.contains(&id) || ids.contains(&"*".to_owned())
                    };
                    logs.retain(named);
                }
                // Unlike other paths this one can be new.
                let target = &arg["outputPath"];
                let path = target["fsPath"].as_str().map(PathBuf::from);
                match path.filter(|_| target["scheme"] == "file") {
                    Some(path) => self.write_logs(&logs, &path, cx),
                    None => self.save_logs(logs, w, cx),
                }
            }
            DEFAULT => match arg.as_u64() {
                Some(level) if level < LEVELS.len() as u64 => {
                    self.set_default_level(None, level as usize, cx)
                }
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    pub(in crate::workbench) fn choose_log(
        &mut self,
        menu: Menu,
        row: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match menu {
            Menu::Show(ids) => {
                if let Some(id) = ids.get(row) {
                    self.choose_output(id.clone(), false, w, cx);
                }
            }
            Menu::Open(ids) => {
                if let Some(id) = ids.get(row) {
                    self.open_log(id.as_deref(), false, w, cx);
                }
            }
            Menu::Levels(_) if row < ORDER.len() => self.set_base_level(row, cx),
            Menu::Levels(ids) => {
                if let Some(id) = ids.get(row - ORDER.len()) {
                    self.pick(Picker::Logs(Menu::Level(id.clone())), w, cx);
                }
            }
            Menu::Level(id) if row < ORDER.len() => {
                self.set_level(id.as_deref(), row);
                let open = self.tab_open(Bottom::Output);
                if open && id == self.channels.selected {
                    self.show_bottom(Bottom::Output, w, cx);
                }
            }
            Menu::Level(id) => {
                let channel = self.channels.find(id.as_deref());
                if let Some(level) = channel.and_then(|channel| channel.level) {
                    self.set_default_level(id, level, cx);
                }
            }
            Menu::Sessions(sessions) => {
                if let Some(session) = sessions.get(row) {
                    let mut files = files::logs(session);
                    // The logs of this window first.
                    if let Some(own) = &self.channels.files {
                        files.sort_by_key(|file| !file.starts_with(&own.folder));
                    }
                    if files.is_empty() {
                        return self.message("info", "This session has no logs.", cx);
                    }
                    self.pick(Picker::Logs(Menu::Files(session.clone(), files)), w, cx);
                }
            }
            Menu::Files(_, files) => {
                if let Some(file) = files.get(row) {
                    self.open_log_file(file, false, w, cx);
                }
            }
        }
    }

    /// Let the user check several logs.
    fn pick_logs(
        &mut self,
        action: &str,
        ids: Vec<Option<String>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = PICKS.iter().find(|(_, other)| *other == action);
        let Some(&(request_id, _)) = request else {
            return;
        };
        let items = ids.iter().enumerate().map(|(handle, id)| PickItem {
            handle,
            label: self
                .channels
                .find(id.as_deref())
                .map(|channel| channel.label.clone())
                .unwrap_or_default(),
            description: Some(self.channels.origin(id.as_deref()).to_owned()),
            ..Default::default()
        });
        let picker = Picker::Extension {
            request_id,
            title: None,
            placeholder: Some("Select Log".to_owned()),
            items: Some(items.collect()),
            checked: Some(Default::default()),
            input: Default::default(),
        };
        self.channels.picking = ids;
        self.open_extension_input(picker, None, w, cx);
    }

    /// The user is done with the checkboxes. Other lists belong to extensions.
    pub(in crate::workbench) fn picked_logs(
        &mut self,
        request: u64,
        rows: &BTreeSet<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((_, action)) = PICKS.iter().find(|(id, _)| *id == request) else {
            return false;
        };
        let picking = std::mem::take(&mut self.channels.picking);
        let ids: Vec<_> = (rows.iter())
            .filter_map(|row| picking.get(*row).cloned())
            .collect();
        if ids.is_empty() {
            return true;
        }
        match *action {
            ADD => {
                let id = self.channels.join(ids);
                self.choose_output(id, false, w, cx);
            }
            REMOVE => {
                for id in ids.into_iter().flatten() {
                    self.channels.items.remove(&id);
                    self.leave_output(&id, w, cx);
                }
            }
            _ => self.save_logs(ids, w, cx),
        }
        true
    }

    /// Open a log in an editor. It shows the file, so it grows with the log.
    fn open_log(&mut self, id: Option<&str>, window: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.channels.find(id) else {
            return;
        };
        let (file, label) = (channel.file.clone(), channel.label.clone());
        let Some(files) = &self.channels.files else {
            return;
        };
        let path = match file {
            Some(path) => path,
            // A log that the user made has no file of its own yet.
            None => {
                let path = files.path("", &label, |_| false);
                files.empty(&path);
                files.append(&path, self.channels.text_of(id));
                path
            }
        };
        self.open_log_file(&path, window, w, cx);
    }

    fn open_log_file(&mut self, path: &Path, window: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(files) = &self.channels.files {
            files.wait();
        }
        if !path.exists() {
            return self.message("info", "This log is empty.", cx);
        }
        let placement = Placement {
            preview: Some(false),
            ..Default::default()
        };
        let Some(ix) = self.open_file_as(path, None, false, placement, w, cx) else {
            return;
        };
        if let Some(path) = self.tabs[ix].path().map(Path::to_owned) {
            self.saves.readonly.insert(path, true);
            self.refresh_readonly(ix, cx);
        }
        if window {
            self.command(&Cmd(auxiliary::MOVE), w, cx);
        }
    }

    fn save_logs(&mut self, ids: Vec<Option<String>>, w: &mut Window, cx: &mut Context<Self>) {
        let label = match ids.as_slice() {
            [id] => self.channels.find(id.as_deref()).map(|log| &log.label),
            _ => None,
        };
        let name = label.map_or("output", String::as_str);
        let name = files::file_name(name) + ".log";
        let ask = Ask::new(Kind::Save, self.own_folder()).title("Save Output As");
        let prompt = self.ask_path(ask.name(&name), w, cx);
        cx.spawn_in(w, async move |this, cx| {
            if let Some(path) = prompt.await {
                let _ = this.update(cx, |app, cx| app.write_logs(&ids, &path, cx));
            }
        })
        .detach();
    }

    pub(in crate::workbench) fn write_logs(
        &mut self,
        ids: &[Option<String>],
        path: &Path,
        cx: &mut Context<Self>,
    ) {
        let text = match ids {
            [id] => self.channels.text_of(id.as_deref()),
            ids => {
                let mut sources = vec![];
                for id in ids {
                    let inside = self.channels.find(id.as_deref());
                    match inside.map(|channel| &channel.sources) {
                        Some(inside) if !inside.is_empty() => sources.extend(inside.clone()),
                        _ => sources.push(id.clone()),
                    }
                }
                let mut seen = HashSet::new();
                sources.retain(|id| seen.insert(id.clone()));
                self.channels.merged(&sources, None)
            }
        };
        match fs::write(path, text) {
            Ok(()) => self.message("info", format!("Saved {}", name(path)), cx),
            Err(err) => self.message("error", format!("Cannot save {}. {err}", name(path)), cx),
        }
    }

    fn ask_for_logs(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ask = Ask::new(Kind::File, self.own_folder()).title("Import Log File");
        let prompt = self.ask_paths(ask.label("Import").many(), w, cx);
        cx.spawn_in(w, async move |this, cx| {
            if let Some(paths) = prompt.await {
                let _ = this.update_here(cx, |app, w, cx| app.import_logs(&paths, w, cx));
            }
        })
        .detach();
    }

    pub(in crate::workbench) fn import_logs(
        &mut self,
        paths: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.channels.import(paths) {
            Ok(id) => self.choose_output(Some(id), false, w, cx),
            Err(err) => self.message("error", format!("Cannot import the log. {err}"), cx),
        }
    }

    /// Set the level of a log, or of all logs that show together in it.
    fn set_level(&mut self, id: Option<&str>, level: usize) {
        let Some(channel) = self.channels.find(id) else {
            return;
        };
        let ids = match channel.sources.is_empty() {
            true => vec![id.map(str::to_owned)],
            false => channel.sources.clone(),
        };
        for id in ids {
            match self.channels.native(id.as_deref()) {
                Some(channel) => channel.level = Some(level),
                None => self.send(json!({"type":"outputLevel","id":id,"level":level})),
            }
        }
    }

    /// Logs with a level of their own keep it.
    fn set_base_level(&mut self, level: usize, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.channels.base, level);
        let parts = self.channels.items.values_mut();
        for log in parts
            .filter(|channel| channel.native)
            .chain([&mut self.channels.own])
        {
            if log.level == Some(old) {
                log.level = Some(level);
            }
        }
        self.send(json!({"type":"outputLevel","level":level}));
        cx.notify();
    }

    /// Remember a level for the next start. What had the old one follows.
    fn set_default_level(&mut self, id: Option<String>, level: usize, cx: &mut Context<Self>) {
        let Some(channel) = self.channels.find(id.as_deref()) else {
            return;
        };
        let extension = channel.extension.clone();
        let extension = Some(extension.as_str()).filter(|id| !id.is_empty());
        let old = self.channels.defaults.level(extension);
        self.channels.defaults.set(extension, level);
        let saved = settings::profile().and_then(|dir| self.channels.defaults.write(&dir));
        if let Err(err) = saved {
            return self.message("error", format!("Cannot save the log level. {err}"), cx);
        }
        match extension {
            None if self.channels.base == old => self.set_base_level(level, cx),
            None => {}
            Some(extension) => {
                let logs: Vec<_> = (self.channels.items.iter())
                    .filter(|(_, log)| log.extension == extension && log.level == Some(old))
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in logs {
                    self.set_level(Some(&id), level);
                }
            }
        }
        let logs = extension.map_or("Logs".to_owned(), |id| format!("Logs of {id}"));
        let text = format!("{logs} now start with the level {}.", LEVELS[level]);
        self.message("info", text, cx);
    }

    pub(in crate::workbench) fn output_level(&self) -> Option<&'static str> {
        self.channels.level().map(|level| entries::NAMES[level])
    }

    /// Whether the keyboard is in the filter.
    pub(in crate::workbench) fn filters_output(&self, w: &Window, cx: &App) -> bool {
        self.channels.query.focus_handle(cx).is_focused(w)
    }

    /// Names of the state of the view for the conditions of shortcuts.
    pub(in crate::workbench) fn output_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> Vec<(&'static str, bool)> {
        let [trace, debug, info, warning, error] = self.channels.filter.hidden;
        let channel = self.channels.shown();
        let level = self.channels.level();
        let is_default =
            channel.sources.is_empty() && level == Some(self.channels.default_for(channel));
        vec![
            ("inOutput", self.output_focused(w, cx)),
            ("outputFilterFocus", self.filters_output(w, cx)),
            ("activeLogOutput", channel.sources.is_empty()),
            ("activeLogOutput.isLog", channel.is_log()),
            ("activeLogOutput.levelSettable", level.is_some()),
            ("activeLogOutput.levelIsDefault", is_default),
            ("outputView.scrollLock", self.channels.locked),
            ("output.filter.trace", !trace),
            ("output.filter.debug", !debug),
            ("output.filter.info", !info),
            ("output.filter.warning", !warning),
            ("output.filter.error", !error),
        ]
    }

    /// Escape and Down in the filter.
    pub(in crate::workbench) fn output_key(
        &mut self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let query = &self.channels.query;
        if key.modifiers != Default::default()
            || !query.focus_handle(cx).is_focused(w)
            || query.read(cx).is_composing()
        {
            return false;
        }
        match key.key.as_str() {
            "escape" if !self.channels.filter.text.is_empty() => self.log_command(CLEAR, w, cx),
            "escape" | "down" | "enter" => {
                self.choose_output(self.channels.selected.clone(), false, w, cx)
            }
            _ => return false,
        }
        true
    }

    /// Which levels show, below the button of the filter.
    pub(in crate::workbench) fn output_levels(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hidden = self.channels.filter.hidden;
        let mut menu = NativeMenu::new();
        for (level, id) in TOGGLES.into_iter().enumerate() {
            menu = menu.menu_with_check(LEVELS[level + 1], !hidden[level], Box::new(Cmd(id)));
        }
        menu.show(position, w, cx);
    }

    pub(in crate::workbench) fn output_menu(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let item = |menu: NativeMenu, title: &'static str, id| menu.menu(title, Box::new(Cmd(id)));
        let mut menu = NativeMenu::new();
        menu = item(menu, "Open Output in Editor", EDITOR);
        menu = item(menu, "Open Output in New Window", WINDOW).separator();
        menu = item(menu, "Save Output As…", SAVE);
        menu = item(menu, "Export Logs…", EXPORT);
        menu = item(menu, "Import Log…", IMPORT).separator();
        menu = item(menu, "Add Compound Log…", ADD);
        if self.channels.items.values().any(|channel| channel.user) {
            menu = item(menu, "Remove Output…", REMOVE);
        }
        menu = item(menu.separator(), "Set Log Level…", LEVEL);
        menu = item(menu, "Open Logs Folder", FOLDER);
        menu.show(position, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_one_row() {
        for id in ALL.into_iter().chain(TOGGLES) {
            let rows = COMMANDS.iter().filter(|entry| entry.0 == id);
            assert_eq!(rows.count(), 1, "{id}");
        }
    }
}
