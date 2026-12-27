//! A window with a folder of another computer. An extension of this computer
//! says how to reach it. Files come over the connection, so an editor opens
//! as soon as its file is here. What doesn't work there yet says so, and never
//! uses this computer instead.
use super::*;
use crate::{
    disk,
    host::remote::Resolved,
    remote::{
        self, known,
        link::{self, Link},
    },
};

use std::sync::Arc;

mod begin;
mod changes;
mod code;
pub(super) mod extensions;
pub(super) mod menu;
mod mounts;
mod ports;
pub(super) mod search;
pub(super) mod settings;
pub(super) mod shells;
pub(super) mod way;

pub(super) const NOT_YET: &str = "This doesn't work in a folder of another computer yet.";

#[derive(Default)]
pub(super) struct State {
    /// The user trusts the folder over there. Nothing here follows from that.
    pub trusted: bool,
    /// The question comes once it is clear that the computer can be reached.
    pub asks_for_trust: bool,
    link: Option<Arc<Link>>,
    events: Option<Task<()>>,
    pub state: Option<link::State>,
    /// Nobody has said yet where the server listens. This counts the tries.
    asked: Option<u64>,
    /// It was connected before.
    reached: bool,
    /// Changes the message about the next try.
    countdown: Option<Task<()>>,
    watching: Option<Task<()>>,
    /// What this link watches.
    watched: Option<Vec<link::Watched>>,
    /// The Explorer has to read some folders again.
    stale: bool,
    pub git: source_control::GitChanges,
    /// Which settings of the folder count here.
    settings: Vec<(PathBuf, u64)>,
    /// They are on their way to the other computer.
    sends: std::collections::BTreeSet<PathBuf>,
    /// Nobody has heard of changes since another link went away.
    missed: bool,
    /// Until the window looks at everything once more.
    settles: u8,
    /// Which file the user wanted last.
    turn: u64,
    /// The home folder of the user over there.
    pub home: Option<PathBuf>,
    /// The settings of the user over there.
    machine: Option<PathBuf>,
    /// The editors of the last session, until their files are here.
    pub earlier: Option<session::Earlier>,
    /// Somebody has looked whether the folder is there.
    looked: bool,
    /// Counts what the link says about the connection.
    news: u64,
    /// The file of the workspace has named its folders.
    has_folders: bool,
    /// Whether the folder is new here, until somebody can look for workspace
    /// files in it.
    pub finds: Option<bool>,
    /// How many dialogs have asked for a path.
    pub dialogs: u64,
    /// The next one is about files of this computer, and the user knows it.
    pub only_here: bool,
    extensions: extensions::Extensions,
    shells: shells::Known,
    questions: search::Questions,
    /// Counts the connections. Each has its own process.
    links: u64,
    mounts: mounts::Mounts,
}

/// How far the way to the other computer is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Reach {
    Opening,
    Here,
    Again,
    Lost,
}

impl State {
    /// The way to the other computer breaks down on this side. The result
    /// keeps the next try from starting the extension host again. That would
    /// end the server of a workflow, and the real ones go on.
    #[cfg(feature = "smoke")]
    pub fn crash(&self) -> impl FnOnce(&mut Self) + use<> {
        self.link.as_ref().unwrap().crash();
        let started = self.extensions.started.clone();
        |state| state.extensions.started = started
    }

    pub fn reach(&self) -> Reach {
        match &self.state {
            Some(link::State::Connected { .. }) => Reach::Here,
            Some(link::State::Failed { .. }) => Reach::Lost,
            _ if self.reached => Reach::Again,
            _ => Reach::Opening,
        }
    }
}

/// What a command needs that doesn't work in such a window yet.
fn lacks(id: &str) -> Option<&'static str> {
    use file_commands as files;
    Some(match id {
        files::REVEAL | files::REVEAL_ACTIVE => files::REVEAL_TITLE,
        files::NEW_WINDOW => "A window for one file",
        files::TERMINAL | files::CONSOLE => "A window with another terminal app",
        _ => return None,
    })
}

/// Whether a command is about a shell that is open already.
fn needs_shell(id: &str) -> bool {
    let name = id.strip_prefix("workbench.action.terminal.");
    let starts_one = |name: &str| name.starts_with("new") || name == "splitInActiveWorkspace";
    id == "terminal" || name.is_some_and(|name| !starts_one(name))
}

/// The same for a folder that an extension provides.
fn lacks_virtual(id: &str) -> Option<&'static str> {
    let starts = |starts: &[&str]| starts.iter().any(|start| id.starts_with(start));
    Some(match id {
        terminals::profiles::local::NEW => return None,
        file_commands::SHELL | "terminalNew" | "terminal" => "A terminal",
        file_commands::FIND => "Search",
        // The list of files is missing.
        file_commands::COMPARE_WITH => "Comparing with a file from a list",
        id if super::ports::handles(id) => "Port forwarding",
        _ if starts(&["workbench.action.terminal."]) => "A terminal",
        _ if starts(&["workbench.action.tasks."])
            || id.ends_with("Task")
            || id.ends_with("Tasks") =>
        {
            "A task"
        }
        _ if starts(&["workbench.action.debug.", "debug.", "editor.debug."]) => "A debugger",
        _ if starts(&["testing."]) => "Testing",
        _ if starts(&["git."]) => "Git",
        _ if starts(&[
            "search.",
            "workbench.action.findInFiles",
            "workbench.action.replaceInFiles",
        ]) =>
        {
            "Search"
        }
        _ => return lacks(id),
    })
}

impl Workbench {
    pub(super) fn authority(&self) -> Option<&str> {
        self.workspace.project.authority()
    }

    /// What kind of place the other computer is, such as `ssh-remote`.
    pub(super) fn remote_name(&self) -> &str {
        let authority = self.authority().unwrap_or_default();
        authority.split('+').next().unwrap_or_default()
    }

    /// The state of the connection in conditions. They don't tell a lost one
    /// from one that comes back.
    pub(super) fn connection_word(&self) -> &'static str {
        if self.authority().is_none() {
            return "";
        }
        match self.distant.reach() {
            Reach::Opening => "initializing",
            Reach::Here => "connected",
            Reach::Again | Reach::Lost => "disconnected",
        }
    }

    /// Reach the computer that has the folder of this window.
    pub(super) fn connect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(authority) = self.authority() else {
            return;
        };
        let (link, events) = match Link::start(authority) {
            Ok(started) => started,
            Err(error) => return self.message("error", format!("{error:#}"), cx),
        };
        self.distant.missed = self.distant.link.replace(link).is_some();
        self.distant.links += 1;
        self.distant.watched = None;
        self.distant.extensions.asked = false;
        self.distant.events = Some(cx.spawn_in(w, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let told = this.update_here(cx, |app, w, cx| app.link_event(event, w, cx));
                if told.is_err() {
                    break;
                }
            }
        }));
        self.workspace.refresh();
    }

    fn link_event(&mut self, event: link::Event, w: &mut Window, cx: &mut Context<Self>) {
        match event {
            link::Event::Address { attempt } => {
                self.distant.asked = Some(attempt);
                if self.host.is_some() || !self.start_host(w, cx) {
                    self.ask_for_address();
                }
            }
            link::Event::Listed => self.workspace.refresh(),
            link::Event::Changed(changes) => self.changed_there(&changes, w, cx),
            link::Event::Unwatched(text) => self.unwatched_there(&text, cx),
            link::Event::Printed { host, port } => {
                self.send(json!({"type": "portPrinted", "host": host, "port": port}));
            }
            link::Event::Code { request, order } => self.code_there(request, order, w, cx),
            link::Event::Log(text) => self.log(text),
            link::Event::State(state) => self.link_state(state, w, cx),
        }
        cx.notify();
    }

    /// Much needs the folders of the window. If only a file over there knows
    /// them, it comes first.
    fn link_state(&mut self, state: link::State, w: &mut Window, cx: &mut Context<Self>) {
        self.distant.news += 1;
        let news = self.distant.news;
        let connected = matches!(state, link::State::Connected { .. });
        let Some(file) = self.workspace_file_there().filter(|_| connected).cloned() else {
            return self.follow_state(state, w, cx);
        };
        cx.spawn_in(w, async move |this, cx| {
            disk::kept::keep(disk::load(file, settings::MOST).await);
            let _ = this.update_here(cx, |app, w, cx| {
                if app.distant.news == news {
                    app.find_folders(w, cx);
                    app.follow_state(state, w, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn follow_state(&mut self, state: link::State, w: &mut Window, cx: &mut Context<Self>) {
        let authority = self.authority().unwrap_or_default().to_owned();
        if let link::State::Connected {
            home,
            system,
            settings,
            ..
        } = &state
        {
            let is_windows = system.as_deref().map(|system| system == "Windows");
            self.settings.crlf_there = is_windows.or(self.settings.crlf_there);
            let home = home
                .as_deref()
                .and_then(|home| remote::path(&authority, home));
            self.distant.home = home.or(self.distant.home.take());
            let machine = settings.as_deref();
            let machine = machine.and_then(|file| remote::path(&authority, file));
            self.distant.machine = machine.or(self.distant.machine.take());
            // Much can have happened meanwhile.
            if let Some(everything) = remote::path(&authority, "/") {
                known::outdated_below(&everything);
            }
            self.workspace.refresh();
            self.log(format!("Connected to {authority}."));
            remote::code::release_left(&authority);
            if std::mem::take(&mut self.distant.missed) {
                self.look_at_files(|_| true, w, cx);
            }
            self.load_settings(cx);
            self.look_at_folder(w, cx);
            self.restore_there(w, cx);
            self.ask_for_extensions(w, cx);
            self.attach_terminals(cx);
        }
        if matches!(state, link::State::Failed { .. }) {
            if self.has_cut() {
                self.distant.state = Some(state);
                return self.connect_again(w, cx);
            }
            self.drop_waiting_shells(w, cx);
            self.lose_searches();
            // Nothing has run over there before.
            if self.distant.reached {
                self.lose_extensions();
            }
        }
        self.tell_connection(&state, cx);
        let connected = matches!(state, link::State::Connected { .. });
        self.distant.reached |= connected;
        self.distant.state = Some(state);
        self.distant.settles = 0;
        if connected {
            self.distant.settles = changes::SETTLES;
            self.refresh_folder_tasks(cx);
            self.refresh_recommendations(cx);
            self.ask_for_shells(w, cx);
            self.ask_git_again(cx);
        }
    }

    /// Ask the extension that knows the other computer. A new extension host
    /// hears the question again.
    pub(super) fn ask_for_address(&self) {
        let (Some(attempt), Some(link)) = (self.distant.asked, &self.distant.link) else {
            return;
        };
        if self.host.is_none() {
            let text = "No extension is running that could find it.";
            let error = json!({"code": "NotAvailable", "text": text});
            return link.answer_address(json!({"attempt": attempt, "error": error}));
        }
        self.send(
            json!({"type": "resolveAuthority", "authority": link.authority,
            "attempt": attempt}),
        );
    }

    pub(super) fn authority_resolved(&mut self, resolved: Resolved) {
        if let Some(link) = &self.distant.link
            && self.distant.asked == Some(resolved.attempt)
        {
            self.distant.asked = None;
            link.answer_address(resolved.into());
        }
    }

    /// Say that something doesn't work here, if this folder is on another
    /// computer.
    pub(super) fn is_distant(&mut self, what: &str, cx: &mut Context<Self>) -> bool {
        match remote::here(&self.workspace.root, what) {
            Ok(()) => false,
            Err(error) => {
                self.message("info", error.to_string(), cx);
                true
            }
        }
    }

    /// Whether a command has to wait for a later version.
    pub(super) fn distant_refuses(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let lacks = if self.is_virtual() {
            // There can be shells of this computer.
            if self.current_terminal_id().is_some() && needs_shell(id) {
                return false;
            }
            lacks_virtual
        } else {
            lacks
        };
        self.is_off_disk() && lacks(id).is_some_and(|what| self.is_distant(what, cx))
    }

    /// The same for a command about files in a virtual folder, while other
    /// folders of the window are on a disk.
    pub(super) fn files_refuse(
        &mut self,
        id: &str,
        paths: &[PathBuf],
        cx: &mut Context<Self>,
    ) -> bool {
        // There is a list of files here.
        if self.is_off_disk() || id == file_commands::COMPARE_WITH {
            return false;
        }
        let virtual_one = |path: &&PathBuf| remote::provided::key(path).is_some();
        let refused = (paths.iter().find(virtual_one))
            .zip(lacks_virtual(id))
            .and_then(|(path, what)| remote::here(path, what).err());
        if let Some(error) = &refused {
            self.message("info", error.to_string(), cx);
        }
        refused.is_some()
    }

    /// Some dialogs only know this computer. A new file would silently end up
    /// here.
    pub(super) fn ask_to_save_here(
        &self,
        ask: file_dialogs::Ask,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> file_dialogs::Paths {
        let why = match self.is_virtual() {
            true => {
                "This dialog can't save in a virtual folder yet. Create the file in the Explorer instead to keep it there."
            }
            false => {
                "This dialog can't save in a folder of another computer yet. Create the file in the Explorer instead to keep it there."
            }
        };
        let question = w.ask(
            PromptLevel::Info,
            "Save this file on this computer?",
            Some(why),
            &["Save on This Computer", "Cancel"],
            cx,
        );
        let (answer, reply) = async_channel::bounded(1);
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(question.await, Ok(0)) {
                return;
            }
            let paths = this.update_here(cx, |app, w, cx| app.ask_paths(ask, w, cx));
            if let Ok(paths) = paths
                && let Some(paths) = paths.await
            {
                let _ = answer.send(paths).await;
            }
        })
        .detach();
        Box::pin(async move { reply.recv().await.ok() })
    }

    /// Bring the file here first if it is on another computer. Then this runs
    /// again and finds it.
    pub(super) fn loads_first(
        &mut self,
        path: &Path,
        position: Option<Pos>,
        auto: bool,
        placement: &host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let file = path.to_owned();
        self.loads_for(path, placement, w, cx, move |app, placement, w, cx| {
            app.open_file_as(&file, position, auto, placement, w, cx);
        })
    }

    /// Whether the file has to come first. `act` opens it then, unless the user
    /// has gone on to another one.
    pub(super) fn loads_for(
        &mut self,
        path: &Path,
        placement: &host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, host::Placement, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        if !self.is_away(path) {
            return false;
        }
        let state = &mut self.distant;
        state.turn += !placement.background as u64;
        let turn = state.turn;
        let limit = self.bytes_to_open(path);
        let mut placement = placement.clone();
        self.loads_then(path, limit, w, cx, move |app, w, cx| {
            if app.distant.turn != turn && !placement.background {
                // The user has gone on to another file.
                if placement.preview == Some(true) {
                    return;
                }
                placement.background = true;
            }
            act(app, placement, w, cx);
        })
    }

    /// Whether a place has to wait for its file. `act` goes there then, unless
    /// the user has gone on to another one.
    pub(super) fn goes_later(
        &mut self,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        let placement = host::Placement {
            preview: Some(true),
            ..Default::default()
        };
        self.loads_for(path, &placement, w, cx, move |app, _, w, cx| {
            act(app, w, cx)
        })
    }

    /// The user went to an open file. One that is still on its way stays away.
    pub(super) fn went_on(&mut self) {
        self.distant.turn += 1;
    }

    /// How much of a file an editor needs. Viewers and players read their files
    /// themselves.
    pub(super) fn bytes_to_open(&self, path: &Path) -> u64 {
        match self.media_kind(path) {
            Some(_) => 0,
            None => self.most_bytes(path),
        }
    }

    /// Whether a file has to come before its text can show. It can come again
    /// for another encoding, and after a page that keeps only bytes.
    pub(super) fn waits_for(&self, path: &Path, again: bool) -> bool {
        remote::is(path) && !disk::is_loaded(path) && (again || self.text_at(path).is_none())
    }

    /// Whether a file of another computer has to come before an editor can open.
    pub(super) fn is_away(&self, path: &Path) -> bool {
        remote::is(path) && !disk::is_loaded(path) && self.key_index(path).is_none()
    }

    /// Whether something has to wait until a file is here. It can read the
    /// file then.
    pub(super) fn loads_then(
        &mut self,
        path: &Path,
        limit: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        if !remote::is(path) || disk::is_loaded(path) {
            return false;
        }
        let path = path.to_owned();
        let own = self.has_way_to(&path);
        cx.spawn_in(w, async move |this, cx| {
            let Some(file) = Self::bring(&this, &path, limit, own, cx).await else {
                return;
            };
            let _ = this.update_here(cx, |app, w, cx| {
                disk::with(file, || act(app, w, cx));
            });
        })
        .detach();
        true
    }

    /// A file, also if the window gets another connection meanwhile.
    async fn bring(
        this: &gpui::WeakEntity<Self>,
        path: &Path,
        limit: u64,
        own: bool,
        cx: &mut gpui::AsyncWindowContext,
    ) -> Option<disk::Loaded> {
        loop {
            let links = this.read_with(cx, |app, _| app.distant.links).ok()?;
            let file = disk::load(path.to_owned(), limit).await;
            if !(own && file.is_cut_off() && Self::goes_on(this, path, links, cx).await) {
                return Some(file);
            }
        }
    }

    /// Go on once all these files are here. `act` hears whether the user has
    /// gone on to another one meanwhile.
    pub(super) fn with_files(
        &mut self,
        paths: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let away: Vec<_> = paths.iter().filter(|path| self.is_away(path)).collect();
        self.gather(away, w, cx, act);
    }

    /// The same for files that have to be as they are over there now, also if
    /// a tab shows them.
    pub(super) fn with_newest(
        &mut self,
        paths: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let away = paths.iter();
        let away = away.filter(|path| remote::is(path) && !disk::is_loaded(path));
        self.gather(away.collect(), w, cx, |app, _, w, cx| act(app, w, cx));
    }

    fn gather(
        &mut self,
        away: Vec<&PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let away: Vec<_> = (away.into_iter())
            .map(|path| {
                let (path, limit) = (path.clone(), self.bytes_to_open(path));
                let own = self.has_way_to(&path);
                cx.spawn_in(w, async move |this, cx| {
                    Self::bring(&this, &path, limit, own, cx).await
                })
            })
            .collect();
        if away.is_empty() {
            return act(self, false, w, cx);
        }
        self.distant.turn += 1;
        let turn = self.distant.turn;
        cx.spawn_in(w, async move |this, cx| {
            let mut files = vec![];
            for file in away {
                files.extend(file.await);
            }
            let _ = this.update_here(cx, |app, w, cx| {
                let went_on = app.distant.turn != turn;
                disk::with_all(files, || act(app, went_on, w, cx));
            });
        })
        .detach();
    }

    /// After a connection has ended: whether the window gets the next one by
    /// itself, as it does after it has cut the old one.
    async fn goes_on(
        this: &gpui::WeakEntity<Self>,
        path: &Path,
        before: u64,
        cx: &mut gpui::AsyncWindowContext,
    ) -> bool {
        loop {
            let state = this.read_with(cx, |app, _| (app.reach_of(path), app.distant.links));
            match state {
                Ok((Reach::Here, links)) if links != before => return true,
                Ok((Reach::Lost, _)) | Err(_) => return false,
                Ok(_) => {}
            }
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_would_use_this_computer_is_refused() {
        for (id, what) in [
            (file_commands::REVEAL, file_commands::REVEAL_TITLE),
            (file_commands::CONSOLE, "A window with another terminal app"),
        ] {
            assert_eq!(lacks(id), Some(what), "{id}");
        }
        for id in [
            file_commands::COPY_PATH,
            file_commands::COMPARE,
            file_commands::COMPARE_WITH,
            file_commands::OPEN_WITH,
            "openWith",
            "git.commit",
            "save",
            "explorer.file",
            "new",
            "terminalNew",
            "runTask",
            "debug.start",
            "testing.runAll",
            FORWARD_PORT,
            "addFolder",
            "saveWorkspaceAs",
            projects::commands::REMOVE,
            tasks::CONFIGURE,
            tasks::DEFAULT_BUILD,
            tasks::MANAGE,
            file_commands::SHELL,
            file_commands::FIND,
            "workbench.action.findInFiles",
            "search.action.replaceAll",
            local_history::FIND,
            local_history::CREATE,
        ] {
            assert_eq!(lacks(id), None, "{id}");
        }
        for (id, what) in [
            ("addFolder", None),
            ("openWith", None),
            ("save", None),
            (
                file_commands::COMPARE_WITH,
                Some("Comparing with a file from a list"),
            ),
            ("runTask", Some("A task")),
            (tasks::CONFIGURE, Some("A task")),
            ("debug.start", Some("A debugger")),
            ("testing.runAll", Some("Testing")),
            (FORWARD_PORT, Some("Port forwarding")),
            ("workbench.action.findInFiles", Some("Search")),
            (file_commands::FIND, Some("Search")),
            (file_commands::SHELL, Some("A terminal")),
            ("git.commit", Some("Git")),
        ] {
            assert_eq!(lacks_virtual(id), what, "{id}");
        }
        for (name, needs) in [
            ("kill", true),
            ("split", true),
            ("clear", true),
            ("new", false),
            ("newWithCwd", false),
            ("splitInActiveWorkspace", false),
        ] {
            let id = format!("workbench.action.terminal.{name}");
            assert_eq!(needs_shell(&id), needs, "{id}");
        }
        assert!(needs_shell("terminal") && !needs_shell("terminalNew"));
    }
}
