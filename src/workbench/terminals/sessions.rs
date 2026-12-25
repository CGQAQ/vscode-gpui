//! Shells that outlive their window. A reload gives them to the next workbench
//! as they are. The next start opens new ones in the same places, below the
//! text of the old ones. And a shell can leave its window by itself, to go on
//! in the same one or in another one later.
use super::{
    commands::{Kind, Row},
    profiles::{Selection, Shell},
    *,
};
use crate::{
    terminal::Past,
    workbench::{session::Store, source_control::helper::Desk, windows::Next},
};
use anyhow::Result;
use gpui::{App, Global, WindowId};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};

const FILE: &str = "terminals.json";

/// The groups of the panel, with the numbers that the shells had there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Places {
    groups: Vec<Vec<(u64, f32)>>,
    selected: Option<u64>,
}

impl Places {
    fn of(layout: &Layout) -> Self {
        let number = |id| match id {
            Id::Shell(number) => Some(number),
            _ => None,
        };
        let groups = layout.groups.iter().map(|group| {
            let slots = group.iter();
            let slots = slots.filter_map(|slot| Some((number(slot.id)?, slot.width)));
            slots.collect::<Vec<_>>()
        });
        Self {
            groups: groups.filter(|group| !group.is_empty()).collect(),
            selected: layout.selected.and_then(number),
        }
    }

    /// The same groups with the shells as they are called now.
    fn groups(&self, now: &BTreeMap<u64, Id>) -> Vec<Vec<(Id, f32)>> {
        let groups = self.groups.iter().map(|group| {
            let slots = group.iter();
            let slots = slots.filter_map(|(old, width)| Some((*now.get(old)?, *width)));
            slots.collect()
        });
        groups.collect()
    }
}

/// A shell that ends with its window. Never keep a command line here: only the
/// settings of the person may say what runs at the next start.
#[derive(Serialize, Deserialize)]
struct Old {
    id: u64,
    profile: Option<String>,
    /// The workspace folder, and where the shell was.
    root: PathBuf,
    folder: Option<PathBuf>,
    name: Option<String>,
    icon: Option<String>,
    color: Option<String>,
    past: Past,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    shells: Vec<Old>,
    places: Places,
}

#[derive(Default)]
pub(super) struct Sessions {
    /// For the next start, once this window is about to go.
    leaving: Option<Saved>,
    /// Another workbench of this window takes the shells.
    stays: bool,
    /// The shells that came back, by the numbers that they had.
    back: BTreeMap<u64, Id>,
    places: Places,
}

/// Shells on their way to the next workbench of a window.
#[derive(Default)]
struct Moving(HashMap<WindowId, Moved>);

struct Moved {
    shells: Vec<(u64, Shell)>,
    places: Places,
    desk: Option<Desk>,
}

impl Global for Moving {}

/// Shells that left their window.
#[derive(Default)]
struct Loose(Vec<Shell>);

impl Global for Loose {}

fn number(shell: &Shell) -> u64 {
    shell.terminal.entity_id().as_u64()
}

/// Forget the shells that nobody took over.
pub(in crate::workbench) fn forget_moving(w: &Window, cx: &mut App) {
    if cx.has_global::<Moving>() {
        let id = w.window_handle().window_id();
        cx.global_mut::<Moving>().0.remove(&id);
    }
}

impl Pane {
    /// Take the terminal out of its window. Nothing there hears of it again.
    fn unload(self, cx: &mut App) -> Option<Shell> {
        self.terminal.update(cx, |term, cx| {
            term.set_completion_providers(None, cx);
            term.leave(cx);
        });
        Some(Shell {
            terminal: self.terminal,
            face: self.face,
            choice: self.choice?,
            root: self.folder,
            added: self.added,
        })
    }
}

impl Workbench {
    fn persists_shells(&self) -> bool {
        self.terminal_setting("enablePersistentSessions") != false
    }

    /// The window only gets other folders.
    pub(in crate::workbench) fn keep_shells_here(&mut self) {
        self.terminals.sessions.stays = true;
    }

    /// Whether the shells just go on in the next workbench of this window.
    pub(super) fn shells_go_on(&self, next: &Next) -> bool {
        let stays = self.terminals.sessions.stays || matches!(next, Next::Reload { .. });
        // The next workbench has a connection of its own.
        stays && self.persists_shells() && self.authority().is_none()
    }

    /// Get ready to go. The last window takes the whole process with it.
    pub(in crate::workbench) fn remember_shells(&mut self, next: &Next, last: bool, cx: &App) {
        let when = self.terminal_setting("persistentSessionReviveProcess");
        let revives = match (next, when.as_str()) {
            (Next::Reload { .. }, _) | (_, Some("never")) => false,
            (_, Some("onExitAndWindowClose")) | (Next::Open { .. }, _) => true,
            (Next::Close, _) => last,
        };
        let revives = revives && self.persists_shells();
        self.terminals.sessions.leaving = revives.then(|| self.old_shells(cx));
    }

    fn old_shells(&self, cx: &App) -> Saved {
        let lines = self.terminal_setting("persistentSessionScrollback");
        let lines = lines.as_u64().unwrap_or(100) as usize;
        let shells = self.shells().filter_map(|(id, pane)| {
            let (Id::Shell(id), term) = (*id, pane.terminal.read(cx)) else {
                return None;
            };
            // One on another computer has none here. It ends with the window.
            term.pid()?;
            let first = || term.first_folder().map(Path::to_owned);
            Some(Old {
                id,
                profile: pane.choice.as_ref()?.name.clone(),
                root: pane.folder.clone(),
                folder: term.current_folder().or_else(first),
                name: pane.face.name.clone(),
                icon: pane.face.icon.clone(),
                color: pane.face.color.clone(),
                past: term.past(lines),
            })
        });
        Saved {
            shells: shells.collect(),
            places: Places::of(&self.terminals.layout),
        }
    }

    /// The last step before the session is complete. A window must be able to
    /// go without it.
    pub(in crate::workbench) fn store_shells(&self, store: &Store) {
        let saved = self.terminals.sessions.leaving.as_ref();
        let result = match saved.filter(|saved| !saved.shells.is_empty()) {
            Some(saved) => store.write_beside(FILE, saved),
            None => store.remove_beside(FILE),
        };
        if let Err(error) = result {
            eprintln!("Could not save the terminals: {error:#}");
        }
    }

    /// The session went to another workspace.
    pub(in crate::workbench) fn move_stored_shells(&self, old: Option<Arc<Store>>) {
        let Some(store) = &self.session else { return };
        if old.as_ref().is_some_and(|old| !Arc::ptr_eq(old, store)) {
            self.store_shells(store);
            let removed = old.map(|old| old.remove_beside(FILE));
            if let Some(Err(error)) = removed {
                eprintln!("Could not remove the terminals: {error:#}");
            }
        }
    }

    /// Give the shells to the next workbench of this window.
    pub(in crate::workbench) fn send_shells(
        &mut self,
        next: &Next,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.shells_go_on(next) {
            return;
        }
        if (self.shells()).any(|(_, pane)| pane.terminal.read(cx).owns_focus(w, cx)) {
            w.blur(cx);
        }
        let places = Places::of(&self.terminals.layout);
        let ids: Vec<Id> = self.shells().map(|(id, _)| *id).collect();
        let panes = ids.iter().filter_map(|id| self.terminals.panes.remove(id));
        let shells = panes.filter_map(|pane| {
            let shell = pane.unload(cx)?;
            Some((number(&shell), shell))
        });
        let shells = shells.collect();
        let desk = self.leave_desk();
        let moved = Moved {
            shells,
            places,
            desk,
        };
        let id = w.window_handle().window_id();
        cx.default_global::<Moving>().0.insert(id, moved);
    }

    /// Get back the shells that this window had before.
    pub(in crate::workbench) fn recall_shells(
        &mut self,
        store: Option<&Store>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let saved = store.map(|store| store.take_beside::<Saved>(FILE));
        let id = w.window_handle().window_id();
        let moved = cx.default_global::<Moving>().0.remove(&id);
        // Those are shells of this computer.
        if self.authority().is_some() {
            return;
        }
        if let Some(moved) = moved {
            if let Some(desk) = moved.desk
                && self.trust.trusted
            {
                self.serve_git(desk, w, cx);
            }
            for (old, shell) in moved.shells {
                let id = self.adopt_here(shell, w, cx);
                self.terminals.sessions.back.insert(old, id);
            }
            self.terminals.sessions.places = moved.places;
            return;
        }
        let saved = match saved {
            Some(Ok(Some(saved))) => saved,
            Some(Err(error)) => {
                return self.log(format!("Could not read the earlier terminals. {error:#}"));
            }
            _ => return,
        };
        let allowed = self.trust.trusted || self.own_shells_anyway();
        if !allowed || !self.persists_shells() {
            return;
        }
        for old in saved.shells {
            let id = old.id;
            match self.revive_shell(old, w, cx) {
                Ok(now) => {
                    self.terminals.sessions.back.insert(id, now);
                }
                Err(error) => self.message(
                    "error",
                    format!("Could not start a terminal again. {error:#}"),
                    cx,
                ),
            }
        }
        self.terminals.sessions.places = saved.places;
    }

    /// A profile that is gone gives way to the usual one, and so does a folder.
    fn revive_shell(&mut self, old: Old, w: &mut Window, cx: &mut Context<Self>) -> Result<Id> {
        let folders = &self.workspace.project.folders;
        let root = folders.iter().position(|folder| folder.path == old.root);
        let choice: Option<Selection> = self.profile_named(old.profile.as_deref())?;
        let folder = old.folder.filter(|folder| start::check(folder).is_ok());
        let past = Some(old.past);
        let mut shell =
            self.open_shell(root.unwrap_or(0), choice, folder.as_deref(), past, w, cx)?;
        shell.face.name = old.name;
        shell.face.icon = old.icon.or(shell.face.icon);
        shell.face.color = old.color.or(shell.face.color);
        Ok(self.adopt_shell(shell, w, cx))
    }

    /// The shell can come from another window, with other folders.
    fn adopt_here(&mut self, mut shell: Shell, w: &mut Window, cx: &mut Context<Self>) -> Id {
        (shell.terminal).update(cx, |term, cx| term.enter(w, cx));
        shell.added.moved = true;
        let project = &self.workspace.project;
        if !project.is_root(&shell.root)
            && let Some(folder) = project.shell_folder(0)
        {
            shell.root = folder.path;
        }
        self.adopt_shell(shell, w, cx)
    }

    pub(in crate::workbench) fn has_earlier_shells(&self) -> bool {
        !self.terminals.sessions.back.is_empty()
    }

    /// The tab of a shell that was in an editor before.
    pub(in crate::workbench) fn recall_terminal_editor(&mut self, old: u64) -> Option<usize> {
        let id = *self.terminals.sessions.back.get(&old)?;
        let known = self.editor_index_for_terminal(id).is_some();
        (!known).then(|| self.add_terminal_editor(id)).flatten()
    }

    /// All shells that are in no editor now go to the panel.
    pub(in crate::workbench) fn place_shells(&mut self) {
        let sessions = std::mem::take(&mut self.terminals.sessions);
        let mut back = sessions.back;
        back.retain(|_, id| self.editor_index_for_terminal(*id).is_none());
        let groups = sessions.places.groups(&back);
        let selected = sessions.places.selected.and_then(|old| back.get(&old));
        let layout = &mut self.terminals.layout;
        layout.recall(groups, selected.copied());
        for id in back.into_values() {
            if !layout.contains(id) {
                layout.recall(vec![vec![(id, 1.)]], None);
            }
        }
    }

    /// Take the shell in front out of this window without ending it.
    pub(super) fn detach_shell(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.current_terminal_id() else {
            return;
        };
        let pane = &self.terminals.panes[&id];
        if pane.choice.is_none() || pane.terminal.read(cx).pid().is_none() {
            let text = "Only a shell that you opened yourself can go on without its window.";
            return self.message("info", text, cx);
        }
        let shell = self.remove_terminal(id, true, w, cx);
        let Some(shell) = shell.and_then(|pane| pane.unload(cx)) else {
            return;
        };
        if !cx.has_global::<Loose>() {
            cx.set_global(Loose::default());
            // No window ends them, so the process has to.
            App::on_app_quit(cx, |cx| {
                for shell in std::mem::take(&mut cx.global_mut::<Loose>().0) {
                    shell.terminal.update(cx, |term, _| term.end());
                }
                async {}
            })
            .detach();
        }
        cx.global_mut::<Loose>().0.push(shell);
        self.title(w);
    }

    /// Ask which shell without a window comes to this one.
    pub(super) fn ask_session(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut rows = vec![];
        if cx.has_global::<Loose>() {
            let mut loose = std::mem::take(&mut cx.global_mut::<Loose>().0);
            loose.retain(|shell| {
                let term = shell.terminal.read(cx);
                let Some(pid) = term.pid() else { return false };
                let folder = term.about().folder.unwrap_or_else(|| shell.root.clone());
                rows.push(Row {
                    title: shell.face.label.title.clone(),
                    detail: format!("{pid} · {}", workspace::full_label(&folder)),
                    group: None,
                    text: String::new(),
                    other: Some(Id::Shell(number(shell))),
                });
                true
            });
            cx.global_mut::<Loose>().0 = loose;
        }
        if rows.is_empty() {
            let text = "There are no unattached terminals to attach to";
            return self.message("info", text, cx);
        }
        self.ask_terminal(Id::Shell(0), Kind::Session, rows, "", w, cx);
    }

    pub(super) fn attach_shell(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        let loose = &mut cx.default_global::<Loose>().0;
        let ix = loose
            .iter()
            .position(|shell| Id::Shell(number(shell)) == id);
        let Some(shell) = ix.map(|ix| loose.remove(ix)) else {
            return;
        };
        let id = self.adopt_here(shell, w, cx);
        self.show_shell(id, self.usual_place(), w, cx);
        self.title(w);
    }
}

#[cfg(feature = "smoke")]
pub(in crate::workbench) mod probe {
    use super::*;

    /// The groups of the panel with the names of their shells and their widths.
    pub fn panel(app: &Workbench) -> Vec<Vec<(String, f32)>> {
        let groups = app.terminals.layout.groups.iter().map(|group| {
            let slots = group.iter();
            let slots = slots.map(|slot| (title(app, slot.id), slot.width));
            slots.collect()
        });
        groups.collect()
    }

    pub fn title(app: &Workbench, id: Id) -> String {
        app.terminals.panes[&id].face.label.title.clone()
    }

    pub fn selected(app: &Workbench) -> Option<String> {
        Some(title(app, app.terminals.layout.selected?))
    }

    pub fn face(app: &Workbench, name: &str) -> (Option<String>, Option<String>) {
        let mut panes = app.terminals.panes.values();
        let pane = panes.find(|pane| pane.face.label.title == name);
        pane.map_or_else(Default::default, |pane| {
            (pane.face.icon.clone(), pane.face.color.clone())
        })
    }

    /// The terminal with a name.
    pub fn named(app: &Workbench, name: &str) -> Option<(Id, Entity<Terminal>)> {
        let mut panes = app.terminals.panes.iter();
        let pane = panes.find(|(_, pane)| pane.face.label.title == name);
        pane.map(|(id, pane)| (*id, pane.terminal.clone()))
    }

    pub fn count(app: &Workbench) -> usize {
        app.terminals.panes.len()
    }

    /// Start a shell of a profile and give it a name.
    pub fn open(
        app: &mut Workbench,
        profile: &str,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        app.create_shell_named(profile, w, cx);
        app.run_terminal_command(
            "workbench.action.terminal.renameWithArg",
            &json!({ "name": name }),
            w,
            cx,
        );
    }

    pub fn select(app: &mut Workbench, id: Id) {
        app.terminals.layout.selected = Some(id);
        app.terminals.panel_focused = true;
    }

    pub fn widen(app: &mut Workbench, left: Id, right: Id, width: f32) {
        app.terminals.layout.resize(left, right, width, 0.);
    }

    pub fn paint(app: &mut Workbench, id: Id, icon: &str, color: &str) {
        let pane = app.terminals.panes.get_mut(&id).unwrap();
        pane.face.icon = Some(icon.into());
        pane.face.color = Some(color.into());
    }

    pub fn loose(cx: &App) -> usize {
        cx.try_global::<Loose>().map_or(0, |loose| loose.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_come_back_with_the_shells_that_are_left() {
        let mut layout = Layout::default();
        let [a, b, c, task] = [Id::Shell(7), Id::Shell(8), Id::Shell(9), Id::Extension(1)];
        layout.open(a, None);
        layout.open(b, Some(a));
        layout.open(task, None);
        layout.open(c, None);
        layout.resize(a, b, 0.25, 0.);
        layout.selected = Some(b);
        let places = Places::of(&layout);
        assert_eq!(
            places,
            Places {
                groups: vec![vec![(7, 0.25), (8, 0.75)], vec![(9, 1.)]],
                selected: Some(8),
            }
        );
        let text = serde_json::to_string(&places).unwrap();
        assert_eq!(serde_json::from_str::<Places>(&text).unwrap(), places);

        let now = BTreeMap::from([(7, Id::Shell(1)), (8, Id::Shell(2))]);
        let mut next = Layout::default();
        next.recall(places.groups(&now), Some(Id::Shell(2)));
        assert_eq!(next.ids().collect::<Vec<_>>(), [Id::Shell(1), Id::Shell(2)]);
        assert_eq!((next.groups.len(), next.selected), (1, Some(Id::Shell(2))));
        assert_eq!(next.visible()[0].width, 0.25);

        // The others share the width of one that did not come back.
        let mut next = Layout::default();
        next.recall(places.groups(&BTreeMap::from([(8, b)])), None);
        assert_eq!((next.visible()[0].width, next.selected), (1., Some(b)));
    }

    #[test]
    fn what_is_stored_has_no_command() {
        let old = Old {
            id: 1,
            profile: Some("zsh".into()),
            root: "/a".into(),
            folder: None,
            name: None,
            icon: None,
            color: None,
            past: Past::default(),
        };
        let stored = serde_json::to_value(&old).unwrap();
        let mut keys: Vec<_> = stored.as_object().unwrap().keys().collect();
        keys.sort();
        let known = [
            "color", "folder", "icon", "id", "name", "past", "profile", "root",
        ];
        assert_eq!(keys, known);
    }
}
