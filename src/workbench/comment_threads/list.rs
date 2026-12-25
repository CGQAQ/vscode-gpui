//! The rows of the Comments view: files and their threads, as the filter
//! leaves them and in the chosen order.
use super::*;
use crate::workbench::problems::filter::Text;
use std::cmp::Reverse;
use std::collections::BTreeSet;

/// Kept with the window.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::workbench) struct Memory {
    pub filter: String,
    pub hide_resolved: bool,
    pub hide_unresolved: bool,
    /// The last change comes first, not the place in the file.
    pub newest: bool,
}

/// The files of two providers are apart, even if they are the same file.
pub(in crate::workbench) type Place = (u64, String);

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Row {
    File {
        place: Place,
        /// A thread of this file. It knows the path and the provider.
        first: Key,
        open: bool,
    },
    Thread(Key),
    /// The second line of a thread, when somebody has replied.
    Replies(Key),
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) enum Pick {
    File(Place),
    Thread(Key),
}

#[derive(Default)]
pub(in crate::workbench) struct List {
    pub rows: Vec<Row>,
    /// How many threads the filter leaves, and how many there are.
    pub shown: usize,
    pub total: usize,
    pub selected: Option<Pick>,
    closed: BTreeSet<Place>,
}

/// The time of the first comment or of the last reply.
fn updated(thread: &Thread) -> Option<&str> {
    let ends = [thread.comments.first(), thread.comments.last()];
    let times = ends.into_iter().flatten();
    times.filter_map(|c| c.timestamp.as_deref()).max()
}

pub(in crate::workbench) fn file_name(thread: &Thread) -> String {
    name(thread.text())
}

/// Rows that Page Up and Page Down go over.
const PAGE: usize = 10;

impl Memory {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn keep<'a>(&self, threads: &[&'a Thread]) -> Vec<&'a Thread> {
        let text = Text::new(self.filter.trim());
        let has = |text: &Text, t: &Thread| {
            let named = !text.negated && !text.in_name(&file_name(t)).is_empty();
            let says = |line: &str| !text.in_message(line).is_empty();
            named || t.comments.iter().any(|c| says(&c.body) || says(&c.author)) != text.negated
        };
        (threads.iter().copied())
            .filter(|t| !(self.hide_resolved && t.resolved || self.hide_unresolved && t.unresolved))
            .filter(|t| text.as_ref().is_none_or(|text| has(text, t)))
            .collect()
    }
}

impl Row {
    pub fn pick(&self) -> Pick {
        match self {
            Row::File { place, .. } => Pick::File(place.clone()),
            Row::Thread(key) | Row::Replies(key) => Pick::Thread(*key),
        }
    }
}

impl List {
    pub fn rebuild(&mut self, threads: &[Thread], memory: &Memory) {
        let mut files: BTreeMap<Place, Vec<&Thread>> = BTreeMap::new();
        // A thread without a comment is only being written.
        for thread in threads.iter().filter(|t| !t.comments.is_empty()) {
            let place = (thread.controller, thread.uri.clone());
            files.entry(place).or_default().push(thread);
        }
        self.closed.retain(|place| files.contains_key(place));
        self.total = files.values().map(Vec::len).sum();
        self.shown = 0;
        self.rows.clear();
        let mut files: Vec<_> = files.into_iter().collect();
        // Local files come before what an extension provides.
        files.sort_by_cached_key(|((owner, uri), threads)| {
            let time = memory
                .newest
                .then(|| threads.iter().filter_map(|t| updated(t)).max());
            (
                Reverse(time),
                !uri.starts_with("file:"),
                uri.clone(),
                *owner,
            )
        });
        for (place, mut threads) in files {
            threads.sort_by_key(|t| {
                let time = memory.newest.then(|| updated(t));
                (Reverse(time), t.line(), t.handle)
            });
            let kept = memory.keep(&threads);
            let Some(first) = kept.first().map(|t| t.key()) else {
                continue;
            };
            self.shown += kept.len();
            let open = !self.closed.contains(&place);
            self.rows.push(Row::File { place, first, open });
            for thread in kept.into_iter().filter(|_| open) {
                self.rows.push(Row::Thread(thread.key()));
                if thread.comments.len() > 1 {
                    self.rows.push(Row::Replies(thread.key()));
                }
            }
        }
    }

    pub fn any_open(&self) -> bool {
        (self.rows.iter()).any(|row| matches!(row, Row::File { open: true, .. }))
    }

    /// Open or close a file. The rows must be built again after this.
    pub fn toggle(&mut self, place: &Place) {
        if !self.closed.remove(place) {
            self.closed.insert(place.clone());
        }
    }

    pub fn open_all(&mut self, open: bool) {
        self.closed.clear();
        if !open {
            self.closed = (self.rows.iter())
                .filter_map(|row| match row {
                    Row::File { place, .. } => Some(place.clone()),
                    _ => None,
                })
                .collect();
        }
    }

    pub fn position(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.rows.iter().position(|row| row.pick() == *selected)
    }

    /// Where a key goes. Left and Right open and close files as well, which
    /// the second value says.
    pub fn step(&self, key: &str) -> Option<(Pick, bool)> {
        let picks = || {
            self.rows
                .iter()
                .filter(|row| !matches!(row, Row::Replies(_)))
        };
        let first = picks().next()?;
        let Some(at) = self.position() else {
            return Some((first.pick(), false));
        };
        let below = || (self.rows[at + 1..].iter()).find(|row| !matches!(row, Row::Replies(_)));
        let above = || (self.rows[..at].iter()).rfind(|row| !matches!(row, Row::Replies(_)));
        let row = &self.rows[at];
        let open = match row {
            Row::File { open, .. } => Some(*open),
            _ => None,
        };
        let goal = match (key, open) {
            ("left", Some(true)) | ("right", Some(false)) => return Some((row.pick(), true)),
            ("left", None) => (self.rows[..at].iter()).rfind(|row| matches!(row, Row::File { .. })),
            ("down", _) | ("right", Some(true)) => below(),
            ("up", _) => above(),
            ("pagedown", _) => self.rows.get((at + PAGE).min(self.rows.len() - 1)),
            ("pageup", _) => self.rows.get(at.saturating_sub(PAGE)),
            ("home", _) => Some(first),
            ("end", _) => picks().next_back(),
            _ => None,
        };
        Some((goal.unwrap_or(row).pick(), false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(handle: u64, uri: &str, line: usize, state: &str, notes: &[(&str, &str)]) -> Thread {
        let comments: Vec<_> = (notes.iter().enumerate())
            .map(|(id, (author, body))| {
                json!({
                    "id": id, "author": author, "body": body, "markdown": false,
                    "timestamp": format!("2025-01-0{}T00:00:0{id}.000Z", handle + 1),
                    "editing": false, "actions": [], "editActions": [], "reactions": [],
                })
            })
            .collect();
        serde_json::from_value(json!({
            "controller": 1, "handle": handle, "revision": 1, "owner": "Review", "uri": uri,
            "path": uri.strip_prefix("file://"), "range": [line, 0, line, 1],
            "resolved": state == "resolved", "unresolved": state == "unresolved",
            "outdated": false, "expanded": false, "draft": false, "canReply": true,
            "actions": [], "replyActions": [], "comments": comments,
        }))
        .unwrap()
    }

    fn threads() -> Vec<Thread> {
        vec![
            thread(1, "file:///p/notes.txt", 7, "resolved", &[("Lin", "Typo")]),
            thread(
                2,
                "file:///p/notes.txt",
                1,
                "unresolved",
                &[("Ada", "Rename this value"), ("Lin", "Done")],
            ),
            thread(3, "file:///p/main.rs", 0, "", &[("Ada", "Why?")]),
            thread(4, "review:/a", 0, "", &[("Bo", "Remote")]),
            thread(5, "file:///p/main.rs", 0, "", &[]),
        ]
    }

    fn keys(memory: &Memory) -> Vec<u64> {
        let mut list = List::default();
        list.rebuild(&threads(), memory);
        assert_eq!(list.total, 4);
        let found: Vec<_> = (list.rows.iter())
            .filter_map(|row| match row {
                Row::Thread(key) => Some(key.1),
                _ => None,
            })
            .collect();
        assert_eq!(list.shown, found.len());
        found
    }

    fn filtered(filter: &str) -> Vec<u64> {
        keys(&Memory {
            filter: filter.into(),
            ..Default::default()
        })
    }

    #[test]
    fn versions_and_cells_are_named_after_their_file() {
        let name = |uri| file_name(&thread(1, uri, 0, "", &[]));
        assert_eq!(
            name("git:/p/my%20sum.js?%7B%22ref%22%3A%22a%2Fb%22%7D"),
            "my sum.js"
        );
        assert_eq!(
            name("vscode-notebook-cell:/p/plan.ipynb#W0sZmlsZQ%3D%3D"),
            "plan.ipynb"
        );
    }

    #[test]
    fn files_and_threads_follow_their_place_or_their_last_change() {
        assert_eq!(keys(&Memory::default()), [3, 2, 1, 4]);
        let newest = Memory {
            newest: true,
            ..Default::default()
        };
        assert_eq!(keys(&newest), [4, 3, 2, 1]);
    }

    #[test]
    fn the_filter_looks_at_names_authors_text_and_replies() {
        assert_eq!(filtered("  "), [3, 2, 1, 4]);
        assert_eq!(filtered("LIN"), [2, 1]);
        assert_eq!(filtered("rename*value"), [2]);
        assert!(filtered("value*rename").is_empty());
        // The letters of a file name can have others between them.
        assert_eq!(filtered("ntxt"), [2, 1]);
        assert_eq!(filtered("!ada"), [1, 4]);
        // A negated filter doesn't look at the names of files.
        assert_eq!(filtered("! notes"), [3, 2, 1, 4]);
        assert_eq!(filtered("!"), [3, 2, 1, 4]);
    }

    /// What the filter of VS Code leaves, from `scripts/conform-parts.mjs`.
    #[test]
    fn filters_leave_what_they_leave_in_vs_code() {
        let all: Value = serde_json::from_str(include_str!("cases.json")).unwrap();
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        let threads = all["threads"].as_array().unwrap().iter().enumerate();
        let threads: Vec<_> = threads
            .map(|(at, parts)| {
                let parts = parts.as_array().unwrap();
                let notes = parts[3..]
                    .iter()
                    .map(|note| (text(&note[0]), text(&note[1])));
                let notes: Vec<_> = notes.collect();
                let notes: Vec<_> = notes.iter().map(|(who, body)| (&**who, &**body)).collect();
                let line = parts[1].as_u64().unwrap() as usize;
                let uri = format!("file:///p/{}", text(&parts[0]));
                thread(at as u64, &uri, line, &text(&parts[2]), &notes)
            })
            .collect();
        let mut wrong = vec![];
        for case in all["cases"].as_array().unwrap() {
            let memory = Memory {
                filter: text(&case[0]),
                hide_resolved: case[1] == false,
                hide_unresolved: case[2] == false,
                newest: false,
            };
            let mut list = List::default();
            list.rebuild(&threads, &memory);
            let shown = list.rows.iter().filter_map(|row| match row {
                Row::Thread(key) => Some(key.1),
                _ => None,
            });
            let mut shown: Vec<_> = shown.collect();
            shown.sort_unstable();
            if json!(shown) != case[3] {
                wrong.push(format!("{case} app {shown:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn a_thread_without_a_state_always_stays() {
        let mut memory = Memory {
            hide_resolved: true,
            ..Default::default()
        };
        assert_eq!(keys(&memory), [3, 2, 4]);
        memory.hide_unresolved = true;
        assert_eq!(keys(&memory), [3, 4]);
    }

    #[test]
    fn keys_move_over_replies_and_close_files() {
        let mut list = List::default();
        let threads = threads();
        let memory = Memory::default();
        list.rebuild(&threads, &memory);
        let notes = (1, "file:///p/notes.txt".to_owned());
        assert_eq!(list.rows.len(), 8);
        assert_eq!(list.step("down"), Some((list.rows[0].pick(), false)));
        list.selected = Some(Pick::Thread((1, 2)));
        assert_eq!(list.step("down"), Some((Pick::Thread((1, 1)), false)));
        assert_eq!(list.step("left"), Some((Pick::File(notes.clone()), false)));
        assert_eq!(list.step("end"), Some((Pick::Thread((1, 4)), false)));
        assert_eq!(list.step("pagedown"), Some((Pick::Thread((1, 4)), false)));
        list.selected = Some(Pick::Thread((1, 1)));
        assert_eq!(list.step("up"), Some((Pick::Thread((1, 2)), false)));
        list.selected = Some(Pick::File(notes.clone()));
        assert_eq!(list.step("left"), Some((Pick::File(notes.clone()), true)));
        list.toggle(&notes);
        list.rebuild(&threads, &memory);
        assert_eq!(list.rows.len(), 5);
        assert_eq!(list.step("right"), Some((Pick::File(notes), true)));
        list.open_all(false);
        list.rebuild(&threads, &memory);
        assert_eq!((list.rows.len(), list.any_open()), (3, false));
        assert_eq!((list.shown, list.total), (4, 4));
        list.open_all(true);
        list.rebuild(&threads, &memory);
        assert_eq!((list.rows.len(), list.any_open()), (8, true));
    }
}
