//! Loaded Scripts: what the running programs have loaded, in folders.
use super::*;
use gpui::KeyDownEvent;
use host::debug::{Script, ScriptSession};
use std::collections::BTreeMap;

pub(in crate::workbench) const FOCUS: &str = "workbench.debug.loadedScriptsView.focus";
pub(in crate::workbench) const COLLAPSE: &str = "loadedScripts.collapse";
/// The section of Run and Debug.
pub(in crate::workbench) const SECTION: usize = 5;
/// More rows than this are too slow to draw.
pub(in crate::workbench) const MOST: usize = 1000;

#[derive(Default)]
pub(in crate::workbench) struct Scripts {
    pub sessions: Vec<ScriptSession>,
    pub list: list::List<String>,
    /// Folders are closed at first, and programs are open. This has the others.
    changed: HashSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Kind {
    Session,
    Folder,
    File,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct ScriptRow<'a> {
    pub kind: Kind,
    /// The same for the same place, also after other scripts came.
    pub key: String,
    pub label: String,
    pub depth: usize,
    pub is_open: bool,
    /// The program and the script of a file.
    pub script: Option<(&'a str, &'a Script)>,
}

#[derive(Default)]
struct Folder<'a> {
    rank: u32,
    folders: BTreeMap<&'a str, Folder<'a>>,
    files: Vec<(&'a str, &'a Script)>,
}

impl<'a> Folder<'a> {
    fn new(scripts: &'a [Script]) -> Self {
        let mut root = Self::default();
        for script in scripts {
            let Some((name, folders)) = script.parts.split_last() else {
                continue;
            };
            let mut place = &mut root;
            for name in folders {
                place = place.folders.entry(name).or_insert_with(|| Self {
                    rank: script.rank,
                    ..Self::default()
                });
            }
            place.files.push((name, script));
        }
        root
    }
}

impl Scripts {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            list: list::List::new(cx),
            ..Self::default()
        }
    }

    pub(super) fn receive(&mut self, sessions: Vec<ScriptSession>) {
        self.sessions = sessions;
        if self.sessions.is_empty() {
            self.list.chosen = None;
        }
    }

    /// All rows that open folders show. One program alone needs no row.
    pub(in crate::workbench) fn rows(&self) -> Vec<ScriptRow<'_>> {
        self.rows_with(false)
    }

    /// The rows that a search leaves, and no more than can be drawn.
    pub(in crate::workbench) fn shown(&self) -> Vec<ScriptRow<'_>> {
        let mut rows = self.found();
        rows.truncate(MOST);
        rows
    }

    /// The same with all that do not fit.
    pub(in crate::workbench) fn found(&self) -> Vec<ScriptRow<'_>> {
        let Some(query) = &self.list.wanted else {
            return self.rows();
        };
        // It looks into closed folders, too.
        let names = |row: &ScriptRow| vec![row.label.clone()];
        let mut rows = query.sift(self.rows_with(true), |row| row.depth, names);
        for row in &mut rows {
            row.is_open = match row.kind {
                Kind::Session => !self.changed.contains(&row.key),
                Kind::Folder => self.changed.contains(&row.key),
                Kind::File => false,
            };
        }
        let closed = |row: &ScriptRow| row.kind != Kind::File && !row.is_open;
        tree_find::fold(rows, |row| row.depth, closed)
    }

    fn rows_with(&self, all: bool) -> Vec<ScriptRow<'_>> {
        let mut rows = vec![];
        let has_many = self.sessions.len() > 1;
        for session in &self.sessions {
            let is_open = all || !self.changed.contains(&session.id);
            if has_many {
                rows.push(ScriptRow {
                    kind: Kind::Session,
                    key: session.id.clone(),
                    label: session.name.clone(),
                    depth: 0,
                    is_open,
                    script: None,
                });
            }
            if is_open || !has_many {
                let root = Folder::new(&session.rows);
                self.add(
                    &mut rows,
                    session,
                    (&root, true),
                    &session.id,
                    has_many as usize,
                    all,
                );
            }
        }
        rows
    }

    fn add<'a>(
        &self,
        rows: &mut Vec<ScriptRow<'a>>,
        session: &'a ScriptSession,
        (folder, is_root): (&Folder<'a>, bool),
        above: &str,
        depth: usize,
        all: bool,
    ) {
        enum Item<'f, 'a> {
            Folder(&'f Folder<'a>),
            File(&'a Script),
        }
        let rank = |rank| if is_root { rank } else { 0 };
        let folders = folder
            .folders
            .iter()
            .map(|(name, folder)| (rank(folder.rank), *name, Item::Folder(folder)));
        let files = folder
            .files
            .iter()
            .map(|(name, script)| (rank(script.rank), *name, Item::File(script)));
        let mut items: Vec<_> = folders.chain(files).collect();
        items.sort_by_cached_key(|(rank, name, _)| (*rank, name.to_lowercase()));
        for (_, name, item) in items {
            match item {
                Item::File(script) => rows.push(ScriptRow {
                    kind: Kind::File,
                    key: format!("{above}\n{name}\n{}", script.id),
                    label: name.to_owned(),
                    depth,
                    is_open: false,
                    script: Some((&session.id, script)),
                }),
                Item::Folder(mut folder) => {
                    // Folders with nothing but one other folder share its row.
                    let key = format!("{above}\n{name}");
                    let (mut label, mut place) = (name.to_owned(), key.clone());
                    while folder.files.is_empty()
                        && folder.folders.len() == 1
                        && let Some((name, only)) = folder.folders.first_key_value()
                    {
                        label = format!("{label}/{name}");
                        place = format!("{place}\n{name}");
                        folder = only;
                    }
                    let is_open = all || self.changed.contains(&key);
                    rows.push(ScriptRow {
                        kind: Kind::Folder,
                        key,
                        label,
                        depth,
                        is_open,
                        script: None,
                    });
                    if is_open {
                        self.add(rows, session, (folder, false), &place, depth + 1, all);
                    }
                }
            }
        }
    }

    pub(super) fn toggle(&mut self, key: &str) {
        if !self.changed.remove(key) {
            self.changed.insert(key.to_owned());
        }
    }

    fn collapse(&mut self) {
        self.changed = self.sessions.iter().map(|s| s.id.clone()).collect();
        self.list.chosen = None;
    }

    /// What Code - OSS calls the kind of the chosen row.
    pub(super) fn chosen_type(&self) -> &'static str {
        let Some(chosen) = &self.list.chosen else {
            return "";
        };
        let rows = self.rows();
        let kind = rows.iter().find(|row| row.key == *chosen).map(|r| r.kind);
        match kind {
            Some(Kind::Session) => "session",
            Some(Kind::Folder) => "folder",
            Some(Kind::File) => "file",
            None => "",
        }
    }
}

/// What a key does in the list.
#[derive(Debug, PartialEq)]
enum Act {
    Go(usize),
    Toggle(usize),
    Open(usize),
}

fn act(rows: &[ScriptRow], at: Option<usize>, key: &str) -> Option<Act> {
    let row = at.map(|at| (at, &rows[at]));
    match (key, row) {
        ("enter" | "space", Some((at, row))) if row.kind == Kind::File => Some(Act::Open(at)),
        ("enter" | "space", Some((at, _))) => Some(Act::Toggle(at)),
        ("right", Some((at, row))) if row.kind != Kind::File => Some(if row.is_open {
            Act::Go((at + 1).min(rows.len() - 1))
        } else {
            Act::Toggle(at)
        }),
        ("left", Some((at, row))) if row.is_open => Some(Act::Toggle(at)),
        ("left", Some((at, row))) => {
            let above = rows[..at].iter().rposition(|other| other.depth < row.depth);
            above.map(Act::Go)
        }
        _ => step(rows.len(), at, key).map(Act::Go),
    }
}

impl Workbench {
    pub(in crate::workbench) fn toggle_debug_section(
        &mut self,
        section: usize,
        cx: &mut Context<Self>,
    ) {
        self.debug.collapsed[section] ^= true;
        self.watch_scripts();
        cx.notify();
    }

    /// The list costs the debugger some work, so only an open section has one.
    pub(in crate::workbench) fn watch_scripts(&mut self) {
        let is_open = !self.debug.collapsed[SECTION];
        if is_open != self.debug.watches_scripts && self.host.is_some() {
            self.debug.watches_scripts = is_open;
            self.send(json!({"type":"debug","action":"scripts","value":is_open}));
        }
    }

    /// A new host knows nothing of the open section.
    pub(in crate::workbench) fn restart_scripts(&mut self) {
        self.debug.watches_scripts = false;
        self.watch_scripts();
    }

    pub(in crate::workbench) fn collapse_scripts(&mut self, cx: &mut Context<Self>) {
        self.debug.scripts.collapse();
        cx.notify();
    }

    /// A click on a row, or Enter.
    pub(in crate::workbench) fn use_script(
        &mut self,
        key: &str,
        keeps: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.debug.scripts.rows();
        let Some(row) = rows.iter().find(|row| row.key == key) else {
            return;
        };
        let event = row.script.map(|(session, script)| {
            json!({"type":"debug","action":"openScript","session":session,"id":script.id,
                "pinned":!keeps,"preserveFocus":keeps})
        });
        self.debug.scripts.list.chosen = Some(key.to_owned());
        match event {
            Some(event) => self.send(event),
            None => self.debug.scripts.toggle(key),
        }
        if let Some(focus) = &self.debug.scripts.list.focus {
            window.focus(focus, cx);
        }
        cx.notify();
    }

    pub(in crate::workbench) fn script_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.debug.scripts.list.is_focused(window) {
            return;
        }
        let kind = list_commands::List::Scripts;
        let (typing, stops) = (self.seeks_in(kind), self.stops(kind));
        let list = &self.debug.scripts.list;
        let rows = self.debug.scripts.shown();
        let at = rows
            .iter()
            .position(|row| Some(&row.key) == list.chosen.as_ref());
        let key = event.keystroke.key.as_str();
        let act = match key {
            _ if event.keystroke.modifiers != Default::default() => None,
            "space" if typing => None,
            key if tree_find::moves(key) => {
                tree_find::step(stops, rows.len(), at, key).map(Act::Go)
            }
            key => act(&rows, at, key),
        };
        let Some(act) = act else {
            if self.type_to(kind, event, cx) {
                cx.stop_propagation();
            }
            return;
        };
        cx.stop_propagation();
        match act {
            Act::Go(at) => {
                self.debug.go_in(kind, at);
                cx.notify();
            }
            Act::Toggle(at) | Act::Open(at) => {
                let row = rows[at].key.clone();
                self.use_script(&row, key == "space", window, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, scripts: &[(&str, u32)]) -> ScriptSession {
        let rows = scripts.iter().enumerate().map(|(ix, (path, rank))| Script {
            id: ix.to_string(),
            path: (*path).to_owned(),
            parts: path.split('/').map(str::to_owned).collect(),
            rank: *rank,
        });
        ScriptSession {
            id: id.into(),
            name: id.to_uppercase(),
            rows: rows.collect(),
        }
    }

    fn drawn(scripts: &Scripts) -> Vec<String> {
        let rows = scripts.rows().into_iter().map(|row| {
            let mark = match (row.kind, row.is_open) {
                (Kind::File, _) => "",
                (_, true) => "- ",
                (_, false) => "+ ",
            };
            format!("{}{mark}{}", "  ".repeat(row.depth), row.label)
        });
        rows.collect()
    }

    fn open(scripts: &mut Scripts, label: &str) {
        let rows = scripts.rows();
        let key = rows.iter().find(|row| row.label == label).unwrap();
        let key = key.key.clone();
        scripts.toggle(&key);
    }

    #[test]
    fn scripts_stand_in_folders_behind_the_ones_of_the_project() {
        let mut scripts = Scripts::default();
        scripts.receive(vec![session(
            "a",
            &[
                ("<node_internals>/net.js", 1000),
                ("src/lib/util.js", 999),
                ("src/lib/Alpha.js", 999),
                ("main.js", 999),
                ("App/index.js", 0),
            ],
        )]);
        assert_eq!(
            drawn(&scripts),
            ["+ App", "main.js", "+ src/lib", "+ <node_internals>"]
        );
        open(&mut scripts, "src/lib");
        assert_eq!(
            drawn(&scripts),
            [
                "+ App",
                "main.js",
                "- src/lib",
                "  Alpha.js",
                "  util.js",
                "+ <node_internals>"
            ]
        );
        // The open folder stays open when it gets something else.
        scripts.receive(vec![session(
            "a",
            &[("src/lib/util.js", 999), ("src/x.js", 999)],
        )]);
        assert_eq!(drawn(&scripts), ["- src", "  + lib", "  x.js"]);
        scripts.collapse();
        assert_eq!(drawn(&scripts), ["+ src"]);
    }

    #[test]
    fn several_programs_have_a_row_each() {
        let mut scripts = Scripts::default();
        let one = session("a", &[("main.js", 999), ("main.js", 999)]);
        scripts.receive(vec![one, session("b", &[("lib/x.js", 999)])]);
        assert_eq!(
            drawn(&scripts),
            ["- A", "  main.js", "  main.js", "- B", "  + lib"]
        );
        let rows = scripts.rows();
        assert_ne!(rows[1].key, rows[2].key);
        assert_eq!(rows[2].script.unwrap().1.id, "1");
        scripts.list.chosen = Some(rows[4].key.clone());
        assert_eq!(scripts.chosen_type(), "folder");
        open(&mut scripts, "A");
        assert_eq!(drawn(&scripts), ["+ A", "- B", "  + lib"]);
        scripts.collapse();
        assert_eq!(drawn(&scripts), ["+ A", "+ B"]);
        assert_eq!(scripts.chosen_type(), "");
        scripts.receive(vec![]);
        assert!(scripts.rows().is_empty());
    }

    #[test]
    fn keys_walk_through_the_tree() {
        let mut scripts = Scripts::default();
        scripts.receive(vec![session("a", &[("lib/x.js", 999), ("main.js", 999)])]);
        let rows = scripts.rows();
        assert_eq!(act(&rows, None, "down"), Some(Act::Go(0)));
        assert_eq!(act(&rows, Some(0), "right"), Some(Act::Toggle(0)));
        assert_eq!(act(&rows, Some(0), "left"), None);
        assert_eq!(act(&rows, Some(1), "enter"), Some(Act::Open(1)));
        assert_eq!(act(&rows, Some(1), "right"), None);
        assert_eq!(act(&rows, Some(1), "x"), None);
        let mut scripts = scripts;
        open(&mut scripts, "lib");
        let rows = scripts.rows();
        assert_eq!(act(&rows, Some(0), "right"), Some(Act::Go(1)));
        assert_eq!(act(&rows, Some(1), "left"), Some(Act::Go(0)));
        assert_eq!(act(&rows, Some(0), "left"), Some(Act::Toggle(0)));
        assert_eq!(act(&rows, Some(1), "end"), Some(Act::Go(2)));
        assert_eq!(act(&[], None, "down"), None);
    }
}
