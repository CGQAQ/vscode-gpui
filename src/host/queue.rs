//! Send the latest editor state without blocking GPUI on the extension host.
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::VecDeque,
    io::{self, BufWriter, Write},
    sync::{Arc, Mutex, mpsc},
};

// A blocked child can still accumulate snapshots separated by commands.
// Fail closed before allowing an unbounded backlog or skipping a command.
const MAX_TEXT_BYTES: usize = 128 * 1024 * 1024;
const MAX_MESSAGES: usize = 1024;

#[derive(Default)]
struct Pending {
    messages: VecDeque<Value>,
    text_bytes: usize,
    closed: bool,
}

fn text_bytes(value: &Value) -> usize {
    value
        .get("text")
        .and_then(Value::as_str)
        .map_or(0, str::len)
}

impl Pending {
    fn push(&mut self, mut event: Value) -> bool {
        // Scrolling can outpace a busy extension. Replace only consecutive
        // viewport updates from the same view of the same model.
        if event["type"] == "visibleRanges"
            && let Some(last) = self.messages.back_mut()
            && last["type"] == "visibleRanges"
            && ["tabId", "path", "uri", "modified", "model", "version"]
                .iter()
                .all(|&key| last.get(key) == event.get(key))
        {
            *last = event;
            return true;
        }
        // A document snapshot includes its selection. Merge only at the tail
        // so commands, results, saves, tab changes and all other events are
        // guaranteed to observe the state immediately preceding them.
        if let Some(last) = self.messages.back_mut()
            && let Some(path) = event.get("path").and_then(Value::as_str)
            && last.get("path").and_then(Value::as_str) == Some(path)
            && last.get("tabId") == event.get("tabId")
            // Keep distinct input gestures observable. A redundant document
            // snapshot may replace a cursor event only if it keeps its cause.
            && (last.get("selectionSource").is_none()
                || last.get("selectionSource") == event.get("selectionSource")
                || (event["type"] == "document" && event.get("selectionSource").is_none()
                    && ["anchor", "activePosition", "secondary"].iter()
                        .all(|&key| last.get(key) == event.get(key))))
        {
            match (last["type"].as_str(), event["type"].as_str()) {
                (Some("document"), Some("selection")) => {
                    if let Some(source) = event.get("selectionSource") {
                        last["selectionSource"] = source.clone();
                    }
                    last["anchor"] = event["anchor"].take();
                    last["activePosition"] = event["activePosition"].take();
                    if event.get("secondary").is_some() {
                        last["secondary"] = event["secondary"].take();
                    } else if let Some(object) = last.as_object_mut() {
                        object.remove("secondary");
                    }
                    return true;
                }
                (Some("document"), Some("document"))
                    if last["active"] == event["active"]
                        && last["languageId"] == event["languageId"] =>
                {
                    self.text_bytes -= text_bytes(last);
                }
                (Some("selection"), Some("selection" | "document")) => {}
                _ => return self.append(event),
            }
            if let Some(source) = last.get("selectionSource") {
                event["selectionSource"] = source.clone();
            }
            self.messages.pop_back();
        }
        self.append(event)
    }

    fn append(&mut self, event: Value) -> bool {
        if self.closed {
            return false;
        }
        self.text_bytes += text_bytes(&event);
        if self.text_bytes > MAX_TEXT_BYTES || self.messages.len() >= MAX_MESSAGES {
            self.closed = true;
            self.messages.clear();
            return false;
        }
        self.messages.push_back(event);
        true
    }

    fn pop(&mut self) -> Option<Value> {
        let event = self.messages.pop_front()?;
        self.text_bytes -= text_bytes(&event);
        Some(event)
    }
}

#[derive(Clone)]
pub struct Sender {
    pending: Arc<Mutex<Pending>>,
    wake: mpsc::SyncSender<()>,
    overflow: Arc<dyn Fn() + Send + Sync>,
}

pub(super) struct Input {
    pending: Arc<Mutex<Pending>>,
    wake: mpsc::Receiver<()>,
}

pub(super) fn channel(overflow: impl Fn() + Send + Sync + 'static) -> (Sender, Input) {
    // The notification carries no data. One outstanding wakeup is enough.
    // Dropping the last sender also wakes the writer so it can close stdin.
    let (tx, rx) = mpsc::sync_channel(1);
    let pending = Arc::new(Mutex::new(Pending::default()));
    (
        Sender {
            pending: pending.clone(),
            wake: tx,
            overflow: Arc::new(overflow),
        },
        Input { pending, wake: rx },
    )
}

impl Sender {
    pub fn same_channel(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.pending, &other.pending)
    }

    pub fn send(&self, value: Value) -> Result<(), ()> {
        let mut pending = self.pending.lock().unwrap();
        if pending.closed {
            return Err(());
        }
        if !pending.push(value) {
            drop(pending);
            (self.overflow)();
            return Err(());
        }
        drop(pending);
        match self.wake.try_send(()) {
            Ok(()) | Err(mpsc::TrySendError::Full(())) => Ok(()),
            Err(mpsc::TrySendError::Disconnected(())) => Err(()),
        }
    }
}

impl Input {
    pub(super) fn write_to(self, writer: impl Write) -> io::Result<()> {
        let mut out = BufWriter::with_capacity(64 * 1024, writer);
        while self.wake.recv().is_ok() {
            loop {
                // Never hold the queue lock while serializing or writing.
                let next = self.pending.lock().unwrap().pop();
                let Some(value) = next else { break };
                value.serialize(&mut serde_json::Serializer::with_formatter(&mut out, Lines))?;
                out.write_all(b"\n")?;
                out.flush()?;
            }
        }
        Ok(())
    }
}

/// The host also ends a line at these two characters, which JSON allows in a
/// text as they are.
const LINE_ENDS: [(char, &str); 2] = [('\u{2028}', "\\u2028"), ('\u{2029}', "\\u2029")];

struct Lines;

impl serde_json::ser::Formatter for Lines {
    fn write_string_fragment<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        text: &str,
    ) -> io::Result<()> {
        if !LINE_ENDS.iter().any(|(end, _)| text.contains(*end)) {
            return writer.write_all(text.as_bytes());
        }
        let text = LINE_ENDS.iter().fold(text.to_owned(), |text, (end, name)| {
            text.replace(*end, name)
        });
        writer.write_all(text.as_bytes())
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let mut pending = self.pending.lock().unwrap();
        pending.closed = true;
        pending.messages.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc(path: &str, version: usize) -> Value {
        json!({"type":"document","path":path,"text":"x\ny","version":version,"active":true})
    }

    fn drain(events: Vec<Value>) -> Vec<Value> {
        let (sender, input) = channel(|| panic!("unexpected overflow"));
        for event in events {
            sender.send(event).unwrap();
        }
        drop(sender);
        let mut bytes = Vec::new();
        input.write_to(&mut bytes).unwrap();
        assert_eq!(bytes.last(), Some(&b'\n'));
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn no_text_breaks_a_message() {
        let event = json!({"type":"save","text":"a\u{2028}b\u{2029}\\u2028\"\n"});
        let (sender, input) = channel(|| panic!("unexpected overflow"));
        sender.send(event.clone()).unwrap();
        drop(sender);
        let mut bytes = Vec::new();
        input.write_to(&mut bytes).unwrap();
        let line = String::from_utf8(bytes).unwrap();
        assert!(line.contains("a\\u2028b\\u2029\\\\u2028"), "{line}");
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), event);
    }

    #[test]
    fn typing_and_cursor_updates_share_one_pending_snapshot() {
        let mut events = Vec::new();
        for version in 1..=2000 {
            events.push(doc("/a", version));
            events
                .push(json!({"type":"selection","path":"/a","anchor":0,"activePosition":version}));
        }
        let mut last = doc("/a", 2000);
        last["anchor"] = json!(0);
        last["activePosition"] = json!(2000);
        assert_eq!(drain(events), vec![last]);
    }

    #[test]
    fn cursor_coalescing_preserves_input_sources_and_gesture_boundaries() {
        let cursor = |at, source| {
            json!({"type":"selection","path":"/a",
            "anchor":0, "activePosition":at,"selectionSource":source})
        };
        let mut echo = doc("/a", 1);
        echo["anchor"] = json!(0);
        echo["activePosition"] = json!(2);
        let events = drain(vec![
            doc("/a", 1),
            cursor(1, "mouse"),
            cursor(2, "mouse"),
            echo.clone(),
            cursor(3, "keyboard"),
            cursor(4, "command"),
        ]);
        echo["selectionSource"] = json!("mouse");
        assert_eq!(events, [echo, cursor(3, "keyboard"), cursor(4, "command")]);
    }

    #[test]
    fn split_editors_keep_independent_cursor_updates() {
        let mut first = doc("/a", 1);
        first["tabId"] = json!("text:1");
        let cursor = |view, at| json!({"type":"selection","path":"/a","tabId":view,"anchor":0,"activePosition":at});
        let mut second = doc("/a", 1);
        second["tabId"] = json!("text:2");
        let events = drain(vec![
            first.clone(),
            cursor("text:2", 1),
            cursor("text:2", 2),
            cursor("text:1", 3),
            second.clone(),
            first.clone(),
            doc("/a", 1),
        ]);
        assert_eq!(
            events,
            [
                first.clone(),
                cursor("text:2", 2),
                cursor("text:1", 3),
                second,
                first,
                doc("/a", 1)
            ]
        );
    }

    #[test]
    fn coalesce_scroll_bursts_without_crossing_panes_snapshots_or_commands() {
        let view = |id, version, line| json!({"type":"visibleRanges", "uri":"mem:test", "model":2, "tabId":id, "version":version, "ranges":[line]});
        let mut events = (0..2000).map(|line| view("a", 1, line)).collect::<Vec<_>>();
        let barrier = json!({"type":"command","id":"inspect"});
        events.extend([
            view("b", 1, 0),
            view("b", 2, 5),
            barrier.clone(),
            view("b", 2, 6),
        ]);
        assert_eq!(
            drain(events),
            [
                view("a", 1, 1999),
                view("b", 1, 0),
                view("b", 2, 5),
                barrier,
                view("b", 2, 6)
            ]
        );
    }

    #[test]
    fn pending_copy_observes_all_updated_selections() {
        let mut snapshot = doc("/a", 1);
        snapshot["secondary"] = json!([[2, 3]]);
        let selection = json!({"type":"selection","path":"/a","anchor":0,"activePosition":1,"secondary":[[4,5]]});
        let copy = json!({"type":"prepareCopy","path":"/a"});
        let events = drain(vec![snapshot, selection, copy.clone()]);
        assert_eq!(events[0]["secondary"], json!([[4, 5]]));
        assert_eq!(events[1], copy);
    }

    #[test]
    fn preserve_control_messages_and_document_boundaries() {
        for kind in [
            "command",
            "result",
            "save",
            "close",
            "webviewMessage",
            "complete",
            "format",
        ] {
            let barrier = json!({"type":kind,"path":"/a"});
            let events = vec![
                doc("/a", 1),
                barrier,
                doc("/a", 2),
                doc("/b", 3),
                doc("/a", 4),
            ];
            assert_eq!(drain(events.clone()), events);
        }
    }

    #[test]
    fn overflow_stops_delivery_instead_of_silently_dropping_an_edit() {
        let (tx, rx) = mpsc::channel();
        let (sender, _input) = channel(move || tx.send(()).unwrap());
        for _ in 0..MAX_MESSAGES {
            sender.send(json!({"type":"command"})).unwrap();
        }
        assert!(sender.send(doc("/a", 1)).is_err());
        assert!(sender.send(doc("/a", 2)).is_err());
        assert_eq!(rx.try_iter().count(), 1);
    }
}
