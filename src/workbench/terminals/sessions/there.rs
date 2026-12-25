//! Shells of another computer that outlive their window. The server there
//! keeps the programs, and knows where the window had them. So the next one
//! finds them even if this one stops without a word.
use super::*;
use crate::{
    remote::shells::{Kept, Program},
    workbench::terminals::label::Face,
};

/// A program over there that no window shows.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Found {
    process: u64,
    pid: u32,
    title: String,
    /// Somebody has chosen the title.
    named: bool,
    icon: Option<String>,
    color: Option<String>,
    /// Where it is, and the name of its last window, as they are over there.
    folder: String,
    workspace: String,
    /// The scripts of the shell sign their reports with it.
    secret: String,
    /// Its part of the group.
    width: f32,
}

/// What stood side by side.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(in crate::workbench) struct Group {
    selected: Option<u64>,
    terminals: Vec<Found>,
}

/// The number of a program in the place of one that a shell had here. Those
/// never get so high.
fn stand_in(process: u64) -> u64 {
    u64::MAX - process
}

impl Places {
    /// `editors` have the numbers of their shells here and over there.
    fn of_groups(groups: &[Group], editors: &[(u64, Option<u64>)]) -> Self {
        let old = |process: u64| {
            let editor = editors.iter().find(|(_, known)| *known == Some(process));
            editor.map_or_else(|| stand_in(process), |(old, _)| *old)
        };
        let slots = |group: &Group| {
            let all = group.terminals.iter();
            all.map(|found| (old(found.process), found.width)).collect()
        };
        Self {
            groups: groups.iter().map(slots).collect(),
            selected: groups.iter().find_map(|group| group.selected).map(old),
        }
    }
}

/// How the server gets to know a shell.
#[derive(Clone, PartialEq, Serialize)]
struct Slot {
    process: u64,
    width: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

#[derive(Clone, PartialEq, Serialize)]
struct Told {
    #[serde(skip_serializing_if = "Option::is_none")]
    selected: Option<u64>,
    terminals: Vec<Slot>,
}

/// What this window knows about shells that others can have.
#[derive(Default)]
pub(super) struct Far {
    /// Those of the last start, until the computer is there.
    pub saved: Option<Saved>,
    /// The shells of the last window are here, as far as there are any.
    pub recalled: bool,
    /// What the server knows.
    told: Vec<Told>,
    /// How it calls the shells of this window.
    processes: BTreeMap<u64, u64>,
    /// Those in the list to choose from.
    offered: Vec<Found>,
}

impl Workbench {
    /// Whether the shells of the last window are still to come.
    pub(in crate::workbench) fn awaits_shells(&self) -> bool {
        self.authority().is_some()
            && !self.terminals.sessions.far.recalled
            && self.persists_shells()
            && self.uses_own_shells()
    }

    /// Whether only the server knows about them.
    pub(in crate::workbench) fn asks_for_groups(&self) -> bool {
        self.awaits_shells() && self.terminals.sessions.far.saved.is_none()
    }

    /// How the server calls a shell of this window.
    pub(in crate::workbench) fn process_of_shell(&self, number: u64) -> Option<u64> {
        let far = &self.terminals.sessions.far;
        far.processes.get(&number).copied()
    }

    /// The shells of that computer are known now, and those of the last
    /// window come first.
    pub(in crate::workbench) fn recall_shells_there(
        &mut self,
        groups: Vec<Group>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.awaits_shells() {
            return;
        }
        self.terminals.sessions.far.recalled = true;
        match self.terminals.sessions.far.saved.take() {
            Some(saved) => {
                self.forget_stored_shells();
                self.revive_shells(saved, w, cx);
            }
            None => {
                let earlier = self.distant.earlier.as_ref();
                let editors: Vec<_> = earlier.into_iter().flat_map(|all| all.shells()).collect();
                let places = Places::of_groups(&groups, &editors);
                let numbers = places.groups.iter().flatten().map(|(old, _)| *old);
                let numbers: Vec<_> = numbers.collect();
                let all = groups.iter().flat_map(|group| &group.terminals);
                for (old, found) in numbers.into_iter().zip(all) {
                    match self.follow_shell(found, w, cx) {
                        Ok(now) => {
                            self.terminals.sessions.back.insert(old, now);
                        }
                        Err(error) => self.log(format!("Could not go on with a shell. {error:#}")),
                    }
                }
                self.terminals.sessions.places = places;
            }
        }
    }

    /// Go on with a program that no window shows.
    fn follow_shell(
        &mut self,
        found: &Found,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Id> {
        let root = self.workspace.project.shell_folder(0);
        let root = root.context("Folder unavailable.")?;
        // Nobody knows with which profile it began.
        let (choice, usual, _) = self.resolve_there(&root.path, None)?;
        let program = Program {
            path: Some(found.title.clone()),
            ..Default::default()
        };
        let mut start = self.start_there(&root, None, program)?;
        start.found = true;
        start.order.kept = Some(Kept {
            process: found.process,
            pid: found.pid,
        });
        start.order.scripts = !found.secret.is_empty();
        start.order.secret.clone_from(&found.secret);
        let mut added = self.added(&root.path);
        added.moved = true;
        let shell = Shell {
            terminal: Terminal::open_there(&start, None, w, cx),
            face: Face {
                name: found.named.then(|| found.title.clone()),
                icon: found.icon.clone().or(usual.icon),
                color: found.color.clone(),
                ..Default::default()
            },
            choice,
            root: root.path,
            added,
        };
        Ok(self.adopt_shell(shell, w, cx))
    }

    /// A shell of the last start begins again below its text, unless its
    /// program still runs.
    pub(super) fn revive_there(
        &mut self,
        old: Old,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Shell> {
        let project = &self.workspace.project;
        let root = project.folders.iter().find(|root| root.path == old.root);
        let root = root.cloned().or_else(|| project.shell_folder(0));
        let root = root.context("Folder unavailable.")?;
        let choice = self.profile_named(old.profile.as_deref())?;
        let (choice, face, program) = self.resolve_there(&root.path, choice)?;
        let mut start = self.start_there(&root, old.folder.as_deref(), program)?;
        (start.order.keeps, start.order.anywhere) = (true, true);
        start.order.kept = old.kept;
        Ok(Shell {
            terminal: Terminal::open_there(&start, Some(old.past), w, cx),
            face,
            choice,
            added: self.added(&root.path),
            root: root.path,
        })
    }

    /// Keep the server up to date about where the shells are, and how they
    /// are called.
    pub(in crate::workbench) fn arrange_shells_there(&mut self, cx: &App) {
        if !self.terminals.sessions.far.recalled || !self.persists_shells() {
            return;
        }
        let Some(link) = self.connection() else {
            return;
        };
        let mut processes = BTreeMap::new();
        let mut slot = |id: Id, width: f32| {
            let (Id::Shell(number), pane) = (id, self.terminals.panes.get(&id)?) else {
                return None;
            };
            let process = pane.terminal.read(cx).kept()?.process;
            processes.insert(number, process);
            Some(Slot {
                process,
                width,
                name: pane.face.name.clone(),
                title: pane.face.label.title.clone(),
                icon: pane.face.icon.clone(),
                color: pane.face.color.clone(),
            })
        };
        let layout = &self.terminals.layout;
        let mut groups = vec![];
        for group in &layout.groups {
            let chosen = group.iter().any(|one| Some(one.id) == layout.selected);
            let own = group.iter().filter_map(|one| slot(one.id, one.width));
            let terminals: Vec<_> = own.collect();
            let selected = layout.selected.filter(|_| chosen);
            groups.push((selected, terminals));
        }
        for tab in &self.tabs {
            if let Tab::Terminal(page) = tab {
                groups.push((None, slot(page.terminal_id(), 1.).into_iter().collect()));
            }
        }
        let number = |id: Id| match id {
            Id::Shell(number) => processes.get(&number).copied(),
            _ => None,
        };
        let groups = groups.into_iter().map(|(selected, terminals)| Told {
            selected: selected.and_then(number),
            terminals,
        });
        let groups: Vec<_> = groups.filter(|group| !group.terminals.is_empty()).collect();
        let far = &mut self.terminals.sessions.far;
        far.processes = processes;
        if far.told == groups {
            return;
        }
        far.told.clone_from(&groups);
        let mut layout = self.owner_of_shells();
        layout["groups"] = json!(groups);
        // Nobody waits for the answer.
        drop(link.ask("arrange", &self.workspace.root, layout, None));
    }

    /// The program goes on, and any window with this computer can have it.
    pub(super) fn detach_there(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.connection().is_none() {
            return self.message("error", self.unconnected(), cx);
        }
        self.arrange_shells_there(cx);
        if let Some(pane) = self.remove_terminal(id, true, w, cx) {
            pane.terminal.read(cx).let_go();
        }
        self.title(w);
    }

    pub(super) fn ask_session_there(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shells_first(w, cx, Self::ask_session_there) {
            return;
        }
        let Some(link) = self.connection() else {
            return self.message("error", self.unconnected(), cx);
        };
        let answer = link.ask("sessions", &self.workspace.root, Value::Null, None);
        cx.spawn_in(w, async move |this, cx| {
            let Ok(answer) = answer.recv().await else {
                return;
            };
            let found = answer.map_err(anyhow::Error::from);
            let found = found.and_then(|found| Ok(serde_json::from_value(found.value)?));
            let _ = this.update_here(cx, |app, w, cx| match found {
                Ok(found) => app.offer_sessions(found, w, cx),
                Err(error) => {
                    let text = format!("Could not ask for the terminals there. {error:#}");
                    app.message("error", text, cx);
                }
            });
        })
        .detach();
    }

    fn offer_sessions(&mut self, found: Vec<Found>, w: &mut Window, cx: &mut Context<Self>) {
        let rows = found.iter().map(|found| Row {
            title: found.title.clone(),
            detail: format!("{} · {} ⸱ {}", found.pid, found.workspace, found.folder),
            group: None,
            text: String::new(),
            other: Some(Id::Shell(found.process)),
        });
        let rows = rows.collect();
        self.terminals.sessions.far.offered = found;
        self.show_sessions(rows, w, cx);
    }

    pub(super) fn attach_shell_there(
        &mut self,
        process: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offered = std::mem::take(&mut self.terminals.sessions.far.offered);
        let Some(found) = offered.iter().find(|found| found.process == process) else {
            return;
        };
        match self.follow_shell(found, w, cx) {
            Ok(id) => {
                self.show_shell(id, self.usual_place(), w, cx);
                self.title(w);
            }
            Err(error) => {
                self.message("error", format!("Could not start terminal. {error}"), cx);
            }
        }
    }

    /// Whose shells these are, for the server.
    pub(in crate::workbench) fn owner_of_shells(&self) -> Value {
        let project = &self.workspace.project;
        let root = project.shell_folder(0).map(|folder| folder.path);
        let root = root.as_deref().and_then(crate::remote::there);
        let mut owner = json!({ "root": root });
        if let Some(window) = &project.window {
            owner["window"] = json!(window);
        }
        owner
    }
}

#[cfg(feature = "smoke")]
pub(in crate::workbench) mod probe {
    use super::*;

    /// Whether the server knows the shells as they are now.
    pub fn is_arranged(app: &Workbench) -> bool {
        let told = app.terminals.sessions.far.told.iter();
        let told = told.map(|group| group.terminals.len()).sum::<usize>();
        told > 0 && told == app.terminals.panes.len()
    }

    /// The window is about to stop without a word to the server.
    pub fn lose(app: &Workbench, cx: &App) {
        for term in app.terminals.all() {
            term.read(cx).let_go();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_tells_the_places() {
        let groups = json!([
            {"terminals": [
                {"process": 3, "pid": 30, "title": "node", "named": false, "folder": "/work", "workspace": "work", "width": 0.25},
                {"process": 4, "pid": 40, "title": "Mine", "named": true, "icon": "star", "folder": "/", "workspace": "work", "width": 0.75},
            ], "selected": 4},
            {"terminals": [{"process": 5, "pid": 50, "title": "sh", "named": false, "folder": "/", "workspace": "work", "width": 1}]},
        ]);
        let groups: Vec<Group> = serde_json::from_value(groups).unwrap();
        let places = Places::of_groups(&groups, &[(7, Some(5)), (8, None)]);
        let [three, four] = [3, 4].map(stand_in);
        assert_eq!(
            places.groups,
            [vec![(three, 0.25), (four, 0.75)], vec![(7, 1.)]]
        );
        assert_eq!(places.selected, Some(four));
        assert_eq!(
            (groups[0].terminals[1].pid, groups[0].terminals[1].named),
            (40, true)
        );
    }
}
