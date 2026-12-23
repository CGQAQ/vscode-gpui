//! The adapter receiving input can be a child of the session that owns
//! the transcript. Keep both identities so that focus and output are
//! independent and a background adapter cannot steal the input field.
use super::*;
use host::debug::Session;

const MAX_LINES: usize = 1_000;
const MAX_BYTES: usize = 1024 * 1024;
const MAX_ENDED: usize = 16;

#[derive(Default, Clone)]
struct Transcript {
    lines: VecDeque<String>,
    bytes: usize,
}

impl Transcript {
    fn append(&mut self, text: &str) {
        for line in text.lines() {
            let start = line.ceil_char_boundary(line.len().saturating_sub(MAX_BYTES));
            let line = &line[start..];
            self.bytes += line.len();
            self.lines.push_back(line.to_string());
            while self.lines.len() > MAX_LINES || self.bytes > MAX_BYTES {
                self.bytes -= self.lines.pop_front().unwrap().len();
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Console {
    pub id: String,
    name: String,
    pub live: bool,
    pub scroll: ScrollHandle,
    pub input: Option<Entity<TextareaState>>,
    pub history: History,
    log: Transcript,
}

#[derive(Default)]
pub(super) struct Consoles {
    items: Vec<Console>,
    ended: VecDeque<String>,
    routes: BTreeMap<String, String>,
    pub selected: Option<String>,
    pub focused: Option<String>,
}

impl Consoles {
    pub fn get(&self, id: &str) -> Option<&Console> {
        self.items.iter().find(|c| c.id == id)
    }

    pub fn current(&self) -> Option<&Console> {
        self.get(self.selected.as_deref()?)
    }

    pub fn current_mut(&mut self) -> Option<&mut Console> {
        let id = self.selected.as_deref()?;
        self.items.iter_mut().find(|c| c.id == id)
    }

    pub fn label(&self) -> Option<String> {
        let current = self.current()?;
        if current.live && self.items.len() == 1 {
            return None;
        }
        Some(if current.live {
            current.name.clone()
        } else {
            format!("{} (Ended)", current.name)
        })
    }

    pub fn choices(&self) -> Vec<(String, String, String)> {
        self.items
            .iter()
            .map(|item| {
                let mark = if self.selected.as_ref() == Some(&item.id) {
                    "✓ "
                } else {
                    ""
                };
                let state = if item.live {
                    "Live".to_owned()
                } else {
                    let index = self
                        .ended
                        .iter()
                        .position(|id| id == &item.id)
                        .unwrap_or_default();
                    format!("Ended · {}", index + 1)
                };
                (item.id.clone(), item.name.clone(), format!("{mark}{state}"))
            })
            .collect()
    }

    pub fn neighbor(&self, forward: bool) -> Option<String> {
        let index = self
            .items
            .iter()
            .position(|c| self.selected.as_ref() == Some(&c.id))?;
        let len = self.items.len();
        let next = if forward { index + 1 } else { index + len - 1 };
        Some(self.items[next % len].id.clone())
    }

    pub fn output(&self) -> &VecDeque<String> {
        static EMPTY: VecDeque<String> = VecDeque::new();
        self.current().map_or(&EMPTY, |c| &c.log.lines)
    }

    pub fn append(&mut self, session: &str, owner: &str, text: &str) {
        if !self.routes.get(session).is_some_and(|id| id == owner) {
            return;
        }
        let Some(item) = self.items.iter_mut().find(|c| c.live && c.id == owner) else {
            return;
        };
        if item.scroll.offset().y + item.scroll.max_offset().y <= gpui::px(1.) {
            item.scroll.scroll_to_bottom();
        }
        item.log.append(text);
    }

    fn fallback(&mut self) {
        self.selected = self.focused.clone().or_else(|| self.ended.back().cloned());
    }

    pub fn clear(&mut self) {
        let Some(item) = self.current_mut() else {
            return;
        };
        if item.live {
            item.log = Transcript::default();
            item.scroll.scroll_to_bottom();
        } else {
            self.ended.retain(|id| Some(id) != self.selected.as_ref());
            self.items.retain(|c| Some(&c.id) != self.selected.as_ref());
            self.fallback();
        }
    }

    /// A program that starts again goes on in the console of the old one,
    /// without its output but with the typed text and the history.
    pub fn restart(&mut self, from: &str, to: &str) {
        self.routes.remove(from);
        self.routes.insert(to.to_owned(), to.to_owned());
        let Some(item) = self.items.iter_mut().find(|c| c.live && c.id == from) else {
            return;
        };
        to.clone_into(&mut item.id);
        item.log = Transcript::default();
        item.scroll.scroll_to_bottom();
        for id in [&mut self.selected, &mut self.focused] {
            if id.as_deref() == Some(from) {
                *id = Some(to.to_owned());
            }
        }
    }

    pub fn sync(&mut self, sessions: &[Session], selected: Option<&str>, focus_changed: bool) {
        let routes: BTreeMap<_, _> = sessions
            .iter()
            .map(|s| {
                (
                    s.id.clone(),
                    s.console.clone().unwrap_or_else(|| s.id.clone()),
                )
            })
            .collect();
        for session in sessions {
            if routes[&session.id] != session.id {
                continue;
            }
            if let Some(item) = self.items.iter_mut().find(|i| i.id == session.id) {
                item.name.clone_from(&session.name);
            } else {
                // A merged child outliving its parent inherits a snapshot.
                // Future output, edits and clears belong only to that child.
                let log = self
                    .routes
                    .get(&session.id)
                    .and_then(|old| self.get(old))
                    .map(|old| old.log.clone())
                    .unwrap_or_default();
                self.items.push(Console {
                    id: session.id.clone(),
                    name: session.name.clone(),
                    live: true,
                    log,
                    ..Default::default()
                });
            }
        }
        for item in &mut self.items {
            if item.live && !routes.contains_key(&item.id) {
                item.live = false;
                item.input = None;
                item.history = History::default();
                if !item.log.lines.is_empty() {
                    self.ended.push_back(item.id.clone());
                }
            }
        }
        while self.ended.len() > MAX_ENDED {
            self.ended.pop_front();
        }
        self.items.retain(|c| c.live || self.ended.contains(&c.id));
        let focused = selected.and_then(|id| routes.get(id)).cloned();
        // A manually selected ended transcript stays visible through a
        // background state update. A real focus change follows the debugger.
        if focused.is_some() && (focus_changed || focused != self.focused) {
            self.selected.clone_from(&focused);
        }
        self.focused = focused;
        self.routes = routes;
        if self.current().is_none() {
            self.fallback();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, owner: &str) -> Session {
        serde_json::from_value(json!({"id":id,"name":"Counter","status":"paused","console":owner}))
            .unwrap()
    }

    #[test]
    fn interleaved_outputs_and_histories_are_independent() {
        let mut c = Consoles::default();
        let sessions = [session("a", "a"), session("b", "b")];
        c.sync(&sessions, Some("a"), true);
        c.append("a", "a", "a1\na2\n");
        c.append("b", "b", "b1");
        c.append("a", "b", "mismatched");
        c.current_mut().unwrap().history.record("alpha");
        assert_eq!(c.output(), &["a1", "a2"]);
        c.sync(&sessions, Some("b"), true);
        assert_eq!(c.output(), &["b1"]);
        assert_eq!(c.current_mut().unwrap().history.step(true, ""), None);
        c.clear();
        assert!(c.output().is_empty());
        c.sync(&sessions, Some("a"), true);
        assert_eq!(c.output(), &["a1", "a2"]);
        assert_eq!(
            c.current_mut().unwrap().history.step(true, "").as_deref(),
            Some("alpha")
        );
        assert_eq!(c.neighbor(false).as_deref(), Some("b"));
    }

    #[test]
    fn a_restarted_program_keeps_its_console_without_the_old_output() {
        let mut c = Consoles::default();
        c.sync(&[session("a", "a"), session("b", "b")], Some("a"), true);
        c.append("a", "a", "old");
        c.append("b", "b", "other");
        c.current_mut().unwrap().history.record("alpha");
        c.restart("a", "a2");
        c.sync(&[session("a2", "a2"), session("b", "b")], Some("a2"), true);
        assert!(c.output().is_empty());
        assert_eq!(c.choices().len(), 2);
        c.append("a2", "a2", "new");
        c.append("a", "a", "late");
        assert_eq!(c.output(), &["new"]);
        assert_eq!(
            c.current_mut().unwrap().history.step(true, "").as_deref(),
            Some("alpha")
        );
        c.restart("a2", "a2");
        assert!(c.output().is_empty());
        c.append("a2", "a2", "again");
        assert_eq!(c.output(), &["again"]);
        assert_eq!(c.get("b").unwrap().log.lines, ["other"]);
    }

    #[test]
    fn merged_child_detaches_without_losing_or_sharing_transcript() {
        let mut c = Consoles::default();
        c.sync(&[session("a", "a"), session("b", "a")], Some("b"), true);
        c.append("a", "a", "parent");
        c.append("b", "a", "child");
        assert_eq!(c.choices().len(), 1);
        c.sync(&[session("b", "b")], Some("b"), false);
        c.append("a", "a", "late");
        c.append("b", "b", "detached");
        assert_eq!(c.output(), &["parent", "child", "detached"]);
        c.selected = c.neighbor(true);
        c.sync(&[session("b", "b")], Some("b"), false);
        assert_eq!(c.output(), &["parent", "child"]);
        assert!(!c.current().unwrap().live);
        c.clear();
        assert_eq!(c.output(), &["parent", "child", "detached"]);
        assert_eq!(c.choices().len(), 1);
    }

    #[test]
    fn ended_consoles_are_read_only_bounded_and_clearable() {
        let mut c = Consoles::default();
        for i in 0..MAX_ENDED + 1 {
            let id = i.to_string();
            c.sync(&[session(&id, &id)], Some(&id), true);
            c.append(&id, &id, "visible");
            c.sync(&[], None, true);
        }
        assert_eq!(c.choices().len(), MAX_ENDED);
        assert!(c.get("0").is_none());
        assert_eq!(c.output(), &["visible"]);
        c.clear();
        assert_eq!(c.choices().len(), MAX_ENDED - 1);
        c.sync(&[session("x", "x")], Some("x"), true);
        c.append("x", "x", &"line\n".repeat(MAX_LINES + 1));
        assert_eq!(c.output().len(), MAX_LINES);
        c.append("x", "x", &"🐈".repeat(MAX_BYTES / 4 + 1));
        assert_eq!(c.output().len(), 1);
        assert_eq!(c.output()[0].len(), MAX_BYTES);
    }
}
