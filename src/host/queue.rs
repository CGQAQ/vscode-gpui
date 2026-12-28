//! Send the latest editor state without blocking GPUI on the extension host.
use crate::document::{splice, units};
use gpui::SharedString;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::VecDeque,
    io::{self, BufWriter, Write},
    sync::{Arc, Mutex, mpsc},
};

// A blocked child can still accumulate snapshots separated by commands.
// Fail closed before allowing an unbounded backlog or skipping a command.
const MAX_TEXT_BYTES: usize = 512 * 1024 * 1024;
const MAX_MESSAGES: usize = 1024;

/// The text of a document beside its event. A key in a long file would
/// otherwise wait for copies of it.
struct Body {
    text: SharedString,
    crlf: bool,
}

impl Body {
    fn wire(self) -> SharedString {
        match self.crlf {
            true => self.text.replace('\n', "\r\n").into(),
            false => self.text,
        }
    }
}

type Message = (Value, Option<Body>);

#[derive(Default)]
struct Pending {
    messages: VecDeque<Message>,
    text_bytes: usize,
    closed: bool,
    /// Whether any number of messages may wait.
    patient: bool,
}

fn text_bytes(event: &Value, body: &Option<Body>) -> usize {
    let text = event.get("text").and_then(Value::as_str);
    text.map_or(0, str::len) + body.as_ref().map_or(0, |body| body.text.len())
}

impl Pending {
    fn push(&mut self, mut event: Value, body: Option<Body>) -> bool {
        // Scrolling can outpace a busy extension. Replace only consecutive
        // viewport updates from the same view of the same model.
        if event["type"] == "visibleRanges"
            && let Some((last, _)) = self.messages.back_mut()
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
        if let Some((last, text)) = self.messages.back_mut()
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
                    self.text_bytes -= text_bytes(last, text);
                }
                (Some("selection"), Some("selection" | "document")) => {}
                _ => return self.append((event, body)),
            }
            if let Some(source) = last.get("selectionSource") {
                event["selectionSource"] = source.clone();
            }
            self.messages.pop_back();
        }
        self.append((event, body))
    }

    fn append(&mut self, (event, body): Message) -> bool {
        if self.closed {
            return false;
        }
        self.text_bytes += text_bytes(&event, &body);
        let many = self.messages.len() >= MAX_MESSAGES && !self.patient;
        if self.text_bytes > MAX_TEXT_BYTES || many {
            self.closed = true;
            self.messages.clear();
            return false;
        }
        self.messages.push_back((event, body));
        true
    }

    fn pop(&mut self) -> Option<Message> {
        let (event, body) = self.messages.pop_front()?;
        self.text_bytes -= text_bytes(&event, &body);
        Some((event, body))
    }
}

#[derive(Clone)]
pub struct Sender {
    pending: Arc<Mutex<Pending>>,
    wake: mpsc::SyncSender<()>,
    overflow: Arc<dyn Fn() + Send + Sync>,
}

pub(crate) struct Input {
    pending: Arc<Mutex<Pending>>,
    wake: mpsc::Receiver<()>,
}

pub(crate) fn channel(overflow: impl Fn() + Send + Sync + 'static) -> (Sender, Input) {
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
    /// A host that a debugger holds takes nothing for a long time.
    pub fn be_patient(&self) {
        self.pending.lock().unwrap().patient = true;
    }

    pub fn same_channel(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.pending, &other.pending)
    }

    pub fn send(&self, value: Value) -> Result<(), ()> {
        self.push(value, None)
    }

    /// Send a document without a text in the event. The text gets its line
    /// ends on the way.
    pub fn send_text(&self, event: Value, text: SharedString, crlf: bool) -> Result<(), ()> {
        self.push(event, Some(Body { text, crlf }))
    }

    fn push(&self, mut event: Value, body: Option<Body>) -> Result<(), ()> {
        crate::remote::to_host(&mut event);
        let mut pending = self.pending.lock().unwrap();
        if pending.closed {
            return Err(());
        }
        if !pending.push(event, body) {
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
    pub(crate) fn write_to(self, writer: impl Write) -> io::Result<()> {
        let mut out = BufWriter::with_capacity(64 * 1024, writer);
        let mut last = SharedString::default();
        while self.wake.recv().is_ok() {
            loop {
                // Never hold the queue lock while serializing or writing.
                let next = self.pending.lock().unwrap().pop();
                let Some((mut event, body)) = next else { break };
                if let Some(text) = body.map(Body::wire).or_else(|| take_text(&mut event)) {
                    put_text(&mut event, &last, &text);
                    last = text;
                }
                event.serialize(&mut serde_json::Serializer::with_formatter(&mut out, Lines))?;
                out.write_all(b"\n")?;
                out.flush()?;
            }
        }
        Ok(())
    }
}

/// The host gets a shorter text as it is.
const LONG: usize = 16 * 1024;

/// After a small change, a document only says what is new: `text` replaces the
/// UTF-16 units of `within` in the text of the last document that was sent.
/// `host/src/document-texts.mjs` puts it together again.
fn put_text(event: &mut Value, last: &str, text: &str) {
    if last.len() >= LONG && text.len() >= LONG {
        let (old, new) = splice(last, text);
        if new.len() <= text.len() / 2 {
            let start = units(&last[..old.start]);
            event["within"] = serde_json::json!([start, start + units(&last[old])]);
            event["text"] = text[new].into();
            return;
        }
    }
    event["text"] = text.into();
}

fn take_text(event: &mut Value) -> Option<SharedString> {
    if event["type"] != "document" {
        return None;
    }
    match event.get_mut("text")?.take() {
        Value::String(text) => Some(text.into()),
        _ => None,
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
    fn files_of_another_computer_have_their_address_in_every_message() {
        let path = crate::remote::path("test+box", "/work/a b.txt").unwrap();
        let event = json!({"type":"result","value":[path]});
        let address = "vscode-remote://test%2Bbox/work/a%20b.txt";
        assert_eq!(drain(vec![event])[0]["value"], json!([address]));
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
    fn a_small_change_of_a_long_text_is_sent_alone() {
        let first = "é😀a\n".repeat(LONG / 8 + 1);
        let doc = |path: &str, text: &str| json!({"type":"document","path":path,"text":text});
        let at = LONG / 2;
        let second = [&first[..at], "\u{2028}ü", &first[at + 2..]].concat();
        let other = "x".repeat(LONG);
        let save = json!({"type":"save","path":"/a","text":"y"});
        // Another message between two texts of a file changes nothing.
        let sent = [
            doc("/a", &first),
            save.clone(),
            doc("/a", &second),
            save.clone(),
            doc("/a", &second),
            save.clone(),
            doc("/b", &other),
            save.clone(),
            doc("/b", "short"),
            save.clone(),
            doc("/b", &other),
        ];
        let read = drain(sent.to_vec());
        assert_eq!(read.len(), sent.len());
        let mut last = Vec::new();
        for (read, sent) in read.iter().zip(&sent) {
            if read["type"] != "document" {
                assert_eq!(read, sent);
                continue;
            }
            let part: Vec<u16> = read["text"].as_str().unwrap().encode_utf16().collect();
            match read["within"].as_array() {
                Some(within) => {
                    let place = |ix: usize| within[ix].as_u64().unwrap() as usize;
                    last.splice(place(0)..place(1), part);
                }
                None => last = part,
            }
            assert_eq!(String::from_utf16(&last).unwrap(), sent["text"]);
        }
        let parts = |ix: usize| read[ix].get("within").is_some();
        assert_eq!(
            [0, 2, 4, 6, 8, 10].map(parts),
            [false, true, true, false, false, false]
        );
        assert_eq!(read[2]["text"], "\u{2028}ü");
        assert_eq!(read[4]["text"], "");
    }

    #[test]
    fn a_text_beside_its_event_is_the_same_message() {
        let event = |version| json!({"type":"document","path":"/a","version":version});
        let (sender, input) = channel(|| panic!("unexpected overflow"));
        for version in 1..=3 {
            let text = format!("{version}\nb").into();
            sender.send_text(event(version), text, true).unwrap();
        }
        assert_eq!(sender.pending.lock().unwrap().text_bytes, 3);
        drop(sender);
        let mut bytes = Vec::new();
        input.write_to(&mut bytes).unwrap();
        let mut last = event(3);
        last["text"] = "3\r\nb".into();
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), last);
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
